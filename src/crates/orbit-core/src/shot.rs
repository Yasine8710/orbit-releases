//! One display's picture and the pure operations on it (crop, shrink, PNG). Shared by the Windows and Linux layers.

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
}
