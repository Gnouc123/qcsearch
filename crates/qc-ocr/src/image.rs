//! Đổi ảnh và trang PDF thành ảnh xám, bằng các bộ giải mã có sẵn của Windows.
#![allow(unsafe_code)]

use std::io;

use qc_core::text::wtf8_to_utf16;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::Streams::{IRandomAccessStream, InMemoryRandomAccessStream};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IStream};
use windows::Win32::System::WinRT::{
    CreateRandomAccessStreamOnFile, CreateStreamOverRandomAccessStream, RO_INIT_MULTITHREADED, RoInitialize,
};
use windows::core::{HSTRING, Interface, PCWSTR, Result, w};

/// Không nhận dạng quá chừng này trang của một file.
const MAX_PAGES: u32 = 50;
/// Trung bình mỗi trang có chừng này chữ trở lên thì PDF không phải bản quét. Bản quét có thể vẫn có vài chữ,
/// như dòng "Scanned with CamScanner".
const LETTERS_PER_PAGE: u32 = 60;
const PDF_DPI: f64 = 150.0;
/// Ảnh lớn hơn được thu nhỏ cho nhanh. Trang A4 ở 200 dpi vừa bằng mức này.
const MOST_PIXELS: f64 = 4e6;
/// Bộ nhận dạng không nhận ảnh có cạnh dài hơn 10.000.
const LONGEST: f64 = 9_000.0;
/// Từ chối ảnh khai kích thước vô lý, để file bẫy không chiếm hết bộ nhớ.
const TOO_MANY: f64 = 2.5e8;
/// Nhỏ hơn thế này thì là biểu tượng.
const TINY: (u32, u32) = (64, 40);
const GENERIC_READ_ONLY: u32 = 0;

/// Ảnh xám, mỗi điểm một byte, không có byte thừa giữa các dòng.
pub struct Gray {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

pub struct Opener(IWICImagingFactory);

pub enum File {
    Picture { factory: IWICImagingFactory, decoder: IWICBitmapDecoder, pages: u32 },
    Pdf { factory: IWICImagingFactory, document: PdfDocument, pages: u32 },
}

impl Opener {
    pub fn new() -> io::Result<Self> {
        // SAFETY: luồng này chưa dùng COM; tiến trình kết thúc cùng nó nên không cần trả lại.
        let factory = unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)
                .and_then(|()| CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER))
        };
        Ok(Self(factory?))
    }

    /// `path` là WTF-8.
    pub fn open(&self, path: &[u8]) -> Result<File> {
        let factory = self.0.clone();
        let name = HSTRING::from_wide(&wtf8_to_utf16(path));
        if path.len() > 4 && path[path.len() - 4..].eq_ignore_ascii_case(b".pdf") {
            // SAFETY: đường dẫn kết thúc bằng 0.
            let stream: IRandomAccessStream = unsafe { CreateRandomAccessStreamOnFile(&name, GENERIC_READ_ONLY) }?;
            let document = PdfDocument::LoadFromStreamAsync(&stream)?.join()?;
            let pages = document.PageCount()?;
            return Ok(File::Pdf { factory, document, pages });
        }
        // SAFETY: như trên.
        unsafe {
            let decoder =
                factory.CreateDecoderFromFilename(&name, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
            // Bản fax và bản quét TIFF có nhiều trang; các loại khác nếu có nhiều hình thì là ảnh động.
            let many = decoder.GetContainerFormat()? == GUID_ContainerFormatTiff;
            let pages = if many { decoder.GetFrameCount()? } else { 1 };
            Ok(File::Picture { factory, decoder, pages })
        }
    }
}

impl File {
    pub fn wanted_pages(&self, letters: u32) -> u32 {
        match self {
            Self::Pdf { pages, .. } if letters >= pages.saturating_mul(LETTERS_PER_PAGE) => 0,
            Self::Pdf { pages, .. } | Self::Picture { pages, .. } => (*pages).min(MAX_PAGES),
        }
    }

