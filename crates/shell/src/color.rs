//! shlwapi's `ColorRGBToHLS`, `ColorHLSToRGB` and `ColorAdjustLuma` (M9
//! Task 46 step 2, D738): hue, luminance and saturation from 0 to 240
//! (Learn). The integer formulas are those of Microsoft's published sample
//! for converting between RGB and HLS (Knowledge Base article 29240):
//! that Windows computes exactly these values is inferred.

/// The HLS range.
pub const HLSMAX: i32 = 240;
const RGBMAX: i32 = 255;
/// The hue of a grey.
const UNDEFINED: i32 = HLSMAX * 2 / 3;

/// `(hue, luminance, saturation)` of a `COLORREF` (red in the low byte).
pub fn rgb_to_hls(rgb: u32) -> (u16, u16, u16) {
    let (r, g, b) = ((rgb & 0xFF) as i32, ((rgb >> 8) & 0xFF) as i32, ((rgb >> 16) & 0xFF) as i32);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = ((max + min) * HLSMAX + RGBMAX) / (2 * RGBMAX);
    if max == min {
        return (UNDEFINED as u16, l as u16, 0);
    }
    let s = if l <= HLSMAX / 2 {
        ((max - min) * HLSMAX + (max + min) / 2) / (max + min)
    } else {
        ((max - min) * HLSMAX + (2 * RGBMAX - max - min) / 2) / (2 * RGBMAX - max - min)
    };
    let delta = |c: i32| ((max - c) * (HLSMAX / 6) + (max - min) / 2) / (max - min);
    let (rd, gd, bd) = (delta(r), delta(g), delta(b));
    let mut h = if r == max {
        bd - gd
    } else if g == max {
        HLSMAX / 3 + rd - bd
    } else {
        2 * HLSMAX / 3 + gd - rd
    };
    if h < 0 {
        h += HLSMAX;
    }
    if h > HLSMAX {
        h -= HLSMAX;
    }
    (h as u16, l as u16, s as u16)
}

fn hue_to_rgb(n1: i32, n2: i32, mut hue: i32) -> i32 {
    if hue < 0 {
        hue += HLSMAX;
    }
    if hue > HLSMAX {
        hue -= HLSMAX;
    }
    if hue < HLSMAX / 6 {
        n1 + ((n2 - n1) * hue + HLSMAX / 12) / (HLSMAX / 6)
    } else if hue < HLSMAX / 2 {
        n2
    } else if hue < HLSMAX * 2 / 3 {
        n1 + ((n2 - n1) * (HLSMAX * 2 / 3 - hue) + HLSMAX / 12) / (HLSMAX / 6)
    } else {
        n1
    }
}

/// The `COLORREF` of `(hue, luminance, saturation)`; each channel is
/// clamped to 0..=255 (inferred: values above 240 are not rejected).
pub fn hls_to_rgb(h: u16, l: u16, s: u16) -> u32 {
    let (h, l, s) = (i32::from(h), i32::from(l), i32::from(s));
    let c = |v: i32| v.clamp(0, RGBMAX) as u32;
    if s == 0 {
        let v = c(l * RGBMAX / HLSMAX);
        return v | v << 8 | v << 16;
    }
    let m2 =
        if l <= HLSMAX / 2 { (l * (HLSMAX + s) + HLSMAX / 2) / HLSMAX } else { l + s - (l * s + HLSMAX / 2) / HLSMAX };
    let m1 = 2 * l - m2;
    let ch = |hue: i32| c((hue_to_rgb(m1, m2, hue) * RGBMAX + HLSMAX / 2) / HLSMAX);
    ch(h + HLSMAX / 3) | ch(h) << 8 | ch(h - HLSMAX / 3) << 16
}

/// `ColorAdjustLuma(rgb, n, scale)`: `n` is in units of 0.1 percent of the
/// luminance range (Learn); with `scale` it is added to the colour's
/// luminance, without it it is the luminance. The result is clamped to
/// 0..=240 (Learn). `n` of 0 with `scale` returns the colour unchanged,
/// not a round trip through HLS (inferred).
pub fn adjust_luma(rgb: u32, n: i32, scale: bool) -> u32 {
    if scale && n == 0 {
        return rgb & 0xFF_FFFF;
    }
    let (h, l, s) = rgb_to_hls(rgb);
    let step = (i64::from(n) * i64::from(HLSMAX) / 1000) as i32;
    let l = if scale { i32::from(l).saturating_add(step) } else { step };
    hls_to_rgb(h, l.clamp(0, HLSMAX) as u16, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primaries_and_greys() {
        assert_eq!(rgb_to_hls(0x0000FF), (0, 120, 240)); // red
        assert_eq!(rgb_to_hls(0x00FF00), (80, 120, 240)); // green
        assert_eq!(rgb_to_hls(0xFF0000), (160, 120, 240)); // blue
        assert_eq!(rgb_to_hls(0x000000), (160, 0, 0));
        assert_eq!(rgb_to_hls(0xFFFFFF), (160, 240, 0));
        assert_eq!(rgb_to_hls(0x808080), (160, 120, 0));
        assert_eq!(hls_to_rgb(0, 120, 240), 0x0000FF);
        assert_eq!(hls_to_rgb(80, 120, 240), 0x00FF00);
        assert_eq!(hls_to_rgb(160, 120, 240), 0xFF0000);
        assert_eq!(hls_to_rgb(0, 240, 0), 0xFFFFFF);
        assert_eq!(hls_to_rgb(0, 0, 0), 0);
    }

    #[test]
    fn round_trips_stay_close() {
        for rgb in [0x123456u32, 0xC0FFEE, 0x7F7F00, 0x010203, 0xFEDCBA] {
            let (h, l, s) = rgb_to_hls(rgb);
            let back = hls_to_rgb(h, l, s);
            for k in 0..3 {
                let (a, b) = ((rgb >> (8 * k)) & 0xFF, (back >> (8 * k)) & 0xFF);
                assert!(a.abs_diff(b) <= 3, "{rgb:06x} -> {back:06x}");
            }
        }
    }

    #[test]
    fn luma() {
        assert_eq!(adjust_luma(0x123456, 0, true), 0x123456);
        assert_eq!(adjust_luma(0x0000FF, 1000, true), 0xFFFFFF);
        assert_eq!(adjust_luma(0x0000FF, -1000, true), 0);
        assert_eq!(adjust_luma(0x0000FF, 500, false), 0x0000FF);
        assert_eq!(adjust_luma(0x808080, 0, false), 0);
        assert_eq!(adjust_luma(0x0000FF, 2000, false), 0xFFFFFF);
    }
}
