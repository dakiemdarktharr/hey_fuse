//! Everything that calls Windows directly: folders, pictures, and ending a program with all it started.

use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use fuse_contracts::Png;
use windows::Win32::Foundation::{FILETIME, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Globalization::{NORM_FORM, NormalizationC, NormalizeString};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_ContainerFormatPng, GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat32bppBGRA,
    IWICBitmapSource, IWICImagingFactory, WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant, WICConvertBitmapSource,
    WICDecodeMetadataCacheOnLoad, WICRect,
};
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::StructuredStorage::PROPBAG2;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IStream, STREAM_SEEK_END, STREAM_SEEK_SET};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::IO::CancelIoEx;
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
    WaitForSingleObject,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_Profile, FOLDERID_RoamingAppData, KF_FLAG_DEFAULT, SHCreateMemStream, SHGetKnownFolderPath,
};
use windows::core::{Error, GUID, HSTRING, Interface, PWSTR, Result, init_mta, w};

// ---------------------------------------------------------------- folders and small things

pub fn roaming_app_data() -> PathBuf {
    known_folder(&FOLDERID_RoamingAppData)
}
pub fn local_app_data() -> PathBuf {
    known_folder(&FOLDERID_LocalAppData)
}
/// The user's own folder.
pub fn profile() -> PathBuf {
    known_folder(&FOLDERID_Profile)
}

fn known_folder(id: &GUID) -> PathBuf {
    // SAFETY: Windows allocates the string, also when it fails, and we free it after copying.
    unsafe {
        let Ok(path) = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) else { return PathBuf::new() };
        let folder = PathBuf::from(String::from_utf16_lossy(path.as_wide()));
        CoTaskMemFree(Some(path.0 as *const c_void));
        folder
    }
}

/// Such as `C:\Windows\System32`.
pub fn system_folder() -> PathBuf {
    let mut room = [0; 260];
    // SAFETY: the slice is passed with its length.
    let length = unsafe { GetSystemDirectoryW(Some(&mut room)) } as usize;
    PathBuf::from(String::from_utf16_lossy(room.get(..length).unwrap_or_default()))
}

/// What the user may still write to the drive of this folder, in bytes.
pub fn free_bytes(folder: &Path) -> io::Result<u64> {
    let mut free = 0;
    // SAFETY: the string and the number outlive the call.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(folder), Some(&mut free), None, None) }?;
    Ok(free)
}

/// Random hexadecimal digits, for names nobody can guess.
pub fn random_hex<const BYTES: usize>() -> String {
    let mut bytes = [0; BYTES];
    // SAFETY: the buffer is valid for writes.
    let status = unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    // A name that can be guessed would let text on the screen close its own fence.
    assert!(status.is_ok(), "Windows gave no random numbers: {status:?}");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Unicode form C: each accent joined with its letter. Text Windows cannot convert is given back as it was.
pub fn composed(text: &str) -> String {
    normalized(text, NormalizationC)
}

/// Unicode form D: each accent apart from its letter, as some keyboards write Vietnamese.
#[cfg(test)]
pub fn decomposed(text: &str) -> String {
    normalized(text, windows::Win32::Globalization::NormalizationD)
}

fn normalized(text: &str, form: NORM_FORM) -> String {
    if text.is_ascii() {
        return text.into();
    }
    let source: Vec<u16> = std::ffi::OsStr::new(text).encode_wide().collect();
    // SAFETY: the slice is passed with its length.
    let guess = unsafe { NormalizeString(form, &source, None) };
    let mut room = vec![0; usize::try_from(guess).unwrap_or(0).max(source.len())];
    // The first answer is only an estimate. When the room turns out too small, Windows says how much more it takes.
    for _ in 0..10 {
        // SAFETY: as above, for both slices.
        let length = unsafe { NormalizeString(form, &source, Some(&mut room)) };
        if length > 0 {
            return String::from_utf16_lossy(&room[..length as usize]);
        }
        let needed = length.unsigned_abs() as usize;
        if needed <= room.len() {
            break;
        }
        room.resize(needed, 0);
    }
    text.into()
}

// ---------------------------------------------------------------- programs

/// Waits for a program or a thread to end. False when it takes longer.
pub fn wait(handle: BorrowedHandle<'_>, time: Duration) -> bool {
    let ms = u32::try_from(time.as_millis()).unwrap_or(u32::MAX - 1);
    // SAFETY: the handle is open for as long as it is borrowed.
    unsafe { WaitForSingleObject(HANDLE(handle.as_raw_handle()), ms) == WAIT_OBJECT_0 }
}

/// Ends a read or write that another thread is waiting in. Nothing happens when there is none.
pub fn stop_io(pipe: &OwnedHandle) {
    // SAFETY: the handle is open.
    let _ = unsafe { CancelIoEx(HANDLE(pipe.as_raw_handle()), None) };
}

fn started(process: &OwnedHandle) -> Option<u64> {
    let (mut created, mut other) = (FILETIME::default(), [FILETIME::default(); 3]);
    let [exit, kernel, user] = &mut other;
    // SAFETY: the handle is open and the four times are valid for writes.
    unsafe { GetProcessTimes(HANDLE(process.as_raw_handle()), &mut created, exit, kernel, user) }.ok()?;
    Some(u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
}

/// A running program by its number, to wait for it or end it.
pub fn open(id: u32) -> Option<OwnedHandle> {
    // SAFETY: takes no pointers; the handle is owned from here on.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, id).ok()?;
        Some(OwnedHandle::from_raw_handle(handle.0))
    }
}

/// Every program running now, with the one that started it: (its id, the id of its parent).
fn running() -> Vec<(u32, u32)> {
    let mut found = vec![];
    // SAFETY: the entry carries its own size, and the snapshot is closed by its owner.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return found };
        let snapshot = OwnedHandle::from_raw_handle(snapshot.0);
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(HANDLE(snapshot.as_raw_handle()), &mut entry);
        while more.is_ok() {
            found.push((entry.th32ProcessID, entry.th32ParentProcessID));
            more = Process32NextW(HANDLE(snapshot.as_raw_handle()), &mut entry);
        }
    }
    found
}

