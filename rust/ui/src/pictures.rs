//! Picture files, read and written by Windows' own codecs.

use std::sync::OnceLock;

use windows::Win32::Foundation::{WINCODEC_ERR_COMPONENTNOTFOUND, WINCODEC_ERR_IMAGESIZEOUTOFRANGE, WINCODEC_ERR_UNSUPPORTEDPIXELFORMAT};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{Error, Interface, Result};

use crate::paint::Image;

fn factory() -> Result<IWICImagingFactory> {
    static COM: OnceLock<Result<()>> = OnceLock::new();
    // SAFETY: plain calls. The multithreaded apartment then exists as long as the process, whatever thread asks.
    unsafe {
        COM.get_or_init(|| CoIncrementMTAUsage().map(|_| ())).clone()?;
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
    }
}

impl Image {
    /// Any kind of picture Windows can read. `most_high` shrinks a larger one as it is read, which costs far less memory.
    pub fn decode(file: &[u8], most_high: Option<u32>) -> Result<Self> {
        let factory = factory()?;
        // SAFETY: every pointer is to a local that outlives its call, and the stream has its own copy of the bytes.
        unsafe {
            let stream = SHCreateMemStream(Some(file)).ok_or_else(Error::from_thread)?;
            let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
            let mut source: IWICBitmapSource = decoder.GetFrame(0)?.cast()?;
            let (mut w, mut h) = (0, 0);
            source.GetSize(&mut w, &mut h)?;
            if let Some(most) = most_high.filter(|most| h > *most) {
                let scaler = factory.CreateBitmapScaler()?;
                w = ((w as f64 * most as f64 / h as f64).round() as u32).max(1);
                h = most.max(1);
                scaler.Initialize(&source, w, h, WICBitmapInterpolationModeFant)?;
                source = scaler.cast()?;
            }
            let same = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &source)?;
            let bytes = (w as usize).checked_mul(h as usize).and_then(|n| n.checked_mul(4)).filter(|n| *n <= u32::MAX as usize);
            let mut pixels = vec![0; bytes.ok_or_else(|| Error::from_hresult(WINCODEC_ERR_IMAGESIZEOUTOFRANGE))?];
            same.CopyPixels(std::ptr::null(), w * 4, &mut pixels)?;
            Ok(Self::new(w, h, pixels))
        }
    }

    pub fn encode_png(&self) -> Result<Vec<u8>> {
        let factory = factory()?;
        // SAFETY: as above; CreateBitmapFromMemory copies the pixels after checking the slice's length against the size.
        unsafe {
            let bitmap = factory.CreateBitmapFromMemory(
                self.width(),
                self.height(),
                &GUID_WICPixelFormat32bppPBGRA,
                self.width() * 4,
                self.pixels(),
            )?;
            let stream = SHCreateMemStream(None).ok_or_else(Error::from_thread)?;
            let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.ok_or_else(Error::empty)?;
            frame.Initialize(None)?;
            frame.SetSize(self.width(), self.height())?;
            let mut format = GUID_WICPixelFormat32bppBGRA;
            frame.SetPixelFormat(&mut format)?;
            frame.WriteSource(&WICConvertBitmapSource(&format, &bitmap)?, std::ptr::null())?;
            frame.Commit()?;
            encoder.Commit()?;
            let mut stat = STATSTG::default();
            stream.Stat(&mut stat, STATFLAG_NONAME)?;
            let mut bytes = vec![0; stat.cbSize as usize];
            stream.Seek(0, STREAM_SEEK_SET, None)?;
            let mut read = 0;
            stream.Read(bytes.as_mut_ptr().cast(), bytes.len() as u32, Some(&mut read)).ok()?;
            bytes.truncate(read as usize);
            Ok(bytes)
        }
    }
}

/// The file is a kind of picture Windows knows, and is cut off or wrong inside. Not said of a kind it does not know.
pub fn is_damaged(error: &Error) -> bool {
    // All of the codecs' own errors are 0x88982Fxx. A file that starts as a picture and stops there is an "unknown image format".
    error.code().0 as u32 & 0xFFFF_FF00 == 0x8898_2F00
        && ![WINCODEC_ERR_COMPONENTNOTFOUND, WINCODEC_ERR_UNSUPPORTEDPIXELFORMAT].contains(&error.code())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_comes_back_as_it_was_and_a_broken_file_says_what_it_is() {
        let pixels: Vec<u8> = (0..40 * 20).flat_map(|i| [i as u8, (i / 3) as u8, 200, 255]).collect();
        let png = Image::new(40, 20, pixels.clone()).encode_png().unwrap();
        let back = Image::decode(&png, None).unwrap();
        assert_eq!((back.width(), back.height()), (40, 20));
        assert!(back.pixels() == pixels);
        let small = Image::decode(&png, Some(5)).unwrap();
        assert_eq!((small.width(), small.height()), (10, 5));
        // Cut before any of the picture. Cut later, Windows shows what there is of it.
        let cut = Image::decode(&png[..40], None).map(|_| ()).unwrap_err();
        assert!(is_damaged(&cut), "{cut:?}");
        let words = Image::decode(b"not a picture at all", None).map(|_| ()).unwrap_err();
        assert!(!is_damaged(&words), "{words:?}");
        assert!(Image::decode(b"", None).is_err());
    }
}
