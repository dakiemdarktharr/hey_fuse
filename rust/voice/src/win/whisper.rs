//! whisper.cpp, through the same `whisper.dll` the C# app shipped (from the NuGet package Whisper.net.Runtime 1.9.1).
//! The structures below are those of that version: a newer DLL needs them checked again.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::mem::MaybeUninit;
use std::path::Path;
use std::ptr;

use fuse_contracts::{Cancel, Fail, Outcome};

use super::library::Library;

/// `whisper_context_params`.
#[repr(C)]
#[derive(Clone, Copy)]
struct ContextParams {
    use_gpu: bool,
    flash_attention: bool,
    gpu_device: c_int,
    dtw_token_timestamps: bool,
    dtw_heads_preset: c_int,
    dtw_n_top: c_int,
    dtw_heads: [usize; 2],
    dtw_mem_size: usize,
}

/// `whisper_full_params`. Only the named fields are touched; the others keep what the library fills in.
#[repr(C)]
#[derive(Clone, Copy)]
struct FullParams {
    strategy: c_int,
    threads: c_int,
    _up_to_audio_context: MaybeUninit<[u32; 12]>,
    audio_context: c_int,
    _tiny_diarize: bool,
    _suppress_regex: *const c_char,
    initial_prompt: *const c_char,
    _carry_initial_prompt: bool,
    _prompt_tokens: *const i32,
    _prompt_token_count: c_int,
    language: *const c_char,
    _up_to_callbacks: MaybeUninit<[u64; 6]>,
    _on_segment: [usize; 2],
    _on_progress: [usize; 2],
    on_encoder_begin: Option<unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> bool>,
    on_encoder_begin_data: *const c_void,
    on_abort: Option<unsafe extern "C" fn(*mut c_void) -> bool>,
    on_abort_data: *const c_void,
    _rest: MaybeUninit<[u64; 10]>,
}

const _: () = {
    use std::mem::offset_of;
    assert!(size_of::<ContextParams>() == 48 && offset_of!(ContextParams, dtw_heads) == 24);
    assert!(size_of::<FullParams>() == 304 && offset_of!(FullParams, audio_context) == 56);
    assert!(offset_of!(FullParams, initial_prompt) == 72 && offset_of!(FullParams, language) == 104);
    assert!(offset_of!(FullParams, on_encoder_begin) == 192 && offset_of!(FullParams, on_abort) == 208);
};

const GREEDY: c_int = 0;

type Context = *mut c_void;
type State = *mut c_void;
type Log = unsafe extern "C" fn(c_int, *const c_char, *mut c_void);

#[derive(Clone, Copy)]
struct Functions {
    log_set: unsafe extern "C" fn(Log, *mut c_void),
    init_from_file: unsafe extern "C" fn(*const c_char, ContextParams) -> Context,
    free: unsafe extern "C" fn(Context),
    init_state: unsafe extern "C" fn(Context) -> State,
    free_state: unsafe extern "C" fn(State),
    default_params: unsafe extern "C" fn(c_int) -> *mut FullParams,
    free_params: unsafe extern "C" fn(*mut FullParams),
    full: unsafe extern "C" fn(Context, State, FullParams, *const f32, c_int) -> c_int,
    segment_count: unsafe extern "C" fn(State) -> c_int,
    segment_text: unsafe extern "C" fn(State, c_int) -> *const c_char,
}

impl Functions {
    fn load(folder: &Path) -> Result<Self, String> {
        // The library was built for these; without them its first instruction would end Fuse.
        if !(is_x86_feature_detected!("avx") && is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma")) {
            return Err("This PC's processor has no AVX2, which speech recognition needs.".into());
        }
        let dll = Library::load(&folder.join("whisper.dll"))?;
        // SAFETY: the types above are the signatures in whisper.h of this version.
        unsafe {
            Ok(Self {
                log_set: dll.function(c"whisper_log_set")?,
                init_from_file: dll.function(c"whisper_init_from_file_with_params_no_state")?,
                free: dll.function(c"whisper_free")?,
                init_state: dll.function(c"whisper_init_state")?,
                free_state: dll.function(c"whisper_free_state")?,
                default_params: dll.function(c"whisper_full_default_params_by_ref")?,
                free_params: dll.function(c"whisper_free_params")?,
                full: dll.function(c"whisper_full_with_state")?,
                segment_count: dll.function(c"whisper_full_n_segments_from_state")?,
                segment_text: dll.function(c"whisper_full_get_segment_text_from_state")?,
            })
        }
    }
}

/// How one clip is to be recognized.
pub struct Options<'a> {
    /// An ISO code, or "auto".
    pub language: &'a CStr,
    pub prompt: Option<&'a CStr>,
    pub threads: usize,
    /// How much of its 30 seconds Whisper looks at; 1500 is all of it.
    pub audio_context: usize,
}

/// One loaded model.
pub struct WhisperModel {
    functions: Functions,
    context: Context,
}

