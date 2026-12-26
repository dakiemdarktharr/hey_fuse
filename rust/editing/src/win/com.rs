//! Late-bound Office objects, so no Office interop has to ship with Fuse. Dropping a [`Com`] releases it;
//! a leftover reference would keep PowerPoint running after the user closes it.

use std::fmt;
use std::mem::ManuallyDrop;

use windows::Win32::Foundation::{DISP_E_MEMBERNOTFOUND, DISP_E_PARAMNOTFOUND, DISP_E_TYPEMISMATCH};
use windows::Win32::Media::Audio::{CoRegisterMessageFilter, IMessageFilter, IMessageFilter_Impl};
use windows::Win32::Media::HTASK;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, CLSIDFromProgID, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoUninitialize, DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPATCH_PROPERTYPUT, DISPATCH_PROPERTYPUTREF,
    DISPPARAMS, EXCEPINFO, IDispatch, INTERFACEINFO,
};
use windows::Win32::System::Ole::{DISPID_PROPERTYPUT, GetActiveObject};
use windows::Win32::System::Variant::{VAR_CHANGE_FLAGS, VARENUM, VARIANT, VT_BOOL, VT_BSTR, VT_ERROR, VT_I4, VT_R8, VariantChangeType};
use windows::core::{BSTR, GUID, HRESULT, HSTRING, Interface, PCWSTR, implement};

#[cfg(test)]
pub mod served;

/// What an app answered when it refused a call.
#[derive(Clone, Debug, PartialEq)]
pub struct ComError {
    pub code: HRESULT,
    pub text: String,
}

impl ComError {
    fn at(name: &str, error: &windows::core::Error) -> Self {
        Self { code: error.code(), text: format!("{name}: {}", error.message()) }
    }
}

impl fmt::Display for ComError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (0x{:08X})", self.text, self.code.0)
    }
}

type ComResult<T> = Result<T, ComError>;

/// Makes this thread one that may talk to Office, until dropped. Every [`Com`] must be gone by then.
pub struct Apartment(());

impl Apartment {
    pub fn enter() -> ComResult<Self> {
        // SAFETY: balanced by `drop`, on this thread: the caller keeps the value where it made it.
        unsafe {
            let started = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            if started.is_err() {
                return Err(ComError::at("CoInitializeEx", &started.into()));
            }
            let filter: IMessageFilter = BusyFilter.into();
            // Without the filter calls still work; they only fail sooner when PowerPoint is busy.
            let _ = CoRegisterMessageFilter(&filter, None);
        }
        Ok(Self(()))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: ends what `enter` began.
        unsafe {
            let _ = CoRegisterMessageFilter(None, None);
            CoUninitialize();
        }
    }
}

/// PowerPoint refuses calls while it is busy for a moment, such as during typing. Wait a little instead of failing.
#[implement(IMessageFilter)]
struct BusyFilter;

const GIVE_UP_AFTER_MS: u32 = 5000;
const RETRY_IN_MS: u32 = 150;
const GIVE_UP: u32 = u32::MAX;
const KEEP_WAITING: u32 = 2; // PENDINGMSG_WAITDEFPROCESS

impl IMessageFilter_Impl for BusyFilter_Impl {
    fn HandleInComingCall(&self, _: u32, _: HTASK, _: u32, _: *const INTERFACEINFO) -> u32 {
        0
    }
    fn RetryRejectedCall(&self, _: HTASK, ticks: u32, _: u32) -> u32 {
        if ticks < GIVE_UP_AFTER_MS { RETRY_IN_MS } else { GIVE_UP }
    }
    fn MessagePending(&self, _: HTASK, _: u32, _: u32) -> u32 {
        KEEP_WAITING
    }
}

/// The id under which a program announced itself, or `None` when it is not installed.
pub fn class_of(program: &str) -> Option<GUID> {
    // SAFETY: the string outlives the call.
    unsafe { CLSIDFromProgID(&HSTRING::from(program)) }.ok()
}

/// The argument a call leaves out.
pub fn missing() -> VARIANT {
    let mut value = VARIANT::default();
    // SAFETY: writes a plain number and the kind that says so.
    unsafe {
        let inner = &mut *value.Anonymous.Anonymous;
        inner.vt = VT_ERROR;
        inner.Anonymous.scode = DISP_E_PARAMNOTFOUND.0;
    }
    value
}

/// An object of another program. Names may be paths: `text("TextFrame.TextRange.Text")` lets go of what lies between.
#[derive(Clone)]
pub struct Com(IDispatch);

impl From<IDispatch> for Com {
    fn from(object: IDispatch) -> Self {
        Self(object)
    }
}

