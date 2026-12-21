//! The wl_shm presenter's pure parts (D1028, plan §10.1).

use super::copy::{BLACK, Source, Target, render};
use super::plan::{MAX_SLOTS, Mapping, Pick, Rect, Slot, buffer_bytes, capacity_for, pick, region, written};

/// A small deterministic generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u32) -> i32 {
        (self.next() % u64::from(n.max(1))) as i32
    }
}

/// A frame whose every pixel differs: `0xAARRGGBB` from its index and
/// `seed`, alpha included.
fn frame(w: u32, h: u32, seed: u32) -> Vec<u8> {
    (0..w * h).flat_map(|i| (i.wrapping_mul(2_654_435_761) ^ seed).to_le_bytes()).collect()
}

fn px(bytes: &[u8], width: i32, x: i32, y: i32) -> [u8; 4] {
    let i = (y * width + x) as usize * 4;
    bytes[i..i + 4].try_into().unwrap()
}

/// SDL's nearest scaling of a whole frame into `(ox, oy, ww, wh)` of a
/// `dw` x `dh` buffer (`SDL_stretch.c`'s `SDL_SCALE_NEAREST__START` and
/// `__HEIGHT`), borders opaque black: the reference the presenter matches.
fn sdl_nearest(f: &[u8], fw: u32, fh: u32, m: &Mapping) -> Vec<u8> {
    let mut out: Vec<u8> = BLACK.repeat((m.dw * m.dh) as usize);
    let incy = (u64::from(fh) << 16) / m.wh as u64;
    let incx = (u64::from(fw) << 16) / m.ww as u64;
    let mut posy = incy / 2;
    for y in 0..m.wh {
        let sy = (posy >> 16) as u32;
        posy += incy;
        let mut posx = incx / 2;
        for x in 0..m.ww {
            let sx = (posx >> 16) as u32;
            posx += incx;
            let s = ((sy * fw + sx) * 4) as usize;
            let d = (((m.oy + y) * m.dw + m.ox + x) * 4) as usize;
            out[d..d + 4].copy_from_slice(&f[s..s + 4]);
        }
    }
    out
}

fn whole(f: &[u8], fw: u32, fh: u32, m: &Mapping, force_alpha: bool) -> Vec<u8> {
    let mut buf = vec![0x5A; (m.dw * m.dh * 4) as usize];
    let mut t = Target { bytes: &mut buf, width: m.dw, height: m.dh };
    render(&mut t, Source { pixels: f, width: fw, height: fh }, m, Rect::full(m.dw, m.dh), force_alpha);
    buf
}

#[test]
fn the_identity_maps_every_pixel_to_itself() {
    let m = Mapping::new(640, 480, 640, 480, true);
    assert_eq!(m.image(), Rect::full(640, 480));
    assert!(m.one_to_one() && !m.borders());
    assert_eq!(m.destination([10, 20, 30, 40]), Rect { x0: 10, y0: 20, x1: 30, y1: 40 });
    assert_eq!((m.source_x(0), m.source_x(639), m.source_y(479)), (0, 639, 479));
    let f = frame(640, 480, 7);
    assert_eq!(whole(&f, 640, 480, &m, false), f, "a 1:1 present is the frame");
}

#[test]
fn fit_rectangles_are_todays() {
    // D342: the limiting side decides, centred on black.
    let m = Mapping::new(640, 480, 2560, 1440, true);
    assert_eq!((m.ox, m.oy, m.ww, m.wh), (320, 0, 1920, 1440));
    let m = Mapping::new(800, 600, 1280, 800, true);
    assert_eq!((m.ox, m.oy, m.ww, m.wh), (107, 0, 1066, 800));
    let m = Mapping::new(1280, 400, 1280, 800, true);
    assert_eq!((m.ox, m.oy, m.ww, m.wh), (0, 200, 1280, 400));
    assert!(m.borders());
    // With borders a present changes the whole buffer (today's whole update).
    assert_eq!(m.destination([0, 0, 1, 1]), Rect::full(1280, 800));
    // Without fit the frame is stretched over the whole buffer (D340).
    let m = Mapping::new(800, 600, 1280, 800, false);
    assert_eq!((m.ox, m.oy, m.ww, m.wh), (0, 0, 1280, 800));
    assert!(!m.borders() && !m.one_to_one());
}

