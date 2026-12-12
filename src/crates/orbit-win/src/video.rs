//! Video frames through Media Foundation, which ships with Windows (no FFmpeg to install). Reads a few small frames
//! spread through a file; the codecs Windows can decode are the ones it can read.
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Variant::VT_I8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoError {
    /// Windows has no decoder for this container or codec.
    Unsupported,
    Corrupt,
    Locked,
}

/// One decoded frame: time in milliseconds and RGBA pixels, at most `max_side` pixels on the longest side.
pub struct Frame {
    pub ms: i64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

struct Mf;

impl Mf {
    fn start() -> Option<Mf> {
        // SAFETY: COM and Media Foundation are initialised for the calling thread; every call is paired with MFShutdown on drop.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).ok()?;
        }
        Some(Mf)
    }
}

impl Drop for Mf {
    fn drop(&mut self) {
        // SAFETY: pairs the successful MFStartup in `start`.
        unsafe {
            let _ = MFShutdown();
        }
    }
}

fn io_error(path: &Path) -> VideoError {
    match std::fs::File::open(path) {
        Err(e)
            if e.kind() == std::io::ErrorKind::PermissionDenied
                || matches!(e.raw_os_error(), Some(32) | Some(33)) =>
        {
            VideoError::Locked
        }
        Err(_) => VideoError::Corrupt,
        Ok(_) => VideoError::Unsupported,
    }
}

/// Frames about `every_secs` apart, at most `max`, each shrunk to `max_side`. Slow files are the caller's to time out.
pub fn extract_frames(
    path: &Path,
    every_secs: u32,
    max: usize,
    max_side: u32,
) -> Result<Vec<Frame>, VideoError> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let _mf = Mf::start().ok_or(VideoError::Unsupported)?;
    // SAFETY: all pointers passed are to live locals or NUL-terminated buffers that outlive the calls; COM objects are
    // released when their wrappers drop; locked sample buffers are unlocked before the sample is released.
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1).map_err(|_| VideoError::Unsupported)?;
        let attrs = attrs.ok_or(VideoError::Unsupported)?;
        // Let the reader convert whatever the codec produces into plain RGB.
        attrs
            .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
            .map_err(|_| VideoError::Unsupported)?;
        let reader = MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attrs)
            .map_err(|_| io_error(path))?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let want: IMFMediaType = MFCreateMediaType().map_err(|_| VideoError::Unsupported)?;
        want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .map_err(|_| VideoError::Unsupported)?;
        want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
            .map_err(|_| VideoError::Unsupported)?;
        reader
            .SetCurrentMediaType(stream, None, &want)
            .map_err(|_| VideoError::Unsupported)?;
        let got = reader
            .GetCurrentMediaType(stream)
            .map_err(|_| VideoError::Unsupported)?;
        let packed = got
            .GetUINT64(&MF_MT_FRAME_SIZE)
            .map_err(|_| VideoError::Corrupt)?;
        let (w, h) = ((packed >> 32) as u32, (packed & 0xFFFF_FFFF) as u32);
        if w == 0 || h == 0 || w > 16384 || h > 16384 {
            return Err(VideoError::Corrupt);
        }
        let stride = got
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map(|s| s as i32)
            .unwrap_or((w * 4) as i32);
        // Duration in 100 ns units; unknown for some streams, then only the first frame is read.
        let duration = reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            .ok()
            .and_then(|v| i64::try_from(&v).ok())
            .unwrap_or(0);
        let step = (every_secs.max(1) as i64) * 10_000_000;
        let mut times: Vec<i64> = vec![];
        let mut t = 0i64;
        while times.len() < max && (t < duration || times.is_empty()) {
            times.push(t);
            t += step;
        }
        let mut out = vec![];
        for target in times {
            if target > 0 {
                let pos = int64_variant(target);
                if reader.SetCurrentPosition(&GUID::zeroed(), &pos).is_err() {
                    break;
                }
            }
            let (mut actual, mut flags, mut ts) = (0u32, 0u32, 0i64);
            let mut sample: Option<IMFSample> = None;
            // A few reads may return no sample while the decoder warms up after a seek.
            for _ in 0..8 {
                sample = None;
                if reader
                    .ReadSample(
                        stream,
                        0,
                        Some(&mut actual),
                        Some(&mut flags),
                        Some(&mut ts),
                        Some(&mut sample),
                    )
                    .is_err()
                {
                    return if out.is_empty() {
                        Err(VideoError::Unsupported)
                    } else {
                        Ok(out)
                    };
                }
                if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 || sample.is_some() {
                    break;
                }
            }
            let Some(sample) = sample else { break };
            let buf = sample
                .ConvertToContiguousBuffer()
                .map_err(|_| VideoError::Corrupt)?;
            let (mut data, mut max_len, mut cur_len) = (std::ptr::null_mut::<u8>(), 0u32, 0u32);
            buf.Lock(&mut data, Some(&mut max_len), Some(&mut cur_len))
                .map_err(|_| VideoError::Corrupt)?;
            let bytes = std::slice::from_raw_parts(data, cur_len as usize);
            let frame = shrink(bytes, w, h, stride, max_side, ts / 10_000);
            let _ = buf.Unlock();
            if let Some(f) = frame {
                out.push(f);
            }
        }
        if out.is_empty() {
            Err(VideoError::Unsupported)
        } else {
            Ok(out)
        }
    }
}