impl From<&Com> for VARIANT {
    fn from(object: &Com) -> Self {
        object.0.clone().into()
    }
}

impl Com {
    /// The running instance, if it announced itself.
    pub fn running(class: &GUID) -> Option<Self> {
        let mut found = None;
        // SAFETY: Windows fills `found` with a reference we then own.
        unsafe { GetActiveObject(class, None, &mut found) }.ok()?;
        found?.cast().ok().map(Self)
    }

    pub fn create(class: &GUID) -> ComResult<Self> {
        // SAFETY: takes no pointers that outlive the call.
        unsafe { CoCreateInstance(class, None, CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER) }
            .map(Self)
            .map_err(|e| ComError::at("CoCreateInstance", &e))
    }

    pub fn int(&self, path: &str) -> ComResult<i32> {
        self.read(path)?.int()
    }
    pub fn is(&self, path: &str) -> ComResult<bool> {
        self.read(path)?.bool()
    }
    pub fn float(&self, path: &str) -> ComResult<f64> {
        self.read(path)?.float()
    }
    pub fn text(&self, path: &str) -> ComResult<String> {
        self.read(path)?.text()
    }
    pub fn object(&self, path: &str) -> ComResult<Com> {
        self.read(path)?.object()
    }
    fn read(&self, path: &str) -> ComResult<Answer> {
        self.call(path, [])
    }

    /// One of a collection, counted from 1.
    pub fn item(&self, collection: &str, number: i32) -> ComResult<Com> {
        self.object(collection)?.call("Item", [number.into()])?.object()
    }

    /// Runs a method, or reads a property that takes arguments. Automation does not tell the two apart.
    pub fn call<const N: usize>(&self, path: &str, arguments: [VARIANT; N]) -> ComResult<Answer> {
        let (owner, name) = self.owner(path)?;
        let value = owner.as_ref().unwrap_or(self).invoke(name, DISPATCH_METHOD | DISPATCH_PROPERTYGET, arguments.into())?;
        Ok(Answer { name: name.into(), value })
    }

    pub fn set(&self, path: &str, value: impl Into<VARIANT>) -> ComResult<()> {
        let (owner, name) = self.owner(path)?;
        let owner = owner.as_ref().unwrap_or(self);
        let value = value.into();
        match owner.invoke(name, DISPATCH_PROPERTYPUT, vec![value.clone()]) {
            // Some objects take another object only by reference.
            Err(e) if e.code == DISP_E_MEMBERNOTFOUND => owner.invoke(name, DISPATCH_PROPERTYPUTREF, vec![value]),
            done => done,
        }
        .map(drop)
    }

    fn owner<'a>(&self, path: &'a str) -> ComResult<(Option<Com>, &'a str)> {
        match path.rsplit_once('.') {
            Some((before, name)) => Ok((Some(self.object(before)?), name)),
            None => Ok((None, path)),
        }
    }

    fn invoke(&self, name: &str, flags: DISPATCH_FLAGS, mut arguments: Vec<VARIANT>) -> ComResult<VARIANT> {
        let wide = HSTRING::from(name);
        let mut id = 0;
        // SAFETY: one name in, one id out.
        unsafe { self.0.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(wide.as_ptr()), 1, 0, &mut id) }.map_err(|e| ComError::at(name, &e))?;

        arguments.reverse(); // the order automation wants
        let mut put = DISPID_PROPERTYPUT;
        let is_put = flags == DISPATCH_PROPERTYPUT || flags == DISPATCH_PROPERTYPUTREF;
        let parameters = DISPPARAMS {
            rgvarg: arguments.as_mut_ptr(),
            cArgs: arguments.len() as u32,
            rgdispidNamedArgs: if is_put { &mut put } else { std::ptr::null_mut() },
            cNamedArgs: u32::from(is_put),
        };
        let mut result = VARIANT::default();
        let mut thrown = EXCEPINFO::default();
        // SAFETY: the parameters point at `arguments` and `put`, which outlive the call; the outputs are valid for writes.
        let done = unsafe { self.0.Invoke(id, &GUID::zeroed(), 0, flags, &parameters, Some(&mut result), Some(&mut thrown), None) };
        let thrown = Thrown::take(thrown);
        match done {
            Ok(()) => Ok(result),
            Err(e) => Err(thrown.explain(name, &e)),
        }
    }
}

/// What the other side said when it threw.
struct Thrown {
    code: HRESULT,
    description: BSTR,
}

