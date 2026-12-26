//! ONNX Runtime through its C interface, from the same `onnxruntime.dll` the C# app shipped (NuGet Microsoft.ML.OnnxRuntime 1.32.0).

use std::ffi::{CStr, c_char, c_int, c_void};
use std::path::Path;
use std::ptr;
use std::sync::Arc;

use windows::core::{HSTRING, PCWSTR};

use super::library::Library;

/// The functions this crate calls, by their place in the table `OrtApi` of `onnxruntime_c_api.h`. The table only ever grows at its end,
/// so newer libraries keep these places.
mod place {
    pub const GET_ERROR_MESSAGE: usize = 2;
    pub const CREATE_ENV: usize = 3;
    pub const CREATE_SESSION: usize = 7;
    pub const RUN: usize = 9;
    pub const CREATE_SESSION_OPTIONS: usize = 10;
    pub const SET_INTRA_OP_NUM_THREADS: usize = 24;
    pub const CREATE_TENSOR_WITH_DATA: usize = 49;
    pub const GET_TENSOR_MUTABLE_DATA: usize = 51;
    pub const GET_TENSOR_ELEMENT_TYPE: usize = 60;
    pub const GET_DIMENSIONS_COUNT: usize = 61;
    pub const GET_DIMENSIONS: usize = 62;
    pub const GET_TENSOR_SHAPE_ELEMENT_COUNT: usize = 64;
    pub const GET_TENSOR_TYPE_AND_SHAPE: usize = 65;
    pub const CREATE_CPU_MEMORY_INFO: usize = 69;
    pub const RELEASE_ENV: usize = 92;
    pub const RELEASE_STATUS: usize = 93;
    pub const RELEASE_MEMORY_INFO: usize = 94;
    pub const RELEASE_SESSION: usize = 95;
    pub const RELEASE_VALUE: usize = 96;
    pub const RELEASE_TENSOR_TYPE_AND_SHAPE: usize = 99;
    pub const RELEASE_SESSION_OPTIONS: usize = 100;
}

/// The version of the interface asked for.
const API_VERSION: u32 = 32;
const LOG_WARNINGS: c_int = 2;
const DEVICE_ALLOCATOR: c_int = 0;
const DEFAULT_MEMORY: c_int = 0;
const FLOAT: c_int = 1;
const INT64: c_int = 7;

/// Any of the library's objects.
type Object = *mut c_void;
/// An error, or null when it worked.
type Status = *mut c_void;

#[repr(C)]
struct ApiBase {
    get_api: unsafe extern "C" fn(u32) -> *const usize,
    get_version: unsafe extern "C" fn() -> *const c_char,
}

/// The library's table of functions.
#[derive(Clone, Copy)]
struct Api(*const usize);

impl Api {
    /// # Safety
    /// `F` must be the type of the function at that place.
    unsafe fn function<F: Copy>(self, place: usize) -> F {
        const { assert!(size_of::<F>() == size_of::<usize>()) };
        // SAFETY: the table has more places than those in `place`, and is never freed.
        unsafe { self.0.add(place).cast::<F>().read() }
    }

    fn checked(self, status: Status) -> Result<(), String> {
        if status.is_null() {
            return Ok(());
        }
        // SAFETY: the message belongs to the status and is copied before that is released.
        unsafe {
            let message = self.function::<unsafe extern "C" fn(Status) -> *const c_char>(place::GET_ERROR_MESSAGE)(status);
            let message = CStr::from_ptr(message).to_string_lossy().into_owned();
            self.release(place::RELEASE_STATUS, status);
            Err(message)
        }
    }

    /// # Safety
    /// `object` must be of the kind this place releases, and is not used again.
    unsafe fn release(self, place: usize, object: Object) {
        // SAFETY: every release function has this type.
        unsafe { self.function::<unsafe extern "C" fn(Object)>(place)(object) };
    }

    /// Makes an object with `make`, to be released by the function at `release`.
    fn create(self, release: usize, make: impl FnOnce(*mut Object) -> Status) -> Result<Owned, String> {
        let mut object = ptr::null_mut();
        self.checked(make(&mut object))?;
        Ok(Owned { api: self, object, release })
    }
}