#[test]
fn a_dirty_rectangle_goes_where_todays_formula_put_it() {
    let mut rng = Rng(0x1D28);
    for (fw, fh, dw, dh) in [(640, 480, 1000, 700), (800, 600, 1280, 800), (1280, 800, 640, 400), (7, 5, 13, 11)] {
        let m = Mapping::new(fw, fh, dw, dh, false);
        let (sx, sy) = (f64::from(dw) / f64::from(fw), f64::from(dh) / f64::from(fh));
        for _ in 0..200 {
            let (x0, y0) = (rng.below(fw), rng.below(fh));
            let (x1, y1) = (x0 + 1 + rng.below(fw - x0 as u32), y0 + 1 + rng.below(fh - y0 as u32));
            let want = Rect {
                x0: (f64::from(x0) * sx).floor() as i32,
                y0: (f64::from(y0) * sy).floor() as i32,
                x1: ((f64::from(x1) * sx).ceil() as i32).min(dw),
                y1: ((f64::from(y1) * sy).ceil() as i32).min(dh),
            };
            assert_eq!(m.destination([x0, y0, x1, y1]), want, "{fw}x{fh} -> {dw}x{dh}");
        }
    }
}

#[test]
fn a_whole_scaled_present_is_sdls_nearest_pixel_for_pixel() {
    for (fw, fh, dw, dh, fit) in [
        (640, 480, 1280, 960, false),
        (640, 480, 1000, 700, false),
        (800, 600, 1280, 800, true),
        (1280, 800, 640, 400, false),
        (1280, 800, 1000, 333, false),
        (320, 200, 1280, 800, true),
        (7, 5, 13, 11, false),
        (3, 3, 1, 1, false),
        (1, 1, 5, 4, true),
    ] {
        let m = Mapping::new(fw, fh, dw, dh, fit);
        let f = frame(fw, fh, 3);
        assert_eq!(whole(&f, fw, fh, &m, false), sdl_nearest(&f, fw, fh, &m), "{fw}x{fh} -> {dw}x{dh} fit {fit}");
    }
}

#[test]
fn partial_presents_leave_the_buffer_a_whole_present_would() {
    let mut rng = Rng(0xD1028);
    for (fw, fh, dw, dh, fit) in [
        (640, 480, 640, 480, false),
        (640, 480, 1000, 700, false),
        (100, 75, 33, 21, false),
        (61, 47, 200, 151, false),
        (800, 600, 1280, 800, true),
    ] {
        let m = Mapping::new(fw, fh, dw, dh, fit);
        let mut f = frame(fw, fh, 1);
        let mut buf = whole(&f, fw, fh, &m, false);
        for round in 0..60u32 {
            // Change a rectangle of the frame, present it.
            let (x0, y0) = (rng.below(fw), rng.below(fh));
            let (x1, y1) = (x0 + 1 + rng.below((fw - x0 as u32).min(40)), y0 + 1 + rng.below((fh - y0 as u32).min(40)));
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * fw as i32 + x) * 4) as usize;
                    f[i..i + 4].copy_from_slice(&(round.wrapping_mul(97) ^ (x * 31 + y) as u32).to_le_bytes());
                }
            }
            let d = m.destination([x0, y0, x1, y1]);
            let mut t = Target { bytes: &mut buf, width: dw, height: dh };
            render(&mut t, Source { pixels: &f, width: fw, height: fh }, &m, d, false);
            assert_eq!(buf, whole(&f, fw, fh, &m, false), "{fw}x{fh} -> {dw}x{dh}, round {round}");
        }
    }
}