// SAFETY: whisper.cpp only reads the context while recognizing; what changes is in a state made for each call.
unsafe impl Send for WhisperModel {}
unsafe impl Sync for WhisperModel {}

impl WhisperModel {
    pub fn load(libraries: &Path, model: &Path) -> Result<Self, String> {
        let functions = Functions::load(libraries)?;
        let path = model.to_str().and_then(|path| CString::new(path).ok());
        let path = path.ok_or_else(|| format!("The model's path cannot be written as text: {}", model.display()))?;
        // What the C# app asked for: the library's defaults without flash attention.
        let params = ContextParams {
            use_gpu: true,
            flash_attention: false,
            gpu_device: 0,
            dtw_token_timestamps: false,
            dtw_heads_preset: 0,
            dtw_n_top: -1,
            dtw_heads: [0; 2],
            dtw_mem_size: 128 << 20,
        };
        // SAFETY: the callback never touches its arguments, and the path outlives the call.
        let context = unsafe {
            (functions.log_set)(ignore, ptr::null_mut());
            (functions.init_from_file)(path.as_ptr(), params)
        };
        if context.is_null() {
            return Err(format!("Whisper could not load {}.", model.display()));
        }
        Ok(Self { functions, context })
    }

    /// Recognizes 16 kHz mono samples. Returns the words as Whisper wrote them, or stops soon after `cancel`.
    pub fn transcribe(&self, samples: &[f32], options: &Options, cancel: &Cancel) -> Outcome<String> {
        let failed = |why: String| Fail::new("Speech recognition failed.", why);
        let count = c_int::try_from(samples.len()).map_err(|e| failed(e.to_string()))?;
        let state = WhisperState::new(self).ok_or_else(|| failed("Whisper could not make room for a recognition.".into()))?;
        let mut params = self.default_params().ok_or_else(|| failed("Whisper has no default settings.".into()))?;
        params.strategy = GREEDY;
        params.threads = options.threads as c_int;
        params.audio_context = options.audio_context as c_int;
        params.language = options.language.as_ptr();
        params.initial_prompt = options.prompt.map_or(ptr::null(), CStr::as_ptr);
        params.on_encoder_begin = Some(may_encode);
        params.on_encoder_begin_data = ptr::from_ref(cancel).cast();
        params.on_abort = Some(should_abort);
        params.on_abort_data = ptr::from_ref(cancel).cast();
        // SAFETY: everything `params` points at outlives the call, after which the library no longer uses it.
        let code = unsafe { (self.functions.full)(self.context, state.raw, params, samples.as_ptr(), count) };
        cancel.check()?;
        if code != 0 {
            return Err(failed(format!("Whisper answered with code {code}.")));
        }
        Ok(state.text())
    }

    fn default_params(&self) -> Option<FullParams> {
        // SAFETY: the library allocates the settings; they are copied before it frees them.
        unsafe {
            let params = (self.functions.default_params)(GREEDY);
            let copy = params.as_ref().copied();
            (self.functions.free_params)(params);
            copy
        }
    }
}

impl Drop for WhisperModel {
    fn drop(&mut self) {
        // SAFETY: no recognition borrows `self` any more.
        unsafe { (self.functions.free)(self.context) };
    }
}

/// The working memory of one recognition.
struct WhisperState<'a> {
    model: &'a WhisperModel,
    raw: State,
}

impl<'a> WhisperState<'a> {
    fn new(model: &'a WhisperModel) -> Option<Self> {
        // SAFETY: the context is loaded.
        let raw = unsafe { (model.functions.init_state)(model.context) };
        (!raw.is_null()).then_some(Self { model, raw })
    }

    fn text(&self) -> String {
        let functions = &self.model.functions;
        // SAFETY: the state is alive, the index is below the count, and a text is copied before the state changes.
        unsafe {
            (0..(functions.segment_count)(self.raw))
                .map(|i| (functions.segment_text)(self.raw, i))
                .filter(|text| !text.is_null())
                .map(|text| CStr::from_ptr(text).to_string_lossy())
                .collect()
        }
    }
}

impl Drop for WhisperState<'_> {
    fn drop(&mut self) {
        // SAFETY: ours, and not used again.
        unsafe { (self.model.functions.free_state)(self.raw) };
    }
}

unsafe extern "C" fn ignore(_: c_int, _: *const c_char, _: *mut c_void) {}

unsafe extern "C" fn may_encode(_: *mut c_void, _: *mut c_void, cancel: *mut c_void) -> bool {
    // SAFETY: the data given with this callback in `transcribe`.
    !unsafe { &*cancel.cast::<Cancel>() }.is_cancelled()
}

unsafe extern "C" fn should_abort(cancel: *mut c_void) -> bool {
    // SAFETY: the data given with this callback in `transcribe`.
    unsafe { &*cancel.cast::<Cancel>() }.is_cancelled()
}