/// An object of the library's that is released when dropped.
struct Owned {
    api: Api,
    object: Object,
    release: usize,
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: made together with its release function in `create`.
        unsafe { self.api.release(self.release, self.object) };
    }
}

/// The library, loaded and ready to open models.
pub struct Runtime {
    api: Api,
    memory: Owned,
    environment: Owned,
}

// SAFETY: the environment, memory description and sessions may be used from several threads at once, says the library.
unsafe impl Send for Runtime {}
unsafe impl Sync for Runtime {}

impl Runtime {
    pub fn load(libraries: &Path) -> Result<Arc<Self>, String> {
        let dll = Library::load(&libraries.join("onnxruntime.dll"))?;
        // SAFETY: the types are the signatures in onnxruntime_c_api.h, here and below.
        unsafe {
            let base = dll.function::<unsafe extern "C" fn() -> *const ApiBase>(c"OrtGetApiBase")?();
            let api = Api(((*base).get_api)(API_VERSION));
            if api.0.is_null() {
                let version = CStr::from_ptr(((*base).get_version)()).to_string_lossy();
                return Err(format!("onnxruntime.dll is version {version}, which is too old."));
            }
            let environment = api.create(place::RELEASE_ENV, |out| {
                type CreateEnv = unsafe extern "C" fn(c_int, *const c_char, *mut Object) -> Status;
                api.function::<CreateEnv>(place::CREATE_ENV)(LOG_WARNINGS, c"fuse".as_ptr(), out)
            })?;
            let memory = api.create(place::RELEASE_MEMORY_INFO, |out| {
                type CreateMemory = unsafe extern "C" fn(c_int, c_int, *mut Object) -> Status;
                api.function::<CreateMemory>(place::CREATE_CPU_MEMORY_INFO)(DEVICE_ALLOCATOR, DEFAULT_MEMORY, out)
            })?;
            Ok(Arc::new(Self { api, memory, environment }))
        }
    }
}

/// Numbers in the order of their shape, the last dimension running fastest.
#[derive(Clone, Debug, PartialEq)]
pub struct Tensor<T> {
    shape: Vec<i64>,
    data: Vec<T>,
}

impl<T> Tensor<T> {
    pub fn new(shape: &[usize], data: Vec<T>) -> Result<Self, String> {
        if shape.iter().product::<usize>() != data.len() {
            return Err(format!("{} numbers do not fill the shape {shape:?}.", data.len()));
        }
        Ok(Self { shape: shape.iter().map(|d| *d as i64).collect(), data })
    }
    pub fn data(&self) -> &[T] {
        &self.data
    }
    pub fn into_data(self) -> Vec<T> {
        self.data
    }
}

