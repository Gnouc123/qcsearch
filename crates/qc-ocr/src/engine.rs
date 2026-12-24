//! Bộ nhận dạng chữ có sẵn của Windows. Nó không có tiếng Việt; gói tiếng Anh đọc được chữ cái nhưng dấu thì sai.

use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::core::{HSTRING, Result};

use crate::image::Gray;

pub struct Engine(OcrEngine);

impl Engine {
    pub fn new() -> Result<Self> {
        let english = Language::CreateLanguage(&HSTRING::from("en-US"))?;
        // Máy không có gói tiếng Anh thì dùng gói của ngôn ngữ đang chọn trong Windows, nếu có.
        OcrEngine::TryCreateFromLanguage(&english).or_else(|_| OcrEngine::TryCreateFromUserProfileLanguages()).map(Self)
    }

    pub fn read(&self, image: &Gray) -> Result<String> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(&image.pixels)?;
        let (w, h) = (image.width as i32, image.height as i32);
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Gray8, w, h)?;
        let mut out = String::new();
        for line in self.0.RecognizeAsync(&bitmap)?.join()?.Lines()? {
            out += &line.Text()?.to_string_lossy();
            out.push('\n');
        }
        Ok(out)
    }
}