/// Ends a program and the ones it started, as .NET does: by who started whom. A job object would also end what only passed through
/// it, such as the user's browser when Claude Code opened the sign-in page in it.
pub fn end_tree(process: BorrowedHandle<'_>, id: u32) {
    let Ok(process) = process.try_clone_to_owned() else { return };
    let everyone = running();
    let mut tree = vec![(id, process)];
    let mut at = 0;
    while let Some((parent, handle)) = tree.get(at) {
        // Windows gives numbers of ended programs to new ones, so a child must also be younger than its parent.
        let born = started(handle);
        let children = everyone.iter().filter(|(child, of)| of == parent && child != parent).filter_map(|(child, _)| {
            let handle = open(*child)?;
            (born.is_some() && started(&handle) >= born).then_some((*child, handle))
        });
        let children: Vec<_> = children.collect();
        tree.extend(children);
        at += 1;
    }
    for (_, handle) in &tree {
        // SAFETY: the handle is open. Ending something that has ended only gives an error.
        let _ = unsafe { TerminateProcess(HANDLE(handle.as_raw_handle()), 1) };
    }
    // Windows ends them a moment later, and until then they hold their files.
    let until = Instant::now() + Duration::from_secs(5);
    for (_, handle) in &tree {
        wait(handle.as_handle(), until.saturating_duration_since(Instant::now()));
    }
}

// ---------------------------------------------------------------- pictures

