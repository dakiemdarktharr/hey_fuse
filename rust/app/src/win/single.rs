//! One Fuse at a time.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{CreateEventW, EVENT_ALL_ACCESS, INFINITE, SetEvent, WaitForSingleObject};
use windows::core::HSTRING;

use super::access::ForUser;

/// The signal a second Fuse gives the first one, which then shows its settings, because a tray icon is easy to miss.
pub struct Instance {
    signal: Arc<OwnedHandle>,
    pub is_first: bool,
    /// The thread that waits for later starts, and whether it is to end.
    listening: Mutex<Option<JoinHandle<()>>>,
    is_over: Arc<AtomicBool>,
}

impl Instance {
    /// Fails when the name belongs to something this Fuse may not talk to.
    pub fn new(name: &str) -> Result<Self, String> {
        let rules = ForUser::new(EVENT_ALL_ACCESS.0).map_err(|e| e.to_string())?;
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: rules.descriptor(),
            ..Default::default()
        };
        // SAFETY: the string and the rules outlive the call; the handle is ours to close.
        unsafe {
            let signal = CreateEventW(Some(&security), false, false, &HSTRING::from(name)).map_err(|e| e.message())?;
            let is_first = GetLastError() != ERROR_ALREADY_EXISTS;
            let signal = Arc::new(OwnedHandle::from_raw_handle(signal.0));
            Ok(Self { signal, is_first, listening: Mutex::default(), is_over: Arc::default() })
        }
    }

    /// Tells the first one that the user opened Fuse again.
    pub fn call_first(&self) {
        // SAFETY: the handle is open.
        let _ = unsafe { SetEvent(HANDLE(self.signal.as_raw_handle())) };
    }

    /// Calls `on` for each later start, on a thread of its own that sleeps until then.
    pub fn listen(&self, on: impl Fn() + Send + 'static) -> std::io::Result<()> {
        let (signal, is_over) = (self.signal.clone(), self.is_over.clone());
        let wait = move || {
            // SAFETY: the handle stays open for as long as this thread holds it.
            while unsafe { WaitForSingleObject(HANDLE(signal.as_raw_handle()), INFINITE) } == WAIT_OBJECT_0 {
                if is_over.load(Ordering::SeqCst) {
                    return;
                }
                on();
            }
        };
        let listening = thread::Builder::new().name("Fuse opened again".into()).spawn(wait)?;
        *self.listening.lock().unwrap() = Some(listening);
        Ok(())
    }

    /// A Fuse opened from now on is the first one again.
    pub fn give_up(self) {
        let listening = self.listening.lock().unwrap().take();
        if let Some(listening) = listening {
            self.is_over.store(true, Ordering::SeqCst);
            // Wakes it.
            self.call_first();
            let _ = listening.join();
        }
    }
}

/// Another program can hold the name of the signal. Then nobody hears it, and closing without a word looks like a broken Fuse.
pub fn is_another_running() -> bool {
    let me = std::process::id();
    let all = processes();
    let Some(name) = all.iter().find(|(id, _)| *id == me).map(|(_, name)| name) else { return false };
    all.iter().any(|(id, other)| *id != me && other.eq_ignore_ascii_case(name) && session_of(*id) == session_of(me))
}

/// Without ".exe". None when it has ended.
pub fn process_name(id: u32) -> Option<String> {
    let (_, name) = processes().into_iter().find(|(process, _)| *process == id)?;
    Some(name.strip_suffix(".exe").map(str::to_owned).unwrap_or(name))
}

fn session_of(process: u32) -> Option<u32> {
    let mut session = 0;
    // SAFETY: `session` is valid for writes.
    unsafe { ProcessIdToSessionId(process, &mut session) }.ok().map(|()| session)
}

fn processes() -> Vec<(u32, String)> {
    let mut found = vec![];
    // SAFETY: the snapshot handle is owned and closed once; `entry` says its size and outlives the calls.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return found };
        let _close = OwnedHandle::from_raw_handle(snapshot.0);
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut next = Process32FirstW(snapshot, &mut entry);
        while next.is_ok() {
            let name = entry.szExeFile.split(|c| *c == 0).next().unwrap_or_default();
            found.push((entry.th32ProcessID, String::from_utf16_lossy(name)));
            next = Process32NextW(snapshot, &mut entry);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    use windows::Win32::System::Threading::CreateMutexW;

    use crate::win::access;

    #[test]
    fn a_second_start_is_heard_by_the_first() {
        let name = format!("Fuse.Tests.{}", std::process::id());
        for _ in 0..32 {
            let first = Instance::new(&name).unwrap();
            let (send, heard) = mpsc::channel();
            first
                .listen(move || {
                    let _ = send.send(());
                })
                .unwrap();
            let second = Instance::new(&name).unwrap();
            assert!(first.is_first && !second.is_first);
            second.call_first();
            assert!(heard.recv_timeout(Duration::from_secs(10)).is_ok());
            drop(second);
            first.give_up();
            assert!(Instance::new(&name).unwrap().is_first);
        }
    }

    #[test]
    fn once_given_up_the_next_start_is_the_first() {
        let name = format!("Fuse.Tests.{}.over", std::process::id());
        let first = Instance::new(&name).unwrap();
        let (send, heard) = mpsc::channel();
        first
            .listen(move || {
                let _ = send.send(());
            })
            .unwrap();
        first.give_up();
        assert!(Instance::new(&name).unwrap().is_first);
        assert!(heard.try_recv().is_err());
    }

    #[test]
    fn the_user_may_open_it_whoever_made_it() {
        // What an administrator makes is only for administrators unless it says otherwise, and the same user's normal Fuse is none.
        let first = Instance::new(&format!("Fuse.Tests.{}.rights", std::process::id())).unwrap();
        let allowed = access::allowed(HANDLE(first.signal.as_raw_handle())).unwrap();
        assert_eq!(allowed, [(access::user_sid().unwrap(), EVENT_ALL_ACCESS.0)]);
    }

    #[test]
    fn a_name_something_else_has_is_told() {
        let name = format!("Fuse.Tests.{}.taken", std::process::id());
        // SAFETY: the string outlives the call; the handle is ours to close.
        let _theirs = unsafe { OwnedHandle::from_raw_handle(CreateMutexW(None, false, &HSTRING::from(name.as_str())).unwrap().0) };
        assert!(Instance::new(&name).is_err());
    }

    #[test]
    fn this_program_is_found_by_its_id() {
        let own = std::env::current_exe().unwrap();
        assert_eq!(process_name(std::process::id()).unwrap(), own.file_stem().unwrap().to_str().unwrap());
        assert!(!is_another_running());
    }
}
