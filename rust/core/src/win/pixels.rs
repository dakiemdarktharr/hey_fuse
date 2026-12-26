//! Copying pixels off the screen or out of a window, and turning them into a PNG with the Windows codecs.

use std::ffi::c_void;
use std::sync::OnceLock;

use fuse_contracts::{PixelRect, Png, WindowHandle};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, GdiFlush, GetDC, HBITMAP,
    HDC, HGDIOBJ, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat32bppBGR, IWICBitmapSource,
    IWICImagingFactory, WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant, WICConvertBitmapSource,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IStream, STREAM_SEEK_END, STREAM_SEEK_SET};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::PW_RENDERFULLCONTENT;
use windows::core::{Error, Interface, Owned, Result, init_mta};

use super::hwnd;

/// The screen's device context, given back when dropped.
struct ScreenDc(HDC);

impl ScreenDc {
    fn get() -> Self {
        // SAFETY: takes no pointers. A null context makes the calls that use it fail.
        Self(unsafe { GetDC(None) })
    }
}

impl Drop for ScreenDc {
    fn drop(&mut self) {
        // SAFETY: got on this thread and used by nobody after this.
        unsafe { ReleaseDC(None, self.0) };
    }
}

/// A picture in memory that Windows can draw on. All of it is freed on drop.
struct Canvas {
    memory: HDC,
    /// What was selected before our bitmap; it must be back before the context goes.
    old: HGDIOBJ,
    _bitmap: Owned<HBITMAP>,
    bits: *const u8,
    bytes: usize,
}

impl Canvas {
    fn new(screen: &ScreenDc, width: i32, height: i32) -> Result<Self> {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // negative: rows from top to bottom
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        // SAFETY: `info` and `bits` outlive the calls. On failure the context is deleted here, otherwise by Drop.
        unsafe {
            let memory = CreateCompatibleDC(Some(screen.0));
            if memory.is_invalid() {
                return Err(Error::from_thread());
            }
            match CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bitmap) => Ok(Self {
                    memory,
                    old: SelectObject(memory, bitmap.into()),
                    _bitmap: Owned::new(bitmap),
                    bits: bits as *const u8,
                    bytes: width as usize * height as usize * 4,
                }),
                Err(e) => {
                    let _ = DeleteDC(memory);
                    Err(e)
                }
            }
        }
    }

    /// Four bytes a pixel: blue, green, red and one that means nothing.
    fn pixels(&self) -> &[u8] {
        // SAFETY: Windows made the bitmap with exactly this many bytes, and they live as long as it. The flush ends any drawing
        // still queued, and nothing draws while the slice is borrowed.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, self.bytes)
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: both belong to this canvas. The bitmap is freed after this, once it is no longer selected.
        unsafe {
            SelectObject(self.memory, self.old);
            let _ = DeleteDC(self.memory);
        }
    }
}

/// What the screen shows in the area, whatever windows are there.
pub fn copy_screen(area: PixelRect) -> Result<Vec<u8>> {
    let screen = ScreenDc::get();
    let canvas = Canvas::new(&screen, area.width, area.height)?;
    // SAFETY: both contexts are alive, and the canvas has the size copied.
    unsafe { BitBlt(canvas.memory, 0, 0, area.width, area.height, Some(screen.0), area.x, area.y, SRCCOPY) }?;
    Ok(canvas.pixels().to_vec())
}

/// The window as it draws itself. Waits as long as its app takes to answer.
pub fn render_window(window: WindowHandle, width: i32, height: i32) -> Result<Vec<u8>> {
    let canvas = Canvas::new(&ScreenDc::get(), width, height)?;
    // Full content takes DirectX and browser windows from the compositor, not only what GDI draws.
    // SAFETY: the canvas is alive; Windows checks the window.
    unsafe { PrintWindow(hwnd(window), canvas.memory, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)) }.ok()?;
    Ok(canvas.pixels().to_vec())
}

/// A PNG of 32-bit pixels, resized when the target differs.
pub fn encode_png(pixels: &[u8], (width, height): (i32, i32), target: (i32, i32)) -> Result<Png> {
    static COM: OnceLock<Result<()>> = OnceLock::new();
    COM.get_or_init(init_mta).clone()?;
    let (width, height, target_width, target_height) = (width as u32, height as u32, target.0 as u32, target.1 as u32);
    // SAFETY: COM is ready on every thread. Every pointer is to a local that outlives its call, and CreateBitmapFromMemory copies
    // the pixels after checking the slice's length against the size.
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap = factory.CreateBitmapFromMemory(width, height, &GUID_WICPixelFormat32bppBGR, width * 4, pixels)?;
        let mut image: IWICBitmapSource = bitmap.cast()?;
        if (width, height) != (target_width, target_height) {
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(&image, target_width, target_height, WICBitmapInterpolationModeFant)?;
            image = scaler.cast()?;
        }

        let stream = SHCreateMemStream(None).ok_or_else(Error::from_thread)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(Error::empty)?;
        frame.Initialize(None)?;
        frame.SetSize(target_width, target_height)?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format)?;
        frame.WriteSource(&WICConvertBitmapSource(&format, &image)?, std::ptr::null())?;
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