    /// `None` nếu trang quá nhỏ để có chữ.
    pub fn page(&self, n: u32) -> Result<Option<Gray>> {
        match self {
            Self::Picture { factory, decoder, .. } => {
                // SAFETY: các đối tượng còn sống cùng `self`.
                let frame = unsafe { decoder.GetFrame(n) }?;
                let turn = turn_of(&frame);
                let Some(source) = resized(factory, &frame)? else { return Ok(None) };
                Ok(Some(turned(gray(factory, &source)?, turn)))
            }
            Self::Pdf { factory, document, .. } => {
                let page = document.GetPage(n)?;
                let size = page.Size()?;
                // Kích thước tính theo 1/96 inch.
                let (w, h) = (f64::from(size.Width), f64::from(size.Height));
                let zoom = (PDF_DPI / 96.0).min(most_zoom(w, h));
                let options = PdfPageRenderOptions::new()?;
                options.SetDestinationWidth(((w * zoom) as u32).max(1))?;
                options.SetDestinationHeight(((h * zoom) as u32).max(1))?;
                let picture = InMemoryRandomAccessStream::new()?;
                page.RenderWithOptionsToStreamAsync(&picture, &options)?.join()?;
                // SAFETY: luồng vừa tạo và sống hết khối này; con trỏ rỗng nghĩa là không chọn hãng nào.
                let frame = unsafe {
                    let stream: IStream = CreateStreamOverRandomAccessStream(&picture)?;
                    let none = std::ptr::null();
                    factory.CreateDecoderFromStream(&stream, none, WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?
                };
                Ok(Some(gray(factory, &frame.cast()?)?))
            }
        }
    }
}

/// Tỉ lệ lớn nhất để ảnh không vượt các giới hạn trên.
fn most_zoom(w: f64, h: f64) -> f64 {
    (MOST_PIXELS / (w * h).max(1.0)).sqrt().min(LONGEST / w.max(h).max(1.0))
}

/// Thu nhỏ ảnh quá lớn. `None` nếu quá nhỏ để có chữ.
fn resized(factory: &IWICImagingFactory, frame: &IWICBitmapFrameDecode) -> Result<Option<IWICBitmapSource>> {
    let (mut w, mut h) = (0, 0);
    // SAFETY: `w`, `h` là nơi nhận.
    unsafe { frame.GetSize(&mut w, &mut h) }?;
    if w < TINY.0 || h < TINY.1 {
        return Ok(None);
    }
    let pixels = f64::from(w) * f64::from(h);
    if pixels > TOO_MANY {
        return Err(io::Error::from(io::ErrorKind::FileTooLarge).into());
    }
    let zoom = most_zoom(f64::from(w), f64::from(h));
    if zoom >= 1.0 {
        return Ok(Some(frame.cast()?));
    }
    let size = |n: u32| ((f64::from(n) * zoom) as u32).max(1);
    // SAFETY: các đối tượng còn sống; bộ thu phóng tự giữ ảnh nguồn.
    let scaler = unsafe {
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(frame, size(w), size(h), WICBitmapInterpolationModeFant)?;
        scaler
    };
    Ok(Some(scaler.cast()?))
}

fn gray(factory: &IWICImagingFactory, source: &IWICBitmapSource) -> Result<Gray> {
    let (mut w, mut h) = (0, 0);
    // SAFETY: các đối tượng còn sống; `w`, `h` là nơi nhận; bộ đệm đúng cỡ đã báo.
    let colors = unsafe {
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            source,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        converter.GetSize(&mut w, &mut h)?;
        let mut colors = vec![0u8; w as usize * h as usize * 4];
        converter.CopyPixels(std::ptr::null(), w * 4, &mut colors)?;
        colors
    };
    let pixels = colors.as_chunks::<4>().0.iter().map(|c| on_white(*c)).collect();
    Ok(Gray { width: w as usize, height: h as usize, pixels })
}

/// Độ sáng của một điểm khi đặt trên nền trắng, để chữ đen trên nền trong suốt vẫn thấy được.
/// Màu đã nhân sẵn với độ đục.
fn on_white([b, g, r, a]: [u8; 4]) -> u8 {
    let light = (u32::from(r) * 77 + u32::from(g) * 150 + u32::from(b) * 29) >> 8;
    (light + 255 - u32::from(a)).min(255) as u8
}

/// Hướng ảnh ghi trong file JPEG (thẻ EXIF 274): điện thoại chụp dọc thường lưu ảnh nằm ngang kèm số này.
fn turn_of(frame: &IWICBitmapFrameDecode) -> u16 {
    let read = |name: PCWSTR| {
        let mut value = PROPVARIANT::default();
        // SAFETY: tên kết thúc bằng 0; `value` là nơi nhận và tự được dọn.
        unsafe { frame.GetMetadataQueryReader()?.GetMetadataByName(name, &mut value) }?;
        u16::try_from(&value)
    };
    read(w!("/app1/ifd/{ushort=274}")).unwrap_or(1)
}

/// Xoay ảnh cho đứng. Các kiểu lật gương không có trong ảnh chụp thật nên được bỏ qua.
fn turned(image: Gray, turn: u16) -> Gray {
    let (w, h) = (image.width, image.height);
    let at = |x: usize, y: usize| image.pixels[y * w + x];
    let (width, height, pixels): (_, _, Vec<u8>) = match turn {
        3 => (w, h, image.pixels.iter().rev().copied().collect()),
        6 => (h, w, (0..w).flat_map(|y| (0..h).map(move |x| (y, h - 1 - x))).map(|(x, y)| at(x, y)).collect()),
        8 => (h, w, (0..w).flat_map(|y| (0..h).map(move |x| (w - 1 - y, x))).map(|(x, y)| at(x, y)).collect()),
        _ => return image,
    };
    Gray { width, height, pixels }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_are_turned_upright() {
        // 1 2 3
        // 4 5 6
        let image = || Gray { width: 3, height: 2, pixels: vec![1, 2, 3, 4, 5, 6] };
        let after = |turn| {
            let g = turned(image(), turn);
            (g.width, g.height, g.pixels)
        };
        assert_eq!(after(1), (3, 2, vec![1, 2, 3, 4, 5, 6]));
        assert_eq!(after(3), (3, 2, vec![6, 5, 4, 3, 2, 1]));
        assert_eq!(after(6), (2, 3, vec![4, 1, 5, 2, 6, 3]));
        assert_eq!(after(8), (2, 3, vec![3, 6, 2, 5, 1, 4]));
    }

    #[test]
    fn transparent_pictures_lie_on_white() {
        assert_eq!(on_white([0, 0, 0, 0]), 255);
        assert_eq!(on_white([0, 0, 0, 255]), 0);
        assert_eq!(on_white([255, 255, 255, 255]), 255);
    }
}