#[derive(Clone, Copy)]
pub enum Input<'a> {
    Floats(&'a Tensor<f32>),
    Integers(&'a Tensor<i64>),
}

/// One opened model.
pub struct Model {
    // Dropped before the runtime it was opened in.
    session: Owned,
    output: &'static CStr,
    runtime: Arc<Runtime>,
}

// SAFETY: see `Runtime`.
unsafe impl Send for Model {}
unsafe impl Sync for Model {}

impl Model {
    /// `output` is the name of the model's only output.
    pub fn open(runtime: &Arc<Runtime>, path: &Path, output: &'static CStr, threads: usize) -> Result<Self, String> {
        let api = runtime.api;
        // SAFETY: every object is alive and the path outlives the call.
        unsafe {
            let options = api.create(place::RELEASE_SESSION_OPTIONS, |out| {
                api.function::<unsafe extern "C" fn(*mut Object) -> Status>(place::CREATE_SESSION_OPTIONS)(out)
            })?;
            type SetThreads = unsafe extern "C" fn(Object, c_int) -> Status;
            api.checked(api.function::<SetThreads>(place::SET_INTRA_OP_NUM_THREADS)(options.object, threads as c_int))?;
            let path = HSTRING::from(path);
            let session = api.create(place::RELEASE_SESSION, |out| {
                type CreateSession = unsafe extern "C" fn(Object, PCWSTR, Object, *mut Object) -> Status;
                let create = api.function::<CreateSession>(place::CREATE_SESSION);
                create(runtime.environment.object, PCWSTR(path.as_ptr()), options.object, out)
            })?;
            Ok(Self { session, output, runtime: runtime.clone() })
        }
    }

    pub fn run(&self, inputs: &[(&CStr, Input)]) -> Result<Tensor<f32>, String> {
        type Run = unsafe extern "C" fn(
            Object,
            Object,
            *const *const c_char,
            *const Object,
            usize,
            *const *const c_char,
            usize,
            *mut Object,
        ) -> Status;
        let api = self.runtime.api;
        let values = inputs.iter().map(|(_, input)| self.value(*input)).collect::<Result<Vec<_>, _>>()?;
        let names: Vec<_> = inputs.iter().map(|(name, _)| name.as_ptr()).collect();
        let objects: Vec<_> = values.iter().map(|value| value.object).collect();
        // SAFETY: names and values are equally many and outlive the call; there are no run options, and one output is asked for.
        let output = api.create(place::RELEASE_VALUE, |out| unsafe {
            let run = api.function::<Run>(place::RUN);
            run(self.session.object, ptr::null_mut(), names.as_ptr(), objects.as_ptr(), objects.len(), &self.output.as_ptr(), 1, out)
        })?;
        self.read(&output)
    }

    /// Lends a tensor to the library without copying it.
    fn value<'a>(&self, input: Input<'a>) -> Result<Lent<'a>, String> {
        let (data, bytes, shape, kind) = match input {
            Input::Floats(t) => (t.data.as_ptr().cast::<c_void>(), size_of_val(&t.data[..]), &t.shape, FLOAT),
            Input::Integers(t) => (t.data.as_ptr().cast::<c_void>(), size_of_val(&t.data[..]), &t.shape, INT64),
        };
        let api = self.runtime.api;
        type CreateTensor = unsafe extern "C" fn(Object, *mut c_void, usize, *const i64, usize, c_int, *mut Object) -> Status;
        // SAFETY: the data outlives the value, as `Lent` says, and the library does not write to a model's inputs.
        let value = api.create(place::RELEASE_VALUE, |out| unsafe {
            let create = api.function::<CreateTensor>(place::CREATE_TENSOR_WITH_DATA);
            create(self.runtime.memory.object, data.cast_mut(), bytes, shape.as_ptr(), shape.len(), kind, out)
        })?;
        Ok(Lent { object: value.object, _value: value, _data: std::marker::PhantomData })
    }

    fn read(&self, value: &Owned) -> Result<Tensor<f32>, String> {
        type Get<T> = unsafe extern "C" fn(Object, *mut T) -> Status;
        let api = self.runtime.api;
        // SAFETY: the value is a tensor on the CPU, whose data stays where it is while the value lives.
        unsafe {
            let info = api.create(place::RELEASE_TENSOR_TYPE_AND_SHAPE, |out| {
                api.function::<Get<Object>>(place::GET_TENSOR_TYPE_AND_SHAPE)(value.object, out)
            })?;
            let mut kind = 0;
            api.checked(api.function::<Get<c_int>>(place::GET_TENSOR_ELEMENT_TYPE)(info.object, &mut kind))?;
            if kind != FLOAT {
                return Err(format!("The model answered with numbers of type {kind}, not with floats."));
            }
            let (mut rank, mut count) = (0, 0);
            api.checked(api.function::<Get<usize>>(place::GET_DIMENSIONS_COUNT)(info.object, &mut rank))?;
            api.checked(api.function::<Get<usize>>(place::GET_TENSOR_SHAPE_ELEMENT_COUNT)(info.object, &mut count))?;
            let mut shape = vec![0i64; rank];
            type GetDimensions = unsafe extern "C" fn(Object, *mut i64, usize) -> Status;
            api.checked(api.function::<GetDimensions>(place::GET_DIMENSIONS)(info.object, shape.as_mut_ptr(), rank))?;
            let mut data = ptr::null_mut::<c_void>();
            api.checked(api.function::<Get<*mut c_void>>(place::GET_TENSOR_MUTABLE_DATA)(value.object, &mut data))?;
            let data = if count == 0 { vec![] } else { std::slice::from_raw_parts(data.cast::<f32>(), count).to_vec() };
            Ok(Tensor { shape, data })
        }
    }
}

/// A value whose numbers belong to a [`Tensor`] on our side.
struct Lent<'a> {
    object: Object,
    _value: Owned,
    _data: std::marker::PhantomData<&'a ()>,
}
