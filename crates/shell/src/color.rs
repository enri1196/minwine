//! shlwapi's `ColorRGBToHLS`, `ColorHLSToRGB` and `ColorAdjustLuma` (M9
//! Task 46 step 2, D738): hue, luminance and saturation from 0 to 240
//! (Learn). The integer formulas are those of Microsoft's published sample
//! for converting between RGB and HLS (Knowledge Base article 29240). What
//! Windows makes of values out of the range, and its steps of a luminance, are
//! worked out from run 52351796023, whose every line they give (D1467).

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

/// `ColorHLSToRGB`: [`hls_to_rgb`] as shlwapi has it, whose sums are 16 bits
/// wide and wrap. A grey is one of hue 160: any other hue without a saturation
/// is black.
pub fn hls_to_colorref(h: u16, l: u16, s: u16) -> u32 {
    const MAX: u32 = HLSMAX as u32;
    let (light, full) = (u32::from(l), u32::from(s));
    if s == 0 {
        let grey = if i32::from(h) == UNDEFINED { (light * RGBMAX as u32 / MAX) & 0xFF } else { 0 };
        return grey | grey << 8 | grey << 16;
    }
    let half = MAX / 2;
    let upper = if light <= half {
        light.wrapping_mul(MAX + full).wrapping_add(half) / MAX
    } else {
        (light + full).wrapping_sub(light.wrapping_mul(full).wrapping_add(half) / MAX)
    } as u16;
    let lower = l.wrapping_mul(2).wrapping_sub(upper);
    let channel = |hue: u16| {
        let hue = i32::from(if hue > HLSMAX as u16 { hue - HLSMAX as u16 } else { hue });
        let span = i32::from(upper) - i32::from(lower);
        let part = |hue: i32| i32::from(lower) + (span * hue + HLSMAX / 12) / (HLSMAX / 6);
        let value = match hue {
            0..40 => part(hue),
            40..120 => i32::from(upper),
            120..160 => part(HLSMAX * 2 / 3 - hue),
            _ => i32::from(lower),
        } as u16;
        (u32::from(value.wrapping_mul(RGBMAX as u16).wrapping_add(half as u16)) / MAX) & 0xFF
    };
    let third = HLSMAX as u16 / 3;
    channel(h.wrapping_add(third)) | channel(h) << 8 | channel(h.wrapping_sub(third)) << 16
}

/// `ColorAdjustLuma(rgb, n, scale)`, `n` in thousandths. With `scale` the
/// luminance goes that part of the way to 241 (to 0 when `n` is negative), and
/// without it `n` thousandths of the range are added: Learn has the two the
/// other way round. `n` of 0 is the colour itself, its high byte included.
pub fn adjust_luma(rgb: u32, n: i32, scale: bool) -> u32 {
    if n == 0 {
        return rgb;
    }
    let (h, l, s) = rgb_to_hls(rgb);
    let light = i32::from(l);
    let l = match scale {
        true if n > 0 => light.wrapping_mul(1000i32.wrapping_sub(n)).wrapping_add(n.wrapping_mul(HLSMAX + 1)) / 1000,
        true => light.wrapping_mul(n.wrapping_add(1000)) / 1000,
        false => (light + n.wrapping_mul(HLSMAX) / 1000).clamp(0, HLSMAX),
    };
    hls_to_colorref(h, l as u16, s)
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
        assert_eq!(adjust_luma(0xFF12_3456, 0, false), 0xFF12_3456);
        assert_eq!(adjust_luma(0x0000FF, -1000, true), 0);
        assert_eq!(adjust_luma(0x0000FF, 2000, false), 0xFFFFFF);
        assert_eq!(adjust_luma(0x0000FF, -2000, false), 0);
    }

    /// In the range the two conversions are one, but for a grey's hue.
    #[test]
    fn one_formula_in_range() {
        for h in 0..=240 {
            for l in 0..=240 {
                for s in (1..=240).step_by(7) {
                    assert_eq!(hls_to_colorref(h, l, s), hls_to_rgb(h, l, s), "{h} {l} {s}");
                }
            }
        }
        assert_eq!((hls_to_colorref(160, 120, 0), hls_to_colorref(161, 120, 0)), (0x7F7F7F, 0));
    }
}
