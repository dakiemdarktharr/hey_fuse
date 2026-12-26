//! Automation objects made of plain Rust, so that a test can stand in for another program.

use std::sync::Mutex;

use windows::Win32::Foundation::{DISP_E_EXCEPTION, E_FAIL, E_NOTIMPL};
use windows::Win32::System::Com::{IDispatch_Impl, ITypeInfo};

use super::*;

/// `Err` is what the program says when it throws.
pub type Served = Result<VARIANT, String>;

pub trait Object: Send + Sync + 'static {
    fn invoke(&self, name: &str, arguments: &[Answer], is_put: bool) -> Served;
}

pub fn serve(object: impl Object) -> Com {
    Com(Server(Box::new(object)).into())
}

#[implement(IDispatch)]
struct Server(Box<dyn Object>);

/// Every name asked for so far; its place is its id.
static NAMES: Mutex<Vec<String>> = Mutex::new(vec![]);

impl IDispatch_Impl for Server_Impl {
    fn GetTypeInfoCount(&self) -> windows::core::Result<u32> {
        Ok(0)
    }
    fn GetTypeInfo(&self, _: u32, _: u32) -> windows::core::Result<ITypeInfo> {
        Err(E_NOTIMPL.into())
    }

    fn GetIDsOfNames(&self, _: *const GUID, names: *const PCWSTR, _: u32, _: u32, ids: *mut i32) -> windows::core::Result<()> {
        // SAFETY: `Com::invoke` asks for exactly one name.
        let name = unsafe { (*names).to_string() }?;
        let mut known = NAMES.lock().unwrap();
        let id = known.iter().position(|n| *n == name).unwrap_or_else(|| {
            known.push(name);
            known.len() - 1
        });
        // SAFETY: as above.
        unsafe { *ids = id as i32 };
        Ok(())
    }

    fn Invoke(
        &self,
        id: i32,
        _: *const GUID,
        _: u32,
        flags: DISPATCH_FLAGS,
        parameters: *const DISPPARAMS,
        result: *mut VARIANT,
        thrown: *mut EXCEPINFO,
        _: *mut u32,
    ) -> windows::core::Result<()> {
        let name = NAMES.lock().unwrap()[id as usize].clone();
        // SAFETY: `Com::invoke` gives valid parameters and outputs.
        unsafe {
            let count = (*parameters).cArgs as usize;
            let given = if count == 0 { &[] } else { std::slice::from_raw_parts((*parameters).rgvarg, count) };
            let arguments: Vec<_> = given.iter().rev().map(|value| Answer { name: name.clone(), value: value.clone() }).collect();
            match self.0.invoke(&name, &arguments, flags == DISPATCH_PROPERTYPUT) {
                Ok(value) => *result = value,
                Err(why) => {
                    (*thrown).bstrDescription = ManuallyDrop::new(BSTR::from(why));
                    (*thrown).scode = E_FAIL.0;
                    return Err(DISP_E_EXCEPTION.into());
                }
            }
        }
        Ok(())
    }
}
