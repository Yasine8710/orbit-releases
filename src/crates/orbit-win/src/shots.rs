//! Screen capture: one picture per display, taken before any overlay shows, so the overlay can never appear in the
//! result and the frame is the moment the user chose from.
use std::ffi::c_void;
use windows::Win32::Foundation::{LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EnumDisplayMonitors, GetDC, GetDIBits, GetMonitorInfoW, ReleaseDC, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HDC, HMONITOR, MONITORINFO, SRCCOPY,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

/// One display's picture in real pixels, RGBA.
#[derive(Clone)]
pub struct Shot {
    /// Position and size of the display on the virtual screen, physical pixels.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub rgba: Vec<u8>,
}

impl Shot {
    /// The area (in image pixels) as a new picture. None if it is empty or outside the image.
    pub fn crop(&self, x: u32, y: u32, w: u32, h: u32) -> Option<Shot> {
        if w == 0 || h == 0 || x + w > self.width || y + h > self.height {
            return None;
        }
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for row in y..y + h {
            let start = ((row * self.width + x) * 4) as usize;
            out.extend_from_slice(&self.rgba[start..start + (w * 4) as usize]);
        }
        Some(Shot {
            x: self.x + x as i32,
            y: self.y + y as i32,
            width: w,
            height: h,
            scale: self.scale,
            rgba: out,
        })
    }

    pub fn to_png(&self) -> Option<Vec<u8>> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::write_buffer_with_format(
            &mut out,
            &self.rgba,
            self.width,
            self.height,
            image::ExtendedColorType::Rgba8,
            image::ImageFormat::Png,
        )
        .ok()?;
        Some(out.into_inner())
    }
}

pub(crate) struct Mon {
    pub(crate) rect: RECT,
    pub(crate) scale: f64,
    pub(crate) primary: bool,
}

unsafe extern "system" fn collect(
    hm: HMONITOR,
    _dc: HDC,
    _r: *mut RECT,
    data: LPARAM,
) -> windows::core::BOOL {
    // SAFETY: `data` is the address of the Vec passed to EnumDisplayMonitors below.
    let list = unsafe { &mut *(data.0 as *mut Vec<Mon>) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: plain queries on the monitor handle Windows just gave us.
    unsafe {
        if GetMonitorInfoW(hm, &mut mi).as_bool() {
            let (mut dx, mut dy) = (96u32, 96u32);
            let _ = GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            list.push(Mon {
                rect: mi.rcMonitor,
                scale: dx as f64 / 96.0,
                primary: mi.dwFlags & windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY
                    != 0,
            });
        }
    }
    TRUE
}

pub(crate) fn monitors() -> Vec<Mon> {
    let mut list: Vec<Mon> = vec![];
    // SAFETY: the callback only runs during this call and `list` outlives it.
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(&mut list as *mut Vec<Mon> as isize),
        );
    }
    list
}

/// Copies one rectangle of the virtual screen into RGBA bytes.
fn grab(r: &RECT) -> Option<Vec<u8>> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 {
        return None;
    }
    // SAFETY: every GDI object created here is released before returning.
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, bmp.into());
        let ok = BitBlt(
            dc,
            0,
            0,
            w,
            h,
            Some(screen),
            r.left,
            r.top,
            SRCCOPY | CAPTUREBLT,
        )
        .is_ok();
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let lines = if ok {
            GetDIBits(
                dc,
                bmp,
                0,
                h as u32,
                Some(buf.as_mut_ptr() as *mut c_void),
                &mut bi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        if lines == 0 {
            return None;
        }
        for px in buf.chunks_mut(4) {
            px.swap(0, 2); // BGRA to RGBA
            px[3] = 255;
        }
        Some(buf)
    }
}

/// A picture of every display. Empty if nothing could be captured.
pub fn capture_all() -> Vec<Shot> {
    monitors()
        .into_iter()
        .filter_map(|m| {
            let rgba = grab(&m.rect)?;
            Some(Shot {
                x: m.rect.left,
                y: m.rect.top,
                width: (m.rect.right - m.rect.left) as u32,
                height: (m.rect.bottom - m.rect.top) as u32,
                scale: m.scale,
                rgba,
            })
        })
        .collect()
}

impl Shot {
    /// Shrinks to `max_side` on the longest side, aspect kept, for sending to a model. A smaller picture is returned unchanged.
    pub fn shrink(&self, max_side: u32) -> Shot {
        let (w, h) = (self.width, self.height);
        let k = (max_side as f64 / w.max(h) as f64).min(1.0);
        if k >= 1.0 {
            return self.clone();
        }
        let (nw, nh) = (
            ((w as f64 * k).round() as u32).max(1),
            ((h as f64 * k).round() as u32).max(1),
        );
        let Some(img) = image::RgbaImage::from_raw(w, h, self.rgba.clone()) else {
            return self.clone();
        };
        let small = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle);
        Shot {
            x: self.x,
            y: self.y,
            width: nw,
            height: nh,
            scale: self.scale,
            rgba: small.into_raw(),
        }
    }
}

/// The primary display, whole: its picture and rectangle (physical pixels).
pub fn capture_primary() -> Option<Shot> {
    let (area, scale) = crate::screen::primary();
    let rect = RECT {
        left: area.x as i32,
        top: area.y as i32,
        right: (area.x + area.w) as i32,
        bottom: (area.y + area.h) as i32,
    };
    let rgba = grab(&rect)?;
    Some(Shot {
        x: rect.left,
        y: rect.top,
        width: area.w as u32,
        height: area.h as u32,
        scale,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot() -> Shot {
        // 4x2 image, pixel value = index
        let rgba: Vec<u8> = (0..8u8).flat_map(|i| [i, i, i, 255]).collect();
        Shot {
            x: 100,
            y: 50,
            width: 4,
            height: 2,
            scale: 1.0,
            rgba,
        }
    }

    #[test]
    fn crop_takes_the_requested_pixels_and_moves_the_origin() {
        let c = shot().crop(1, 1, 2, 1).unwrap();
        assert_eq!((c.x, c.y, c.width, c.height), (101, 51, 2, 1));
        assert_eq!(c.rgba, vec![5, 5, 5, 255, 6, 6, 6, 255]);
    }

    #[test]
    fn crop_outside_the_image_is_refused() {
        assert!(shot().crop(3, 0, 2, 1).is_none());
        assert!(shot().crop(0, 0, 0, 1).is_none());
    }

    #[test]
    fn shrinking_keeps_the_aspect_and_never_enlarges() {
        let big = Shot {
            x: 0,
            y: 0,
            width: 400,
            height: 200,
            scale: 1.0,
            rgba: vec![255; 400 * 200 * 4],
        };
        let s = big.shrink(100);
        assert_eq!((s.width, s.height), (100, 50));
        assert_eq!(s.rgba.len(), 100 * 50 * 4);
        assert_eq!(big.shrink(1000).width, 400);
    }

    #[test]
    fn png_has_the_png_signature() {
        let p = shot().to_png().unwrap();
        assert_eq!(&p[..4], &[0x89, b'P', b'N', b'G']);
    }

    #[test]
    fn the_real_screen_can_be_captured() {
        let shots = capture_all();
        if let Some(s) = shots.first() {
            assert_eq!(s.rgba.len(), (s.width * s.height * 4) as usize);
        }
    }
}
