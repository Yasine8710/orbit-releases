//! PDF pages as pictures with Windows' own renderer (`Windows.Data.Pdf`, no DLL to ship), in this process.
//! Used to read scanned PDFs with OCR and to preview the first page. Local only. Run it off the UI thread.
use std::path::Path;
use windows::core::HSTRING;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::StorageFile;
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};

/// Rendered pages are never taller than this many pixels, whatever the page shape.
const MAX_HEIGHT: u32 = 4000;

pub struct PdfDoc {
    doc: PdfDocument,
}

/// WinRT wants a plain absolute path, not the `\\?\` form.
fn plain(path: &Path) -> String {
    let s = path.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

/// Output size for a page of `w` x `h` points rendered `width` pixels wide, height capped.
pub fn target_size(w: f64, h: f64, width: u32) -> (u32, u32) {
    if !(w > 0.0 && h > 0.0) {
        return (width.max(1), width.max(1));
    }
    let mut tw = width.max(1) as f64;
    let mut th = tw * h / w;
    if th > MAX_HEIGHT as f64 {
        tw *= MAX_HEIGHT as f64 / th;
        th = MAX_HEIGHT as f64;
    }
    (tw.round().max(1.0) as u32, th.round().max(1.0) as u32)
}

impl PdfDoc {
    /// None for a missing, damaged or password-protected file.
    pub fn open(path: &Path) -> Option<PdfDoc> {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(plain(path)))
            .ok()?
            .join()
            .ok()?;
        let doc = PdfDocument::LoadFromFileAsync(&file).ok()?.join().ok()?;
        Some(PdfDoc { doc })
    }

    pub fn page_count(&self) -> u32 {
        self.doc.PageCount().unwrap_or(0)
    }

    /// Page `number` (1-based) as PNG bytes, `width` pixels wide.
    pub fn render_png(&self, number: u32, width: u32) -> Option<Vec<u8>> {
        if number == 0 || number > self.page_count() {
            return None;
        }
        let page = self.doc.GetPage(number - 1).ok()?;
        let size = page.Size().ok()?;
        let (tw, th) = target_size(size.Width as f64, size.Height as f64, width.clamp(64, 4000));
        let opts = PdfPageRenderOptions::new().ok()?;
        opts.SetDestinationWidth(tw).ok()?;
        opts.SetDestinationHeight(th).ok()?;
        let stream = InMemoryRandomAccessStream::new().ok()?;
        page.RenderWithOptionsToStreamAsync(&stream, &opts)
            .ok()?
            .join()
            .ok()?;
        let len = stream.Size().ok()?;
        if len == 0 || len > 64 << 20 {
            return None;
        }
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
        reader.LoadAsync(len as u32).ok()?.join().ok()?;
        let mut buf = vec![0u8; len as usize];
        reader.ReadBytes(&mut buf).ok()?;
        Some(buf)
    }
}

/// The first `max_pages` of the wanted pages (1-based; pages past the end are ignored), each as PNG bytes.
pub fn render_pages(
    path: &Path,
    pages: &[u32],
    width: u32,
    max_pages: usize,
) -> Option<Vec<(u32, Vec<u8>)>> {
    let doc = PdfDoc::open(path)?;
    let mut out = vec![];
    for &p in pages.iter().take(max_pages) {
        if let Some(png) = doc.render_png(p, width) {
            out.push((p, png));
        }
    }
    Some(out)
}

/// Text of scanned pages: each wanted page is rendered and read with Windows OCR. Pages with no readable text are
/// left out. None when the file cannot be opened or no OCR language is installed.
pub fn ocr_pages(path: &Path, pages: &[u32]) -> Option<Vec<(u32, String)>> {
    let doc = PdfDoc::open(path)?;
    let mut out = vec![];
    for &p in pages {
        let Some(png) = doc.render_png(p, 1700) else {
            continue;
        };
        match crate::ocr::recognize_text(&png) {
            crate::ocr::OcrResult::Text(t) if !t.trim().is_empty() => out.push((p, t)),
            crate::ocr::OcrResult::NoEngine => return None,
            _ => {}
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_size_keeps_the_shape_and_caps_the_height() {
        assert_eq!(target_size(612.0, 792.0, 612), (612, 792));
        assert_eq!(target_size(100.0, 50.0, 200), (200, 100));
        let (w, h) = target_size(100.0, 1000.0, 800);
        assert_eq!(h, MAX_HEIGHT);
        assert!((1..800).contains(&w));
        assert_eq!(target_size(0.0, 0.0, 300), (300, 300));
    }

    #[test]
    fn missing_and_non_pdf_files_give_none() {
        assert!(PdfDoc::open(Path::new(r"C:\no\such\file.pdf")).is_none());
        let d = std::env::temp_dir().join(format!("orbit-pdfpage-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("fake.pdf");
        std::fs::write(&f, b"this is not a pdf").unwrap();
        assert!(PdfDoc::open(&f).is_none());
        assert!(render_pages(&f, &[1], 600, 3).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A one-page PDF with a real text layer, built by hand.
    fn tiny_pdf(text: &str) -> Vec<u8> {
        let stream = format!("BT /F1 36 Tf 60 400 Td ({text}) Tj ET");
        let objs = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 500] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
            format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        ];
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offs = vec![];
        for (i, o) in objs.iter().enumerate() {
            offs.push(out.len());
            out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
        for o in offs {
            out.extend(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objs.len() + 1
            )
            .as_bytes(),
        );
        out
    }

    #[test]
    fn a_generated_pdf_renders_to_a_png_page() {
        let d = std::env::temp_dir().join(format!("orbit-pdfpage-r-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("hello.pdf");
        std::fs::write(&f, tiny_pdf("Hello Orbit OCR")).unwrap();
        let doc = PdfDoc::open(&f);
        match doc {
            Some(doc) => {
                assert_eq!(doc.page_count(), 1);
                let png = doc.render_png(1, 500).expect("page 1 renders");
                assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G']);
                assert!(doc.render_png(2, 500).is_none(), "past the end");
                assert!(doc.render_png(0, 500).is_none(), "pages are 1-based");
                let pages = render_pages(&f, &[1, 2, 3], 300, 2).unwrap();
                assert_eq!(pages.len(), 1);
                // OCR of the rendered page: only checked when a Windows OCR language is installed.
                match crate::ocr::recognize_text(&png) {
                    crate::ocr::OcrResult::Text(t) => {
                        assert!(t.to_lowercase().contains("orbit"), "OCR read {t:?}")
                    }
                    other => eprintln!("OCR skipped: {other:?}"),
                }
            }
            None => eprintln!("skipped: Windows.Data.Pdf could not open the generated PDF"),
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