fn imaging() -> Result<IWICImagingFactory> {
    static COM: OnceLock<Result<()>> = OnceLock::new();
    COM.get_or_init(init_mta).clone()?;
    // SAFETY: COM is ready on every thread.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// A picture in one of the two formats used here: with an alpha channel, or without one when the file has none.
fn decode(factory: &IWICImagingFactory, file: &[u8]) -> Result<IWICBitmapSource> {
    // SAFETY: the stream copies the bytes, and COM objects keep what they need alive.
    unsafe {
        let stream = SHCreateMemStream(Some(file)).ok_or_else(Error::from_thread)?;
        let frame = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?.GetFrame(0)?;
        let is_plain = frame.GetPixelFormat()? == GUID_WICPixelFormat24bppBGR;
        WICConvertBitmapSource(if is_plain { &GUID_WICPixelFormat24bppBGR } else { &GUID_WICPixelFormat32bppBGRA }, &frame)
    }
}

/// Width and height.
fn size(image: &IWICBitmapSource) -> Result<(u32, u32)> {
    let (mut width, mut height) = (0, 0);
    // SAFETY: both numbers are valid for writes.
    unsafe { image.GetSize(&mut width, &mut height) }?;
    Ok((width, height))
}

/// A PNG, or a JPEG of the quality given, from 0 to 1.
fn encode(factory: &IWICImagingFactory, image: &IWICBitmapSource, jpeg_quality: Option<f32>) -> Result<Png> {
    // SAFETY: every pointer is to a local that outlives its call.
    unsafe {
        let stream = SHCreateMemStream(None).ok_or_else(Error::from_thread)?;
        let container = if jpeg_quality.is_some() { &GUID_ContainerFormatJpeg } else { &GUID_ContainerFormatPng };
        let encoder = factory.CreateEncoder(container, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut frame, mut options) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut options)?;
        let frame = frame.ok_or_else(Error::empty)?;
        if let (Some(quality), Some(options)) = (jpeg_quality, &options) {
            // Windows only reads the name.
            let name = PROPBAG2 { pstrName: PWSTR(w!("ImageQuality").0.cast_mut()), ..Default::default() };
            options.Write(1, &name, &VARIANT::from(quality))?;
        }
        frame.Initialize(options.as_ref())?;
        let (width, height) = size(image)?;
        frame.SetSize(width, height)?;
        let mut format = if jpeg_quality.is_some() { GUID_WICPixelFormat24bppBGR } else { image.GetPixelFormat()? };
        frame.SetPixelFormat(&mut format)?;
        frame.WriteSource(&WICConvertBitmapSource(&format, image)?, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()?;
        read_all(&stream)
    }
}

fn read_all(stream: &IStream) -> Result<Png> {
    let (mut size, mut read) = (0, 0);
    // SAFETY: `bytes` is valid for writes of the length given.
    unsafe {
        stream.Seek(0, STREAM_SEEK_END, Some(&mut size))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut bytes = vec![0; size as usize];
        stream.Read(bytes.as_mut_ptr() as *mut c_void, bytes.len() as u32, Some(&mut read)).ok()?;
        if read as usize == bytes.len() { Ok(bytes.into()) } else { Err(Error::empty()) }
    }
}

/// Cuts a rectangle out of a picture.
pub fn crop(png: &[u8], x: i32, y: i32, width: i32, height: i32) -> Result<Png> {
    let factory = imaging()?;
    let image = decode(&factory, png)?;
    // SAFETY: the rectangle outlives the call, which refuses one that is not inside the picture.
    let cut = unsafe {
        let clipper = factory.CreateBitmapClipper()?;
        clipper.Initialize(&image, &WICRect { X: x, Y: y, Width: width, Height: height })?;
        clipper.cast()?
    };
    encode(&factory, &cut, None)
}

/// The picture at this size. None when it has it already.
pub fn resized(png: &[u8], width: u32, height: u32) -> Result<Option<Png>> {
    let factory = imaging()?;
    let image = decode(&factory, png)?;
    if size(&image)? == (width, height) {
        return Ok(None);
    }
    // SAFETY: takes no pointers besides the picture, which is alive.
    let scaled = unsafe {
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&image, width, height, WICBitmapInterpolationModeFant)?;
        scaler.cast()?
    };
    encode(&factory, &scaled, None).map(Some)
}

pub fn to_jpeg(picture: &[u8], quality: f32) -> Result<Png> {
    let factory = imaging()?;
    encode(&factory, &decode(&factory, picture)?, Some(quality))
}

/// A picture of any type Windows can read.
pub fn to_png(picture: &[u8]) -> Result<Png> {
    let factory = imaging()?;
    encode(&factory, &decode(&factory, picture)?, None)
}

/// For tests: a PNG of pixels in the order blue, green, red, alpha; and back.
#[cfg(test)]
pub mod test_pictures {
    use super::*;

    pub fn png(width: u32, height: u32, pixels: &[u8]) -> Png {
        let factory = imaging().unwrap();
        // SAFETY: CreateBitmapFromMemory copies the pixels after checking their length against the size.
        let bitmap = unsafe { factory.CreateBitmapFromMemory(width, height, &GUID_WICPixelFormat32bppBGRA, width * 4, pixels) };
        encode(&factory, &bitmap.unwrap().cast().unwrap(), None).unwrap()
    }

    /// Width, height and the first pixel.
    pub fn look(file: &[u8]) -> (u32, u32, [u8; 4]) {
        let factory = imaging().unwrap();
        let image = decode(&factory, file).unwrap();
        let (width, height) = size(&image).unwrap();
        let mut first = [0; 4];
        // SAFETY: the rectangle and the four bytes outlive the call.
        unsafe {
            let image = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &image).unwrap();
            image.CopyPixels(&WICRect { X: 0, Y: 0, Width: 1, Height: 1 }, 4, &mut first).unwrap();
        }
        (width, height, first)
    }
}
