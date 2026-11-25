//! D441: the PNG fixtures of `tools/icons/make_png_icons.py` (each
//! `NAME.png` decodes to its `NAME.bgra`; each `bad_*.png` fails), and the
//! icon image built from a PNG resource.

use super::*;
use crate::cursors::from_resource;
use std::path::PathBuf;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/cursors/png/fixtures")
}

fn read(name: &str) -> Vec<u8> {
    std::fs::read(fixtures().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn every_fixture_decodes_to_its_pixels_or_fails() {
    let mut names: Vec<String> = std::fs::read_dir(fixtures())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".png"))
        .collect();
    names.sort();
    let (mut good, mut bad) = (0, 0);
    for n in &names {
        let got = decode(&read(n));
        if n.starts_with("bad_") {
            assert!(got.is_none(), "{n} decoded");
            bad += 1;
            continue;
        }
        let got = got.unwrap_or_else(|| panic!("{n} did not decode"));
        let want = read(&n.replace(".png", ".bgra"));
        assert_eq!(got.bgra.len(), 4 * (got.width * got.height) as usize, "{n}");
        if got.bgra != want {
            let i = got.bgra.iter().zip(&want).position(|(a, b)| a != b).unwrap_or(0) / 4;
            let (x, y) = (i as u32 % got.width, i as u32 / got.width);
            panic!("{n}: pixel ({x}, {y}) is {:?}, want {:?}", &got.bgra[4 * i..4 * i + 4], &want[4 * i..4 * i + 4]);
        }
        good += 1;
    }
    // Every colour type and depth, tRNS, Adam7, the ancillary chunks.
    assert_eq!((good, bad), (31, 12), "good and bad fixtures");
}

#[test]
fn sizes_are_checked_before_decoding() {
    let (h, _) = clean(&read("max_width.png")).unwrap();
    assert_eq!((h.width, h.height), (256, 2));
    // 257 and 65536 pixels wide: refused at IHDR, before any allocation.
    assert!(clean(&read("bad_wide.png")).is_none());
    assert!(clean(&read("bad_huge.png")).is_none());
    // An iCCP that would inflate to 32 MiB is dropped, not inflated.
    let anc = read("rgba8_ancillary.png");
    let (_, cleaned) = clean(&anc).unwrap();
    assert!(cleaned.len() < 1024 && anc.len() > 32 * 1024, "{} of {}", cleaned.len(), anc.len());
    assert!(!cleaned.windows(4).any(|w| w == b"iCCP" || w == b"gAMA" || w == b"zTXt"));
}

/// The checks and the decoder without `decode`'s catch_unwind, so that a
/// panic fails the test.
fn decode_uncaught(data: &[u8]) -> Option<Decoded> {
    let (h, png) = clean(data)?;
    convert(&h, &png)
}

#[test]
fn every_prefix_and_byte_change_fails_or_decodes_without_panicking() {
    for name in ["rgba8_adam7.png", "palette8_trns.png", "grey16_trns.png"] {
        let whole = read(name);
        for n in 0..whole.len() {
            assert!(decode_uncaught(&whole[..n]).is_none(), "{name}: prefix {n}");
        }
        for i in 0..whole.len() {
            for flip in [0x01, 0x5A, 0xFF] {
                let mut b = whole.clone();
                b[i] ^= flip;
                let _ = decode_uncaught(&b);
            }
        }
    }
}

#[test]
fn a_png_resource_is_an_icon_with_alpha() {
    let data = read("rgba8.png");
    let img = from_resource(&data, true).unwrap();
    let want = read("rgba8.bgra");
    assert_eq!((img.width, img.height, img.hot, img.alpha), (12, 9, (6, 4), true));
    let color = img.color.as_ref().unwrap();
    let stride = crate::cursors::mono_stride(12);
    for y in 0..9usize {
        for x in 0..12usize {
            let i = 4 * (y * 12 + x);
            let masked = img.mask[y * stride + (x >> 3)] & (0x80 >> (x & 7)) != 0;
            // The AND mask is set where alpha is 0; the colour there is 0.
            assert_eq!(masked, want[i + 3] == 0, "mask at ({x}, {y})");
            let c = &color[i..i + 4];
            if masked {
                assert_eq!(c, [0, 0, 0, 0]);
            } else {
                assert_eq!(c, &want[i..i + 4], "colour at ({x}, {y})");
            }
        }
    }
    // The straight alpha survives to the native image and scaling.
    let argb = img.argb();
    assert_eq!(argb[4 * 5 + 3], want[4 * 5 + 3]);
    assert!(img.scaled(24, 18).alpha);
    // Premultiplied for drawing.
    let pm = img.premultiplied().unwrap();
    let i = 4 * 5;
    assert_eq!(pm[i + 3], want[i + 3]);
    assert_eq!(u32::from(pm[i]), (u32::from(want[i]) * u32::from(want[i + 3]) + 127) / 255);
    // A cursor resource: the hot spot first, then the PNG.
    let mut cur = vec![3, 0, 4, 0];
    cur.extend_from_slice(&data);
    let c = from_resource(&cur, false).unwrap();
    assert_eq!((c.icon, c.hot, c.width), (false, (3, 4), 12));
    // A bad PNG is no image.
    assert!(from_resource(&read("bad_truncated.png"), true).is_none());
}

#[test]
fn a_32_bpp_dib_with_alpha_keeps_it() {
    // 2 x 2, 32 bpp, alpha 0, 128, 255, 255; a clear AND mask.
    let mut res = vec![0u8; 40 + 16 + 8];
    res[0] = 40;
    res[4] = 2;
    res[8] = 4;
    res[12] = 1;
    res[14] = 32;
    for (k, a) in [0u8, 128, 255, 255].iter().enumerate() {
        res[40 + 4 * k..40 + 4 * k + 4].copy_from_slice(&[10, 20, 30, *a]);
    }
    let img = from_resource(&res, true).unwrap();
    assert!(img.alpha);
    // Bottom-up: the first pixel is (0, 1), masked (alpha 0).
    assert_eq!(img.mask[2] & 0x80, 0x80);
    assert_eq!(&img.color.as_ref().unwrap()[12..16], &[10, 20, 30, 128]);
    // Alpha all 0: no alpha, the mask from alpha masks everything.
    for k in 0..4 {
        res[40 + 4 * k + 3] = 0;
    }
    assert!(!from_resource(&res, true).unwrap().alpha);
}