#[test]
fn alpha_is_forced_or_kept_and_borders_are_opaque_black() {
    let f: Vec<u8> = [0x10u8, 0x20, 0x30, 0x40].repeat(4 * 2);
    // Kept: premultiplied ARGB goes through bit for bit.
    let m = Mapping::new(4, 2, 4, 2, false);
    assert_eq!(whole(&f, 4, 2, &m, false), f);
    // Forced: an opaque frame in a buffer with alpha.
    assert_eq!(whole(&f, 4, 2, &m, true), [0x10u8, 0x20, 0x30, 0xFF].repeat(8));
    // Borders: a 4x2 frame fit into 8x8 leaves rows above and below black.
    let m = Mapping::new(4, 2, 8, 8, true);
    assert_eq!((m.ox, m.oy, m.ww, m.wh), (0, 2, 8, 4));
    let b = whole(&f, 4, 2, &m, true);
    assert_eq!(px(&b, 8, 0, 0), BLACK);
    assert_eq!(px(&b, 8, 7, 7), BLACK);
    assert_eq!(px(&b, 8, 3, 3), [0x10, 0x20, 0x30, 0xFF]);
    // Side borders, odd sizes.
    let m = Mapping::new(3, 3, 7, 5, true);
    assert_eq!((m.ox, m.oy, m.ww, m.wh), (1, 0, 5, 5));
    let b = whole(&frame(3, 3, 9), 3, 3, &m, false);
    for y in 0..5 {
        assert_eq!(px(&b, 7, 0, y), BLACK);
        assert_eq!(px(&b, 7, 6, y), BLACK);
    }
}

#[test]
fn tiny_and_odd_sizes_and_regions_past_the_buffer() {
    let f = frame(1, 1, 5);
    let m = Mapping::new(1, 1, 1, 1, false);
    assert_eq!(whole(&f, 1, 1, &m, false), f);
    // A 1x1 frame stretched over a buffer: one colour.
    let m = Mapping::new(1, 1, 3, 2, false);
    assert_eq!(whole(&f, 1, 1, &m, false), f.repeat(6));
    // A region reaching past the buffer is clipped; an empty one writes
    // nothing.
    let m = Mapping::new(5, 3, 5, 3, false);
    let f = frame(5, 3, 2);
    let mut buf = vec![0u8; 5 * 3 * 4];
    let mut t = Target { bytes: &mut buf, width: 5, height: 3 };
    render(&mut t, Source { pixels: &f, width: 5, height: 3 }, &m, Rect { x0: -4, y0: -4, x1: 99, y1: 99 }, false);
    assert_eq!(buf, f);
    let mut t = Target { bytes: &mut buf, width: 5, height: 3 };
    let before = t.bytes.to_vec();
    render(&mut t, Source { pixels: &f, width: 5, height: 3 }, &m, Rect::EMPTY, false);
    assert_eq!(buf, before);
}

#[test]
fn sizes_are_checked() {
    assert_eq!(buffer_bytes(1280, 800), Some(1280 * 800 * 4));
    assert_eq!(buffer_bytes(0, 10), None);
    assert_eq!(buffer_bytes(-1, 10), None);
    assert_eq!(buffer_bytes(1 << 15, 1 << 15), None, "4 GiB overflows wl_shm's i32");
    assert_eq!(buffer_bytes(i32::MAX, 1), None);
    assert_eq!(capacity_for(1000), 1500);
    assert_eq!(capacity_for(i32::MAX as usize - 10), i32::MAX as usize);
}

fn slot(w: i32, h: i32) -> Slot {
    Slot {
        busy: false,
        retired: false,
        width: w,
        height: h,
        capacity: capacity_for(buffer_bytes(w, h).unwrap()),
        stale: Rect::full(w, h),
    }
}

#[test]
fn slots_are_made_reused_and_deferred() {
    let (w, h) = (100, 50);
    let mut slots: Vec<Slot> = Vec::new();
    // Nothing yet: make one, write it, it goes on screen.
    assert_eq!(pick(&slots, w, h), Pick::Make);
    slots.push(slot(w, h));
    written(&mut slots, 0, Rect::full(w, h));
    slots[0].busy = true;
    // The first is busy: a second, then a third.
    assert_eq!(pick(&slots, w, h), Pick::Make);
    slots.push(slot(w, h));
    let d = Rect { x0: 1, y0: 1, x1: 9, y1: 9 };
    assert_eq!(region(&slots[1], d, w, h), Rect::full(w, h), "a new slot lacks everything");
    written(&mut slots, 1, d);
    slots[1].busy = true;
    assert_eq!(slots[0].stale, d, "the other slot now lacks the damage");
    assert_eq!(pick(&slots, w, h), Pick::Make);
    slots.push(slot(w, h));
    written(&mut slots, 2, Rect { x0: 50, y0: 20, x1: 60, y1: 30 });
    slots[2].busy = true;
    assert_eq!(slots.len(), MAX_SLOTS);
    // All three busy: the present waits.
    assert_eq!(pick(&slots, w, h), Pick::Defer);
    // A release: the slot lacking the least is reused, and the copy covers
    // what it lacks and the new damage.
    slots[0].busy = false;
    slots[1].busy = false;
    assert_eq!(slots[1].stale, Rect { x0: 50, y0: 20, x1: 60, y1: 30 });
    assert_eq!(slots[0].stale, Rect { x0: 1, y0: 1, x1: 60, y1: 30 });
    assert_eq!(pick(&slots, w, h), Pick::Reuse(1));
    let d2 = Rect { x0: 0, y0: 40, x1: 5, y1: 45 };
    assert_eq!(region(&slots[1], d2, w, h), Rect { x0: 0, y0: 20, x1: 60, y1: 45 });
}

