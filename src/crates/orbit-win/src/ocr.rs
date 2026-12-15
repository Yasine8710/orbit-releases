//! Screen text with Windows' own OCR (`Windows.Media.Ocr`, the user's installed OCR languages), in this process.
//! Local only: no network, no temp file, nothing logged.
use windows::Graphics::Imaging::BitmapDecoder;
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

pub use orbit_core::ocr_text::{tidy, OcrResult};

fn run(png: &[u8]) -> windows::core::Result<OcrResult> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(png)?;
    writer.StoreAsync()?.join()?;
    writer.FlushAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() else {
        return Ok(OcrResult::NoEngine);
    };
    let bitmap = BitmapDecoder::CreateAsync(&stream)?
        .join()?
        .GetSoftwareBitmapAsync()?
        .join()?;
    let result = engine.RecognizeAsync(&bitmap)?.join()?;
    let mut lines = vec![];
    for l in result.Lines()? {
        lines.push(l.Text()?.to_string());
    }
    Ok(OcrResult::Text(tidy(&lines)))
}

/// Reads the text in a PNG. Run it off the UI thread: it waits for WinRT.
pub fn recognize_text(png: &[u8]) -> OcrResult {
    run(png).unwrap_or(OcrResult::Failed)
}
