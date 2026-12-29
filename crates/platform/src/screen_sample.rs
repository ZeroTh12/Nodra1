//! What is *actually* on screen right now, sampled cheaply.
//!
//! The wallpaper chain has two independent sources of truth: what Windows and Explorers'
//! registry say the wallpaper is (`IDesktopWallpaper`, see [`crate::wallpaper`]), and what the
//! composited desktop really shows. A live wallpaper (Wallpaper Engine, Lively, a wallpaper app
//! that paints through Explorer) makes the first one wrong: the reported file is the picture the
//! user replaced, and drawing it behind a glass panel over a moving wallpaper is exactly the
//! "wrong photo" glitch this module exists to catch.
//!
//! The sampling deliberately uses GDI only — no D3D, no DXGI duplication, no
//! `Windows.Graphics.Capture` (which needs a D3D11 device and draws a capture border). A
//! stretched `StretchBlt` from the screen DC works on every Windows this app supports, costs a
//! few hundred microseconds for the sizes used here, and needs no consent, so it is also the
//! path old machines take.
//!
//! Nothing here decides anything: it returns pixels and the caller compares them.

use crate::bindings::*;

/// Pixels read from the screen, at most `max_w` x `max_h` (BGRA, opaque).
#[derive(Clone, Debug)]
pub struct Sample {
    /// The screen rectangle the sample covers, in virtual-screen pixels.
    pub rect: RECT,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl Sample {
    /// Mean RGB of the sample (0..=255). The fallback tint when nothing better is available.
    pub fn mean_rgb(&self) -> [u8; 3] {
        let mut sum = [0u64; 3];
        let mut n = 0u64;
        for px in self.bgra.as_chunks::<4>().0 {
            sum[0] += px[2] as u64;
            sum[1] += px[1] as u64;
            sum[2] += px[0] as u64;
            n += 1;
        }
        if n == 0 {
            return [0, 0, 0];
        }
        [(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8]
    }

    /// One pixel, `None` outside the sample.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 3]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = ((y * self.width + x) * 4) as usize;
        let px = self.bgra.get(i..i + 4)?;
        Some([px[2], px[1], px[0]])
    }
}

const SRCCOPY: u32 = 0x00CC_0020;
/// `HALFTONE` (4): averages the source area of every destination pixel. `COLORONCOLOR` would
/// simply drop pixels, which aliases badly at the 1/16 scale this samples at, and saves only
/// about a quarter of the time: what a grab costs is the read-back of the screen itself
/// (~20 ms for 2560 x 1600), not the filtering.
const HALFTONE: i32 = 4;

/// Copies `rect` off the screen, scaled down to fit `max_w` x `max_h` (aspect preserved,
/// never upscaled). `None` when the rectangle is empty, the screen DC is unavailable (a secure
/// desktop, a session without a visible desktop) or GDI refuses the bitmap.
///
/// Cheap and side-effect free: one screen DC, one memory DC, one DIB, one `StretchBlt`.
pub fn grab(rect: RECT, max_w: u32, max_h: u32) -> Option<Sample> {
    let (sw, sh) = (rect.right - rect.left, rect.bottom - rect.top);
    if sw <= 0 || sh <= 0 || max_w == 0 || max_h == 0 {
        return None;
    }
    // Never upscale: a sample larger than the screen would only invent pixels.
    let scale = (max_w as f32 / sw as f32)
        .min(max_h as f32 / sh as f32)
        .min(1.0);
    let dw = ((sw as f32 * scale).round() as u32).max(1);
    let dh = ((sh as f32 * scale).round() as u32).max(1);
    stretch(rect, dw, dh)
}

/// Copies `rect` off the screen into exactly `dw` x `dh` pixels. The caller has already decided
/// the geometry; nothing here adjusts it.
fn stretch(rect: RECT, dw: u32, dh: u32) -> Option<Sample> {
    windows_core::link!("gdi32.dll" "system" fn StretchBlt(hdc_dest: HDC, x: i32, y: i32, width: i32, height: i32, hdc_src: HDC, x1: i32, y1: i32, width_src: i32, height_src: i32, rop: u32) -> windows_core::BOOL);
    windows_core::link!("gdi32.dll" "system" fn SetStretchBltMode(hdc: HDC, mode: i32) -> i32);

    let (sw, sh) = (rect.right - rect.left, rect.bottom - rect.top);
    if sw <= 0 || sh <= 0 || dw == 0 || dh == 0 {
        return None;
    }

    // SAFETY: every GDI object created here is released below; the DIB's bits are read while
    // the bitmap is still selected into a DC that outlives them.
    unsafe {
        let screen = GetDC(None);
        if screen.0.is_null() {
            return None;
        }
        let mem = CreateCompatibleDC(Some(screen));
        if mem.0.is_null() {
            ReleaseDC(None, screen);
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: dw as i32,
                // Negative: top-down rows, so row 0 is the top of the screen rect, matching
                // the BGRA layout every image in this project uses.
                biHeight: -(dh as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = core::ptr::null_mut();
        let dib = CreateDIBSection(Some(mem), &info, DIB_RGB_COLORS as u32, &mut bits, None, 0);
        if dib.0.is_null() || bits.is_null() {
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            return None;
        }
        let old = SelectObject(mem, HGDIOBJ(dib.0));
        SetStretchBltMode(mem, HALFTONE);
        let copied = StretchBlt(
            mem, 0, 0, dw as i32, dh as i32, screen, rect.left, rect.top, sw, sh, SRCCOPY,
        )
        .as_bool();
        let bgra = copied.then(|| {
            let len = dw as usize * dh as usize * 4;
            let slice = std::slice::from_raw_parts(bits.cast::<u8>(), len);
            let mut out = slice.to_vec();
            // A 32bpp DIB leaves alpha at 0; every consumer treats these as opaque pixels.
            for px in out.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
            out
        });
        SelectObject(mem, old);
        let _ = DeleteObject(HGDIOBJ(dib.0));
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        Some(Sample {
            rect,
            width: dw,
            height: dh,
            bgra: bgra?,
        })
    }
}

/// The screen sample for a monitor at `1 / divisor` of its size, the resolution the backdrop
/// chain works at (`downscale`).
///
/// The ceiling is rounded *up* so the aspect-preserving fit inside [`grab`] lands on exactly
/// one sample pixel per `divisor` screen pixels: asking for a floor would make the fit shrink
/// one axis and every sample pixel would cover slightly more than `divisor` screen pixels,
/// which the cell comparison then has to guess at.
pub fn grab_for(rect: RECT, divisor: u32) -> Option<Sample> {
    let d = divisor.max(1) as i64;
    let w = (((rect.right - rect.left).max(1) as i64) + d - 1) / d;
    let h = (((rect.bottom - rect.top).max(1) as i64) + d - 1) / d;
    grab(rect, w as u32, h as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn an_empty_rectangle_is_refused_instead_of_returning_a_blank_sample() {
        // A disconnected output reports an empty rect; sampling it must not produce a black
        // "wallpaper" that would then be compared against the real one.
        assert!(grab(rect(0, 0, 0, 100), 32, 32).is_none());
        assert!(grab(rect(0, 0, 100, 0), 32, 32).is_none());
        assert!(grab(rect(10, 10, 5, 5), 32, 32).is_none());
    }

    #[test]
    fn a_zero_ceiling_is_refused() {
        assert!(grab(rect(0, 0, 100, 100), 0, 32).is_none());
        assert!(grab(rect(0, 0, 100, 100), 32, 0).is_none());
    }

    #[test]
    fn the_scale_never_upscales_a_small_rectangle() {
        // 8x8 asked for at most 64x64 must stay 8x8: upscaling would invent detail.
        let sample = grab(rect(0, 0, 8, 8), 64, 64);
        if let Some(sample) = sample {
            assert_eq!((sample.width, sample.height), (8, 8));
            assert_eq!(sample.bgra.len(), 8 * 8 * 4);
        }
    }

    #[test]
    fn mean_colour_matches_the_pixels() {
        let sample = Sample {
            rect: rect(0, 0, 2, 1),
            width: 2,
            height: 1,
            // Two pixels, BGRA: blue-ish and red-ish → mean is their average.
            bgra: vec![255, 0, 0, 255, 0, 0, 255, 255],
        };
        // 255 / 2 truncates: the mean is the integer average of the two pixels.
        assert_eq!(sample.mean_rgb(), [127, 0, 127]);
        assert_eq!(sample.pixel(0, 0), Some([0, 0, 255]));
        assert_eq!(sample.pixel(1, 0), Some([255, 0, 0]));
        assert_eq!(sample.pixel(2, 0), None);
    }

    #[test]
    fn an_empty_sample_averages_to_black_instead_of_dividing_by_zero() {
        let sample = Sample {
            rect: rect(0, 0, 1, 1),
            width: 0,
            height: 0,
            bgra: Vec::new(),
        };
        assert_eq!(sample.mean_rgb(), [0, 0, 0]);
    }

    #[test]
    fn a_divisor_sample_keeps_the_monitor_shape() {
        // Only the geometry is asserted: the pixels depend on the desktop of whoever runs this.
        let sample = grab_for(rect(0, 0, 1600, 1000), 16);
        if let Some(sample) = sample {
            assert_eq!((sample.width, sample.height), (100, 63));
            assert_eq!(sample.bgra.len(), 100 * 63 * 4);
            assert!(sample.bgra.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
        }
    }

    /// Not a test: what one full read-back of the screen costs on this machine. Run with
    /// `cargo test -p pecofence-platform --release -- --ignored --nocapture screen_cost`.
    ///
    /// It is the number the start-up path is built around: ~22 ms for 2560 x 1600, and asking
    /// GDI for a 12 x 8 grid instead of 320 x 200 saves only 1.5 ms of it, because the cost is
    /// the copy of the desktop, not the filtering. So the fix is to not read the screen at all
    /// unless something is painting the desktop.
    #[test]
    #[ignore]
    fn screen_cost() {
        let screen = rect(0, 0, 2560, 1600);
        for _ in 0..5 {
            let _ = grab_for(screen, 8);
        }
        let mut times = Vec::new();
        for _ in 0..20 {
            let t = std::time::Instant::now();
            let _ = grab_for(screen, 8);
            times.push(t.elapsed().as_micros());
        }
        times.sort_unstable();
        println!(
            "one 320x200 sample of 2560x1600: median {} us",
            times[times.len() / 2]
        );
    }
}