#[test]
fn resizes_reuse_pools_that_hold_them_and_retire_the_rest() {
    let mut slots = vec![slot(100, 100), slot(100, 100)];
    slots[0].busy = true;
    // Smaller: the free slot's pool holds it, a new wl_buffer on it.
    assert_eq!(pick(&slots, 90, 90), Pick::Rebuffer(1));
    // A little larger: still within the pool's headroom.
    assert_eq!(pick(&slots, 110, 110), Pick::Rebuffer(1));
    // Much larger: the free slot is too small (the caller retires it) and a
    // new one is made, the busy one still counting.
    assert_eq!(pick(&slots, 400, 400), Pick::Make);
    // Three slots, two busy, the free one too small: it goes, one is made.
    slots.push(slot(100, 100));
    slots[2].busy = true;
    assert_eq!(pick(&slots, 400, 400), Pick::Make);
    // A retired slot awaiting its release still counts toward the limit.
    slots[1].retired = true;
    slots[1].busy = true;
    assert_eq!(pick(&slots, 400, 400), Pick::Defer);
    // A retired slot is never reused, even when free and of the size.
    let slots = vec![Slot { retired: true, ..slot(10, 10) }];
    assert_eq!(pick(&slots, 10, 10), Pick::Make);
}

#[test]
fn every_write_covers_what_the_slot_lacks_in_any_order_of_releases() {
    // A buffer model: each slot's pixels are the frame version that last
    // wrote them; a present writes region() of the chosen slot, which must
    // then equal the current frame everywhere.
    let (w, h) = (16, 8);
    let mut rng = Rng(42);
    let mut slots: Vec<Slot> = Vec::new();
    let mut bufs: Vec<Vec<u32>> = Vec::new();
    let mut current = vec![0u32; (w * h) as usize];
    for version in 1..400u32 {
        // Some releases in any order.
        for s in slots.iter_mut() {
            if s.busy && rng.below(3) == 0 {
                s.busy = false;
            }
        }
        let (x0, y0) = (rng.below(w as u32), rng.below(h as u32));
        let d = Rect { x0, y0, x1: x0 + 1 + rng.below((w - x0) as u32), y1: y0 + 1 + rng.below((h - y0) as u32) };
        for y in d.y0..d.y1 {
            for x in d.x0..d.x1 {
                current[(y * w + x) as usize] = version;
            }
        }
        let i = match pick(&slots, w, h) {
            Pick::Defer => {
                assert!(slots.iter().all(|s| s.busy), "deferred only when every slot is busy");
                // The platform re-marks the rectangle: the next present
                // carries it. Model that by keeping it pending on every slot.
                for s in slots.iter_mut() {
                    s.stale = s.stale.union(&d);
                }
                continue;
            }
            Pick::Reuse(i) => i,
            Pick::Rebuffer(_) => unreachable!("one size"),
            Pick::Make => {
                slots.push(slot(w, h));
                bufs.push(vec![u32::MAX; (w * h) as usize]);
                slots.len() - 1
            }
        };
        assert!(!slots[i].busy, "a busy slot is never written");
        let reg = region(&slots[i], d, w, h);
        for y in reg.y0..reg.y1 {
            for x in reg.x0..reg.x1 {
                bufs[i][(y * w + x) as usize] = current[(y * w + x) as usize];
            }
        }
        assert_eq!(bufs[i], current, "version {version}: slot {i} shows the current frame");
        written(&mut slots, i, d);
        slots[i].busy = true;
        assert!(slots.len() <= MAX_SLOTS);
    }
}
