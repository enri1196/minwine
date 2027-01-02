extern crate std;

use std::string::String;
use std::vec::Vec;

use super::*;

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[test]
fn the_clock_runs_at_its_rate_and_stands_still() {
    let mut c = Clock::default();
    c.set(5 * SECOND, 100);
    assert_eq!(c.position(900), 5 * SECOND);
    c.run(true, 1000);
    assert_eq!(c.position(1000 + SECOND as u64), 6 * SECOND);
    c.set_rate(2.0, 1000 + SECOND as u64);
    assert_eq!(c.position(1000 + 2 * SECOND as u64), 8 * SECOND);
    c.run(false, 1000 + 2 * SECOND as u64);
    assert_eq!(c.position(u64::MAX), 8 * SECOND);
    c.set(0, 7);
    assert_eq!(c.position(9), 0);
    // A clock read before the start does not go back.
    c.run(true, 50);
    assert_eq!(c.position(40), 0);
}

#[test]
fn sound_is_put_right_when_it_is_far_off() {
    assert_eq!(align(SECOND, SECOND + SYNC_TOLERANCE, 48_000), Align::Now);
    assert_eq!(align(SECOND, SECOND - SYNC_TOLERANCE, 48_000), Align::Now);
    assert_eq!(align(0, SECOND, 48_000), Align::Skip(48_000));
    assert_eq!(align(SECOND / 2, 0, 44_100), Align::Silence(22_050));
}

#[test]
fn balance_turns_one_side_down() {
    assert_eq!(balance_gains(0.0), [1.0, 1.0]);
    assert_eq!(balance_gains(1.0), [0.0, 1.0]);
    assert_eq!(balance_gains(-0.5), [1.0, 0.5]);
    assert_eq!(balance_gains(-7.0), [1.0, 0.0]);
}

#[test]
fn rectangles_lie_within_their_surface() {
    assert_eq!(Area::of_rect([1, 2, 11, 22], 11, 22), Some(Area { x: 1, y: 2, w: 10, h: 20 }));
    for bad in [[0, 0, 12, 22], [0, 0, 11, 23], [-1, 0, 5, 5], [5, 0, 5, 5], [0, 6, 5, 5]] {
        assert_eq!(Area::of_rect(bad, 11, 22), None, "{bad:?}");
    }
    assert_eq!(source_of([0.0, 0.5, 1.0, 1.0], 640, 360), Some([0.0, 180.0, 640.0, 180.0]));
    for bad in [[0.0, 0.0, 1.1, 1.0], [0.5, 0.0, 0.5, 1.0], [f32::NAN, 0.0, 1.0, 1.0], [-0.1, 0.0, 1.0, 1.0]] {
        assert_eq!(source_of(bad, 640, 360), None, "{bad:?}");
    }
}

#[test]
fn a_picture_keeps_its_proportions() {
    let all = |w, h| Area { x: 0, y: 0, w, h };
    assert_eq!(fit(1920.0, 1080.0, all(1280, 720)), all(1280, 720));
    // 1366 by 768 is not quite 16 to 9.
    assert_eq!(fit(1920.0, 1080.0, all(1366, 768)), all(1366, 768));
    assert_eq!(fit(1920.0, 1080.0, all(1000, 1000)), Area { x: 0, y: 218, w: 1000, h: 563 });
    assert_eq!(fit(100.0, 200.0, Area { x: 10, y: 20, w: 400, h: 100 }), Area { x: 185, y: 20, w: 50, h: 100 });
    assert_eq!(fit(10_000.0, 1.0, all(8, 8)).h, 1);
}

#[test]
fn places_between_pixels() {
    // One for one: each pixel is itself.
    for i in 0..4 {
        assert_eq!(between(i, 4, 0.0, 4.0, 4), Between { at: i, part: 0 });
    }
    // Twice as many: a quarter and three quarters of the way.
    let twice: Vec<Between> = (0..4).map(|i| between(i, 4, 0.0, 2.0, 2)).collect();
    let b = |at, part| Between { at, part };
    assert_eq!(twice, [b(0, 0), b(0, 64), b(0, 192), b(1, 0)]);
    assert_eq!(between(0, 1, 0.0, 0.0, 0), b(0, 0));
}

#[test]
fn rows_are_mixed_and_swapped() {
    let xs = [Between { at: 0, part: 128 }, Between { at: 1, part: 0 }];
    let mut out = [0; 2];
    scale_row(&[0xFF00_0000, 0xFFFF_FFFF], &[0xFF00_0000, 0xFFFF_FFFF], 77, &xs, &mut out);
    assert_eq!(out, [0xFF7F_7F7F, 0xFFFF_FFFF]);
    scale_row(&[0, 0], &[0xFFFF_FFFF, 0xFFFF_FFFF], 0, &xs, &mut out);
    assert_eq!(out, [0, 0]);
    let mut row = [0x1122_3344];
    swap_red_and_blue(&mut row);
    assert_eq!(row, [0x1144_3322]);
}

#[test]
fn formats_and_ratios() {
    assert_eq!(blue_first(87), Some(true));
    assert_eq!(blue_first(28), Some(false));
    assert_eq!(blue_first(103), None);
    assert_eq!(aspect_ratio(1920, 1080), (16, 9));
    assert_eq!(aspect_ratio(0, 0), (0, 0));
}

#[test]
fn types_that_can_play() {
    for (kind, want) in [
        ("video/mp4", 1),
        (" Video/MP4 ; x=1", 1),
        ("video/mp4; codecs=\"avc1.42E01E, mp4a.40.2\"", 2),
        ("video/mp4; codecs=\"hev1.1\"", 0),
        ("video/mp4; codecs=", 0),
        ("video/webm", 0),
        ("", 0),
    ] {
        assert_eq!(can_play(&units(kind)), want, "{kind}");
    }
}

#[test]
fn addresses_name_files() {
    let path = |url: &str| {
        let mut p = [0xFFFF; 32];
        match path_of(&units(url), &mut p) {
            Source::File(n) => {
                assert_eq!(p[n], 0);
                String::from_utf16(&p[..n]).unwrap()
            }
            other => std::format!("{other:?}"),
        }
    };
    for (url, want) in [
        (r"C:\a b\c.mp4", r"C:\a b\c.mp4"),
        ("clip.mp4", "clip.mp4"),
        ("file:///C:/a%20b/%C3%A9.mp4", r"C:\a b\é.mp4"),
        ("FILE:///c|/x", r"c|\x"),
        ("file://server/share/x", r"\\server\share\x"),
        ("file:///folder/x", r"\folder\x"),
        ("http://example.org/a.mp4", "Other"),
        ("ms-appx:///a.mp4", "Other"),
        ("", "Malformed"),
        ("file:///C:/%FF%FF%FF%FF%FF", "Malformed"),
        ("a-name-that-is-longer-than-the-room-there-is", "Malformed"),
    ] {
        assert_eq!(path(url), want, "{url}");
    }
}