impl Thrown {
    fn take(mut info: EXCEPINFO) -> Self {
        if let Some(fill_in) = info.pfnDeferredFillIn {
            // SAFETY: the other side left this so the texts are only made when somebody wants them.
            unsafe { _ = fill_in(&mut info) };
        }
        let EXCEPINFO { bstrSource, bstrDescription, bstrHelpFile, scode, .. } = info;
        drop((ManuallyDrop::into_inner(bstrSource), ManuallyDrop::into_inner(bstrHelpFile))); // ours to free
        Self { code: HRESULT(scode), description: ManuallyDrop::into_inner(bstrDescription) }
    }

    fn explain(self, name: &str, error: &windows::core::Error) -> ComError {
        if self.description.is_empty() {
            return ComError::at(name, error);
        }
        let code = if self.code.is_err() { self.code } else { error.code() };
        ComError { code, text: format!("{name}: {}", String::from_utf16_lossy(&self.description)) }
    }
}

/// What a call gave back, read as the kind the caller expects.
pub struct Answer {
    name: String,
    value: VARIANT,
}

impl Answer {
    pub fn int(&self) -> ComResult<i32> {
        // SAFETY: the union holds the kind it was just changed to; the same goes for the others.
        self.changed(VT_I4).map(|v| unsafe { v.Anonymous.Anonymous.Anonymous.lVal })
    }
    pub fn bool(&self) -> ComResult<bool> {
        self.changed(VT_BOOL).map(|v| unsafe { v.Anonymous.Anonymous.Anonymous.boolVal }.0 != 0)
    }
    pub fn float(&self) -> ComResult<f64> {
        self.changed(VT_R8).map(|v| unsafe { v.Anonymous.Anonymous.Anonymous.dblVal })
    }
    pub fn text(&self) -> ComResult<String> {
        self.changed(VT_BSTR).map(|v| String::from_utf16_lossy(unsafe { &v.Anonymous.Anonymous.Anonymous.bstrVal }))
    }

    /// `None` where the other side has nothing.
    pub fn object_or_none(&self) -> Option<Com> {
        IDispatch::try_from(&self.value).ok().map(Com)
    }
    pub fn object(&self) -> ComResult<Com> {
        self.object_or_none().ok_or_else(|| ComError {
            code: DISP_E_TYPEMISMATCH,
            text: format!("{} is not an object (kind {})", self.name, self.value.vt().0),
        })
    }

    fn changed(&self, kind: VARENUM) -> ComResult<VARIANT> {
        let mut changed = VARIANT::default();
        // SAFETY: both are valid; Windows leaves the target empty when it fails.
        unsafe { VariantChangeType(&mut changed, &self.value, VAR_CHANGE_FLAGS(0), kind) }.map_err(|e| ComError::at(&self.name, &e))?;
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small automation object every Windows has, loaded into the test itself.
    fn dictionary() -> Com {
        Com::create(&class_of("Scripting.Dictionary").unwrap()).unwrap()
    }

    #[test]
    fn reads_writes_and_calls_an_automation_object() {
        std::thread::spawn(|| {
            let _apartment = Apartment::enter().unwrap();
            let words = dictionary();
            words.call("Add", ["một".into(), 12.5f32.into()]).unwrap();
            words.call("Add", ["two".into(), "hai".into()]).unwrap();
            assert_eq!(words.int("Count").unwrap(), 2);
            assert_eq!(words.call("Item", ["một".into()]).unwrap().float().unwrap(), 12.5);
            assert_eq!(words.call("Item", ["two".into()]).unwrap().text().unwrap(), "hai");
            assert!(words.call("Exists", ["two".into()]).unwrap().bool().unwrap());
            words.set("CompareMode", 1).unwrap_err(); // not once it holds something
            words.call("RemoveAll", []).unwrap();
            words.set("CompareMode", 1).unwrap();
            assert_eq!(words.int("CompareMode").unwrap(), 1);

            // Objects inside objects, through a path.
            let inner = dictionary();
            inner.call("Add", ["a".into(), 1.into()]).unwrap();
            words.call("Add", ["inner".into(), (&inner).into()]).unwrap();
            assert_eq!(words.call("Item", ["INNER".into()]).unwrap().object().unwrap().int("Count").unwrap(), 1);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn a_refusal_says_what_was_refused() {
        std::thread::spawn(|| {
            let _apartment = Apartment::enter().unwrap();
            let words = dictionary();
            assert!(words.int("NoSuchThing").unwrap_err().to_string().starts_with("NoSuchThing: "));
            words.call("Add", ["a".into(), 1.into()]).unwrap();
            let twice = words.call("Add", ["a".into(), 1.into()]).err().unwrap();
            assert!(twice.text.starts_with("Add: ") && twice.code.is_err(), "{twice}");
            assert!(words.object("Count").is_err());
        })
        .join()
        .unwrap();
        assert!(class_of("Fuse.NoSuchProgram").is_none());
    }
}