/// A PROPVARIANT holding a 64-bit time, for `SetCurrentPosition`.
fn int64_variant(v: i64) -> PROPVARIANT {
    let mut p = PROPVARIANT::default();
    // SAFETY: writes the type tag and the matching union member of a freshly created, owned variant.
    unsafe {
        let inner = &mut p.Anonymous.Anonymous;
        inner.vt = VT_I8;
        inner.Anonymous.hVal = v;
    }
    p
}

/// BGRX rows (top-down, or bottom-up when `stride` is negative) to an RGBA image no larger than `max_side`.
fn shrink(bytes: &[u8], w: u32, h: u32, stride: i32, max_side: u32, ms: i64) -> Option<Frame> {
    let row = stride.unsigned_abs() as usize;
    if row < (w as usize) * 4 || bytes.len() < row * h as usize {
        return None;
    }
    let scale = (w.max(h) as f32 / max_side.max(1) as f32).max(1.0);
    let (ow, oh) = (
        ((w as f32 / scale) as u32).max(1),
        ((h as f32 / scale) as u32).max(1),
    );
    let mut rgba = Vec::with_capacity((ow * oh * 4) as usize);
    for y in 0..oh {
        let sy = ((y as f32 * scale) as u32).min(h - 1) as usize;
        let line = if stride >= 0 { sy } else { h as usize - 1 - sy };
        for x in 0..ow {
            let sx = ((x as f32 * scale) as u32).min(w - 1) as usize;
            let p = &bytes[line * row + sx * 4..line * row + sx * 4 + 4];
            rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
    Some(Frame {
        ms,
        width: ow,
        height: oh,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking_converts_bgrx_to_rgba_and_flips_bottom_up_rows() {
        // 2x2: top row red, blue; bottom row green, white (as BGRX).
        let top_down = [0, 0, 255, 0, 255, 0, 0, 0, 0, 255, 0, 0, 255, 255, 255, 0];
        let f = shrink(&top_down, 2, 2, 8, 256, 0).unwrap();
        assert_eq!((f.width, f.height), (2, 2));
        assert_eq!(&f.rgba[0..4], &[255, 0, 0, 255], "top-left red");
        assert_eq!(&f.rgba[4..8], &[0, 0, 255, 255], "top-right blue");
        let bottom_up = [0, 255, 0, 0, 255, 255, 255, 0, 0, 0, 255, 0, 255, 0, 0, 0];
        let g = shrink(&bottom_up, 2, 2, -8, 256, 0).unwrap();
        assert_eq!(
            &g.rgba[0..4],
            &[255, 0, 0, 255],
            "the stored-last row is the top row"
        );
    }

    #[test]
    fn large_frames_are_scaled_down_and_short_buffers_are_rejected() {
        let big = vec![0u8; 1000 * 800 * 4];
        let f = shrink(&big, 1000, 800, 4000, 250, 5).unwrap();
        assert_eq!(f.width.max(f.height), 250);
        assert_eq!(f.ms, 5);
        assert!(shrink(&big[..100], 1000, 800, 4000, 250, 0).is_none());
    }

    #[test]
    fn a_missing_or_non_video_file_is_an_error_not_a_crash() {
        let d = std::env::temp_dir().join("orbit-video-test-missing.mp4");
        assert!(extract_frames(&d, 5, 3, 128).is_err());
        let junk = std::env::temp_dir().join("orbit-video-test-junk.mp4");
        std::fs::write(&junk, b"not a video").unwrap();
        assert!(extract_frames(&junk, 5, 3, 128).is_err());
        let _ = std::fs::remove_file(junk);
    }
    #[test]
    fn a_real_video_gives_timed_frames_when_one_is_provided() {
        let Ok(p) = std::env::var("ORBIT_VIDEO_TEST") else {
            eprintln!("ORBIT_VIDEO_TEST not set: real video test skipped");
            return;
        };
        let t = std::time::Instant::now();
        let frames = extract_frames(Path::new(&p), 10, 6, 224).unwrap();
        eprintln!(
            "{} frames in {:?}: times {:?} sizes {:?}",
            frames.len(),
            t.elapsed(),
            frames.iter().map(|f| f.ms).collect::<Vec<_>>(),
            frames
                .iter()
                .map(|f| (f.width, f.height))
                .collect::<Vec<_>>()
        );
        assert!(!frames.is_empty());
        assert!(
            frames.windows(2).all(|w| w[1].ms > w[0].ms),
            "times increase"
        );
        assert!(frames
            .iter()
            .all(|f| f.width.max(f.height) <= 224
                && f.rgba.len() == (f.width * f.height * 4) as usize));
        let varied = frames
            .iter()
            .any(|f| f.rgba.iter().any(|b| *b != f.rgba[0]));
        assert!(varied, "frames are not blank");
    }
}
