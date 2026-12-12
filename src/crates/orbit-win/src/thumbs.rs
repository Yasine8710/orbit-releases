//! File thumbnails and icons from the Windows Shell (`IShellItemImageFactory`), the same pictures Explorer shows.
//! The Shell decodes the file in-process through its thumbnail providers; nothing is written to disk here and
//! nothing leaves the PC. Run it off the UI thread: some providers are slow.
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
    SIIGBF_THUMBNAILONLY,
};

/// A decoded picture: RGBA, straight (not premultiplied) alpha.
pub struct Thumb {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// BGRA rows (top-down, as `GetDIBits` writes them) to straight RGBA. Shell bitmaps are sometimes premultiplied and
/// sometimes carry no alpha at all (all zero): the first is undone, the second becomes opaque.
pub fn bgra_to_rgba(bgra: &[u8]) -> Vec<u8> {
    let mut any_alpha = false;
    let mut premultiplied = true;
    let mut partial = false;
    for p in bgra.as_chunks::<4>().0.iter() {
        let a = p[3];
        any_alpha |= a != 0;
        partial |= a != 0 && a != 255;
        if p[0] > a || p[1] > a || p[2] > a {
            premultiplied = false;
        }
    }
    let undo = premultiplied && partial;
    let mut out = Vec::with_capacity(bgra.len());
    for p in bgra.as_chunks::<4>().0.iter() {
        let a = if any_alpha { p[3] } else { 255 };
        let fix = |c: u8| -> u8 {
            if undo && a > 0 {
                ((c as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8
            } else {
                c
            }
        };
        out.extend_from_slice(&[fix(p[2]), fix(p[1]), fix(p[0]), a]);
    }
    out
}

/// PNG bytes for RGBA pixels.
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    use image::ImageEncoder;
    if width == 0 || height == 0 || rgba.len() != (width as usize) * (height as usize) * 4 {
        return None;
    }
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(rgba, width, height, image::ExtendedColorType::Rgba8)
        .ok()?;
    Some(out)
}

/// Owns the GDI bitmap the Shell hands over, so every exit path frees it.
struct Bitmap(HBITMAP);

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: the bitmap was created by the Shell for us and is deleted exactly once, here.
        unsafe {
            let _ = DeleteObject(HGDIOBJ(self.0 .0));
        }
    }
}

fn bitmap_pixels(bmp: &Bitmap) -> Option<Thumb> {
    // SAFETY: `bmp.0` is a live bitmap; `info` and `buf` are live locals sized for the calls; the screen DC is
    // released before returning.
    unsafe {
        let mut info = BITMAP::default();
        if GetObjectW(
            HGDIOBJ(bmp.0 .0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut info as *mut BITMAP as *mut _),
        ) == 0
        {
            return None;
        }
        let (w, h) = (info.bmWidth, info.bmHeight);
        if w <= 0 || h <= 0 || w > 4096 || h > 4096 {
            return None;
        }
        let mut hdr = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                // Negative height asks for top-down rows.
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
        let dc = GetDC(None);
        let lines = GetDIBits(
            dc,
            bmp.0,
            0,
            h as u32,
            Some(buf.as_mut_ptr() as *mut _),
            &mut hdr,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        if lines == 0 {
            return None;
        }
        Some(Thumb {
            width: w as u32,
            height: h as u32,
            rgba: bgra_to_rgba(&buf),
        })
    }
}

/// What to ask the Shell for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The content thumbnail, or the file's icon when there is none.
    Any,
    /// Only a real content thumbnail: None for types that have no thumbnail provider.
    ThumbnailOnly,
    /// The file type icon.
    IconOnly,
}

/// The thumbnail Explorer would show for `path`, at most about `px` on the longest side (the Shell may return a
/// larger one).
pub fn thumbnail(path: &Path, px: u32, mode: Mode) -> Option<Thumb> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let px = px.clamp(16, 1024) as i32;
    // SAFETY: COM is initialised for this thread (a repeat call is harmless); `wide` is NUL-terminated and outlives
    // the call; the returned interface and bitmap are owned wrappers released on drop.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let mut flags = SIIGBF_BIGGERSIZEOK;
        match mode {
            Mode::Any => {}
            Mode::ThumbnailOnly => flags |= SIIGBF_THUMBNAILONLY,
            Mode::IconOnly => flags |= SIIGBF_ICONONLY,
        }
        let hbmp = factory.GetImage(SIZE { cx: px, cy: px }, flags).ok()?;
        bitmap_pixels(&Bitmap(hbmp))
    }
}

/// `thumbnail` as PNG bytes.
pub fn thumbnail_png(path: &Path, px: u32, mode: Mode) -> Option<Vec<u8>> {
    let t = thumbnail(path, px, mode)?;
    encode_png(t.width, t.height, &t.rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_becomes_rgba_and_missing_alpha_becomes_opaque() {
        // B=10, G=20, R=30, no alpha anywhere
        assert_eq!(bgra_to_rgba(&[10, 20, 30, 0]), vec![30, 20, 10, 255]);
        assert_eq!(bgra_to_rgba(&[10, 20, 30, 255]), vec![30, 20, 10, 255]);
    }

    #[test]
    fn premultiplied_pixels_are_undone_only_when_consistent() {
        // 50 % alpha, premultiplied red 100 -> straight 200
        let out = bgra_to_rgba(&[0, 0, 100, 128, 0, 0, 0, 255]);
        assert_eq!(out[3], 128);
        assert!((199..=201).contains(&out[0]), "{out:?}");
        // a colour above its alpha cannot be premultiplied: left alone
        let out = bgra_to_rgba(&[0, 0, 250, 128]);
        assert_eq!(out[0], 250);
    }

    #[test]
    fn png_round_trips() {
        let png = encode_png(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]).unwrap();
        assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G']);
        assert!(encode_png(2, 2, &[0; 4]).is_none(), "short buffer refused");
    }

    #[test]
    fn a_missing_file_gives_none_not_a_crash() {
        assert!(thumbnail(Path::new(r"C:\definitely\not\here.png"), 96, Mode::Any).is_none());
    }

    #[test]
    fn a_real_png_gets_a_shell_thumbnail() {
        let dir = std::env::temp_dir().join(format!("orbit-thumb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("t.png");
        let mut px = Vec::new();
        for y in 0..128u32 {
            for x in 0..128u32 {
                px.extend_from_slice(&[(x * 2) as u8, (y * 2) as u8, 90, 255]);
            }
        }
        std::fs::write(&file, encode_png(128, 128, &px).unwrap()).unwrap();
        let got = thumbnail(&file, 96, Mode::ThumbnailOnly);
        let icon = thumbnail(&file, 32, Mode::IconOnly);
        let _ = std::fs::remove_dir_all(&dir);
        // Headless or locked-down sessions may have no thumbnail provider; then there is nothing to assert.
        match got {
            Some(t) => {
                assert!(t.width > 0 && t.height > 0 && t.width.max(t.height) <= 4096);
                assert_eq!(t.rgba.len(), (t.width * t.height * 4) as usize);
                assert!(t.rgba.iter().any(|&b| b != 0), "not blank");
            }
            None => eprintln!("skipped: the Shell gave no thumbnail in this session"),
        }
        if let Some(i) = icon {
            assert_eq!(i.rgba.len(), (i.width * i.height * 4) as usize);
        }
    }
}
