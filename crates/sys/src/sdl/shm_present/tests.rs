//! The wl_shm presenter's pure parts (D1031, plan §10.1).

use super::copy::{BLACK, Source, Target, render};
use super::plan::{
    FRAME_TIMEOUT, Gate, MAX_SLOTS, Mapping, Pace, Pick, Rect, Slot, buffer_bytes, capacity_for, pick, region, written,
};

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

// Frame pacing (D1034).

#[test]
fn a_commit_waits_for_its_frame_callback_or_sdls_timeout() {
    let t = std::time::Instant::now();
    let ms = |n| t + std::time::Duration::from_millis(n);
    let mut p = Pace::default();
    assert_eq!(p.gate(t), Gate::Go { dropped: None }, "nothing pending: commit");
    p.requested(1, t);
    assert_eq!(p.gate(ms(1)), Gate::Wait);
    assert_eq!(p.gate(ms(49)), Gate::Wait);
    // Another callback's done (a dropped one) changes nothing.
    assert!(!p.done(9));
    assert_eq!(p.gate(ms(20)), Gate::Wait);
    // Its own: the next commit goes at once.
    assert!(p.done(1));
    assert_eq!(p.gate(ms(20)), Gate::Go { dropped: None });
    // No callback for 50 ms (an occluded window): commit anyway, dropping
    // the old callback for the new commit's, so 20 commits a second at most.
    p.requested(2, ms(20));
    assert_eq!(p.gate(ms(20) + FRAME_TIMEOUT - std::time::Duration::from_nanos(1)), Gate::Wait);
    assert_eq!(p.gate(ms(20) + FRAME_TIMEOUT), Gate::Go { dropped: Some(2) });
    p.requested(3, ms(70));
    assert_eq!(p.gate(ms(71)), Gate::Wait, "the clock starts again at each commit");
    // A clock that went back never commits early nor waits forever.
    assert_eq!(p.gate(t), Gate::Wait);
    // Cancelled (hidden, reset, held, destroyed): the key goes to the
    // caller and nothing is pending.
    assert_eq!(p.cancel(), Some(3));
    assert_eq!(p.cancel(), None);
    assert_eq!(p.gate(ms(71)), Gate::Go { dropped: None });
    assert!(!p.done(3), "a cancelled callback's done is not this window's");
}

// The presenter over a recording wire (plan §10.1's wire-order tests).

mod wire {
    use std::ffi::c_void;
    use std::os::fd::BorrowedFd;
    use std::ptr::NonNull;
    use std::time::{Duration, Instant};

    use super::super::copy::Source;
    use super::super::{Damage, Frame, Presented, Presenter, Surface, Wire};
    use super::frame;

    /// Records each request as a line; releases and failures come from the
    /// test.
    #[derive(Debug, Default)]
    struct Fake {
        log: Vec<String>,
        version: u32,
        objects: u32,
        releases: Vec<u64>,
        /// Frame callbacks done.
        dones: Vec<u64>,
        fail: Option<String>,
        reads_once: bool,
    }

    impl Fake {
        fn new(version: u32) -> Fake {
            Fake { version, ..Fake::default() }
        }

        fn object(&mut self) -> u32 {
            self.objects += 1;
            self.objects
        }
    }

    impl Wire for Fake {
        type Surface = usize;
        type Pool = u32;
        /// The object and its key.
        type Buffer = (u32, u64);
        /// Its key.
        type Callback = u64;

        unsafe fn surface(&mut self, ptr: NonNull<c_void>) -> Result<usize, String> {
            self.log.push(format!("wrap surface {}", ptr.as_ptr() as usize));
            Ok(ptr.as_ptr() as usize)
        }

        fn version(&self, _: &usize) -> u32 {
            self.version
        }

        fn pool(&mut self, fd: BorrowedFd<'_>, size: i32) -> u32 {
            let seals = rustix::fs::fcntl_get_seals(fd).expect("a memfd");
            assert!(seals.contains(rustix::fs::SealFlags::SHRINK), "sealed against shrinking");
            assert!(rustix::fs::fstat(fd).unwrap().st_size >= i64::from(size));
            let n = self.object();
            self.log.push(format!("pool {n} of {size}"));
            n
        }

        fn buffer(&mut self, pool: &u32, width: i32, height: i32, alpha: bool, key: u64) -> (u32, u64) {
            let n = self.object();
            let format = if alpha { "argb" } else { "xrgb" };
            self.log.push(format!("buffer {n} on pool {pool} {width}x{height} {format}"));
            (n, key)
        }

        fn destroy_buffer(&mut self, b: (u32, u64)) {
            self.log.push(format!("destroy buffer {}", b.0));
        }

        fn destroy_pool(&mut self, p: u32) {
            self.log.push(format!("destroy pool {p}"));
        }

        fn frame(&mut self, _: &usize, key: u64) -> u64 {
            self.log.push("frame".into());
            key
        }

        fn drop_callback(&mut self, _: u64) {
            self.log.push("drop callback".into());
        }

        fn reads_once(&self) -> bool {
            self.reads_once
        }

        fn commit(&mut self, s: &usize, b: &(u32, u64), damage: Damage) {
            let d = match damage {
                Damage::Buffer(r) => format!("damage_buffer {},{} {}x{}", r.x0, r.y0, r.x1 - r.x0, r.y1 - r.y0),
                Damage::Everything => "damage everything".into(),
            };
            self.log.push(format!("commit surface {s} buffer {} {d}", b.0));
        }

        fn flush(&mut self) -> Result<(), String> {
            Ok(())
        }

        fn dispatch(&mut self, released: &mut Vec<u64>, done: &mut Vec<u64>) -> Result<(), String> {
            if let Some(e) = self.fail.take() {
                return Err(e);
            }
            released.append(&mut self.releases);
            done.append(&mut self.dones);
            Ok(())
        }

        fn close(&mut self) {
            self.log.push("release wl_shm".into());
        }
    }

    const SURFACE: usize = 0x1000;

    fn surface(width: i32, height: i32, transparent: bool) -> Surface {
        Surface { ptr: NonNull::new(std::ptr::without_provenance_mut(SURFACE)).unwrap(), width, height, transparent }
    }

    /// A present after the compositor drew window 7's last commit.
    fn present(p: &mut Presenter<Fake>, s: Surface, pixels: &[u8], w: u32, h: u32, dirty: [i32; 4]) -> Presented {
        drawn(p);
        present_at(p, Instant::now(), s, pixels, w, h, dirty)
    }

    /// A present at `now`, its frame callbacks as they are.
    fn present_at(
        p: &mut Presenter<Fake>,
        now: Instant,
        s: Surface,
        pixels: &[u8],
        w: u32,
        h: u32,
        dirty: [i32; 4],
    ) -> Presented {
        let f = Frame { source: Source { pixels, width: w, height: h }, dirty, fit: false, alpha: false };
        // SAFETY: the fake wire never reaches the pointer.
        unsafe { p.present(7, || Ok(Fake::new(4)), s, f, now) }.expect("presented")
    }

    /// The compositor drew window 7: its pending frame callback is done.
    fn drawn(p: &mut Presenter<Fake>) {
        if let Some(key) = p.windows.get(&7).and_then(|w| w.callback) {
            p.wire.as_mut().unwrap().dones.push(key);
            p.dispatch().unwrap();
        }
    }

    /// The requests since the last call.
    fn log(p: &mut Presenter<Fake>) -> Vec<String> {
        std::mem::take(&mut p.wire.as_mut().unwrap().log)
    }

    fn release(p: &mut Presenter<Fake>, buffer: u32) {
        let w = &p.windows[&7];
        let key = w.slots.iter().find(|s| s.buffer.0 == buffer).expect("a slot").buffer.1;
        p.wire.as_mut().unwrap().releases.push(key);
        p.dispatch().unwrap();
    }

    fn shown(p: &mut Presenter<Fake>, slot: usize) -> Vec<u8> {
        let s = &mut p.windows.get_mut(&7).unwrap().slots[slot];
        let len = (s.plan.width * s.plan.height * 4) as usize;
        s.pixels.bytes()[..len].to_vec()
    }

    #[test]
    fn a_present_is_attach_damage_commit_and_slots_follow_releases() {
        let mut p = Presenter::<Fake>::default();
        let mut f = frame(4, 2, 1);
        let full = [0, 0, 4, 2];
        assert_eq!(present(&mut p, surface(4, 2, false), &f, 4, 2, full), Presented::Shown);
        assert_eq!(
            log(&mut p),
            [
                "wrap surface 4096",
                "pool 1 of 48",
                "buffer 2 on pool 1 4x2 xrgb",
                "frame",
                "commit surface 4096 buffer 2 damage_buffer 0,0 4x2"
            ]
        );
        assert_eq!(shown(&mut p, 0), f);
        // Buffer 2 is the compositor's: a second slot, damage only the change.
        f[0..4].copy_from_slice(&[1, 2, 3, 4]);
        assert_eq!(present(&mut p, surface(4, 2, false), &f, 4, 2, [0, 0, 1, 1]), Presented::Shown);
        assert_eq!(
            log(&mut p),
            [
                "pool 3 of 48",
                "buffer 4 on pool 3 4x2 xrgb",
                "frame",
                "commit surface 4096 buffer 4 damage_buffer 0,0 1x1"
            ]
        );
        assert_eq!(shown(&mut p, 1), f, "a new slot gets the whole frame");
        // Buffer 2 released: reused, with what it lacked and the change.
        release(&mut p, 2);
        f[28..32].copy_from_slice(&[9, 9, 9, 9]);
        assert_eq!(present(&mut p, surface(4, 2, false), &f, 4, 2, [3, 1, 4, 2]), Presented::Shown);
        assert_eq!(log(&mut p), ["frame", "commit surface 4096 buffer 2 damage_buffer 3,1 1x1"]);
        assert_eq!(shown(&mut p, 0), f);
        // A third slot, then every slot busy: the present waits.
        assert_eq!(present(&mut p, surface(4, 2, false), &f, 4, 2, full), Presented::Shown);
        assert_eq!(log(&mut p).len(), 4, "pool, buffer, frame, commit");
        assert_eq!(present(&mut p, surface(4, 2, false), &f, 4, 2, full), Presented::Deferred);
        assert!(log(&mut p).is_empty(), "nothing sent for a deferred present");
        // An empty change sends nothing.
        release(&mut p, 4);
        assert_eq!(present(&mut p, surface(4, 2, false), &f, 4, 2, [1, 1, 1, 1]), Presented::Skipped);
        assert!(log(&mut p).is_empty());
    }

    #[test]
    fn nothing_is_committed_while_vulkan_holds_the_window() {
        let mut p = Presenter::<Fake>::default();
        let f = frame(4, 2, 2);
        present(&mut p, surface(4, 2, false), &f, 4, 2, [0, 0, 4, 2]);
        present(&mut p, surface(4, 2, false), &f, 4, 2, [0, 0, 4, 2]);
        release(&mut p, 2);
        log(&mut p);
        // Buffer 2 free, buffer 4 on screen; its frame callback is dropped:
        // the driver's commits may draw it or not (D1034).
        p.suspend(7);
        assert_eq!(log(&mut p), ["drop callback", "destroy buffer 2", "destroy pool 1"]);
        assert_eq!(present(&mut p, surface(4, 2, false), &f, 4, 2, [0, 0, 4, 2]), Presented::Skipped);
        assert!(log(&mut p).is_empty(), "no commit while held");
        // Back to GDI with buffer 4 never released (explicit sync): it goes,
        // and the next commit is whole even for a small change.
        p.resume(7);
        assert_eq!(log(&mut p), ["destroy buffer 4", "destroy pool 3"]);
        assert_eq!(present(&mut p, surface(4, 2, false), &f, 4, 2, [0, 0, 1, 1]), Presented::Shown);
        let l = log(&mut p);
        assert_eq!(l.last().unwrap(), "commit surface 4096 buffer 6 damage_buffer 0,0 4x2");
        // A retired slot released while held goes at its release.
        p.suspend(7);
        assert_eq!(log(&mut p), ["drop callback"], "the busy slot waits");
        release(&mut p, 6);
        assert_eq!(log(&mut p), ["destroy buffer 6", "destroy pool 5"]);
    }

    #[test]
    fn full_damage_after_a_reset_a_resize_and_on_old_surfaces() {
        let mut p = Presenter::<Fake>::default();
        let f = frame(4, 2, 3);
        present(&mut p, surface(4, 2, false), &f, 4, 2, [0, 0, 4, 2]);
        release(&mut p, 2);
        log(&mut p);
        p.reset(7);
        present(&mut p, surface(4, 2, false), &f, 4, 2, [0, 0, 1, 1]);
        assert_eq!(log(&mut p), ["drop callback", "frame", "commit surface 4096 buffer 2 damage_buffer 0,0 4x2"]);
        release(&mut p, 2);
        // Smaller: a new buffer on the same pool, whole damage.
        present(&mut p, surface(3, 2, false), &f, 4, 2, [0, 0, 1, 1]);
        assert_eq!(
            log(&mut p),
            [
                "buffer 3 on pool 1 3x2 xrgb",
                "destroy buffer 2",
                "frame",
                "commit surface 4096 buffer 3 damage_buffer 0,0 3x2"
            ]
        );
        release(&mut p, 3);
        // Larger than the pool: the slot goes, a new one is made.
        present(&mut p, surface(8, 8, false), &f, 4, 2, [0, 0, 1, 1]);
        assert_eq!(
            log(&mut p),
            [
                "destroy buffer 3",
                "destroy pool 1",
                "pool 4 of 384",
                "buffer 5 on pool 4 8x8 xrgb",
                "frame",
                "commit surface 4096 buffer 5 damage_buffer 0,0 8x8"
            ]
        );
        // A version 3 surface has no damage_buffer.
        let mut p = Presenter::<Fake>::default();
        let s = surface(4, 2, false);
        let fr =
            Frame { source: Source { pixels: &f, width: 4, height: 2 }, dirty: [0, 0, 1, 1], fit: false, alpha: false };
        // SAFETY: the fake wire never reaches the pointer.
        unsafe { p.present(7, || Ok(Fake::new(3)), s, fr, Instant::now()) }.unwrap();
        assert_eq!(log(&mut p).last().unwrap(), "commit surface 4096 buffer 2 damage everything");
    }

    /// gamescope: each frame has a buffer of its own, on the pool there is.
    #[test]
    fn a_compositor_that_reads_a_buffer_once_gets_a_new_one_per_frame() {
        let mut p = Presenter::<Fake>::default();
        let f = frame(4, 2, 3);
        present(&mut p, surface(4, 2, false), &f, 4, 2, [0, 0, 4, 2]);
        p.wire.as_mut().unwrap().reads_once = true;
        for old in 2..5 {
            release(&mut p, old);
            log(&mut p);
            present(&mut p, surface(4, 2, false), &f, 4, 2, [0, 0, 1, 1]);
            let new = old + 1;
            let want = [
                format!("buffer {new} on pool 1 4x2 xrgb"),
                format!("destroy buffer {old}"),
                "frame".into(),
                // What did not change is in the pool still.
                format!("commit surface 4096 buffer {new} damage_buffer 0,0 1x1"),
            ];
            assert_eq!(log(&mut p), want);
        }
        assert_eq!(p.windows[&7].slots.len(), 1);
    }

    #[test]
    fn transparent_windows_get_argb_and_opaque_frames_get_opaque_alpha() {
        let mut p = Presenter::<Fake>::default();
        let f: Vec<u8> = [0x10u8, 0x20, 0x30, 0x40].repeat(8);
        present(&mut p, surface(4, 2, true), &f, 4, 2, [0, 0, 4, 2]);
        assert_eq!(log(&mut p)[2], "buffer 2 on pool 1 4x2 argb");
        assert_eq!(shown(&mut p, 0), [0x10u8, 0x20, 0x30, 0xFF].repeat(8));
        // A frame with alpha (a layered window's) goes as it is.
        let fr =
            Frame { source: Source { pixels: &f, width: 4, height: 2 }, dirty: [0, 0, 4, 2], fit: false, alpha: true };
        drawn(&mut p);
        // SAFETY: the fake wire never reaches the pointer.
        unsafe { p.present(7, || unreachable!("open"), surface(4, 2, true), fr, Instant::now()) }.unwrap();
        assert_eq!(shown(&mut p, 1), f);
        // The window's format changing (it never does in SDL) starts over.
        release(&mut p, 2);
        release(&mut p, 4);
        log(&mut p);
        present(&mut p, surface(4, 2, false), &f, 4, 2, [0, 0, 4, 2]);
        let l = log(&mut p);
        assert_eq!(
            l[..5],
            ["destroy buffer 2", "destroy pool 1", "destroy buffer 4", "destroy pool 3", "wrap surface 4096"]
        );
        assert_eq!(l[6], "buffer 6 on pool 5 4x2 xrgb");
    }

    #[test]
    fn forget_and_teardown_destroy_buffers_before_pools_and_report_failures() {
        let mut p = Presenter::<Fake>::default();
        let f = frame(4, 2, 4);
        present(&mut p, surface(4, 2, false), &f, 4, 2, [0, 0, 4, 2]);
        present(&mut p, surface(4, 2, false), &f, 4, 2, [0, 0, 4, 2]);
        log(&mut p);
        // A size wl_shm cannot hold: reported once, then counted.
        let big = surface(40_000, 40_000, false);
        let fr =
            Frame { source: Source { pixels: &f, width: 4, height: 2 }, dirty: [0, 0, 4, 2], fit: false, alpha: false };
        // SAFETY: the fake wire never reaches the pointer.
        let first = unsafe { p.present(7, || unreachable!("open"), big, fr, Instant::now()) };
        assert!(first.unwrap_err().contains("40000x40000"));
        for _ in 0..3 {
            // SAFETY: as above.
            let r = unsafe { p.present(7, || unreachable!("open"), big, fr, Instant::now()) };
            assert_eq!(r, Ok(Presented::Skipped));
        }
        assert_eq!(p.forget(7).as_deref(), Some("wl_shm presenter: 3 later presents failed too"));
        assert_eq!(
            log(&mut p),
            ["drop callback", "destroy buffer 2", "destroy pool 1", "destroy buffer 4", "destroy pool 3"]
        );
        assert_eq!(p.forget(7), None, "counted once");
        // Teardown: the windows go, then wl_shm.
        present(&mut p, surface(4, 2, false), &f, 4, 2, [0, 0, 4, 2]);
        log(&mut p);
        assert!(p.teardown().is_empty());
        assert!(p.wire.is_none() && p.windows.is_empty());
    }

    #[test]
    fn a_wire_that_cannot_open_or_breaks_fails_visibly_once_per_window() {
        let mut p = Presenter::<Fake>::default();
        let f = frame(4, 2, 5);
        let fr =
            Frame { source: Source { pixels: &f, width: 4, height: 2 }, dirty: [0, 0, 4, 2], fit: false, alpha: false };
        let s = surface(4, 2, false);
        // SAFETY: the fake wire never reaches the pointer.
        let r = unsafe { p.present(7, || Err("no wl_shm".into()), s, fr, Instant::now()) };
        assert_eq!(r, Err("no wl_shm".into()));
        // SAFETY: as above; opened only once.
        assert_eq!(unsafe { p.present(7, || unreachable!("open"), s, fr, Instant::now()) }, Ok(Presented::Skipped));
        // SAFETY: as above.
        assert_eq!(unsafe { p.present(8, || unreachable!("open"), s, fr, Instant::now()) }, Err("no wl_shm".into()));
        assert_eq!(p.teardown(), [(7, "wl_shm presenter: 1 later presents failed too".to_string())]);
        // After a teardown the next present opens again; a broken
        // connection is reported by the dispatch and each window once.
        present(&mut p, s, &f, 4, 2, [0, 0, 4, 2]);
        p.wire.as_mut().unwrap().fail = Some("protocol error".into());
        assert_eq!(p.dispatch(), Err("protocol error".into()));
        // SAFETY: as above.
        let r = unsafe { p.present(7, || unreachable!("open"), s, fr, Instant::now()) };
        assert_eq!(r, Err("protocol error".into()));
        assert_eq!(p.dispatch(), Ok(()), "reported once");
    }

    #[test]
    fn hiding_keeps_one_free_slot() {
        let mut p = Presenter::<Fake>::default();
        let f = frame(4, 2, 6);
        for _ in 0..3 {
            present(&mut p, surface(4, 2, false), &f, 4, 2, [0, 0, 4, 2]);
        }
        release(&mut p, 2);
        release(&mut p, 4);
        log(&mut p);
        p.hide(7);
        // Both free slots lack the last (whole) present: the first stays.
        assert_eq!(log(&mut p), ["drop callback", "destroy buffer 4", "destroy pool 3"]);
        assert_eq!(p.windows[&7].slots.len(), 2, "the free one and the one on screen");
    }

    /// D1034: one commit per compositor frame; between frame callbacks a
    /// present is deferred and sends nothing; without a callback for SDL's
    /// 50 ms the present goes anyway, dropping the old callback.
    #[test]
    fn commits_follow_frame_callbacks_with_sdls_timeout() {
        let mut p = Presenter::<Fake>::default();
        let f = frame(4, 2, 7);
        let s = surface(4, 2, false);
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        assert_eq!(present_at(&mut p, t, s, &f, 4, 2, [0, 0, 4, 2]), Presented::Shown);
        let l = log(&mut p);
        assert_eq!(l[l.len() - 2..], ["frame", "commit surface 4096 buffer 2 damage_buffer 0,0 4x2"], "frame first");
        // A free buffer, but the compositor has not drawn the last commit.
        assert!(p.waiting(7, ms(5)) && !p.waiting(8, ms(5)), "only window 7 waits");
        assert_eq!(present_at(&mut p, ms(5), s, &f, 4, 2, [0, 0, 1, 1]), Presented::Deferred);
        assert!(log(&mut p).is_empty(), "nothing sent while waiting");
        // A done for another (dropped) callback changes nothing.
        p.wire.as_mut().unwrap().dones.push(999);
        p.dispatch().unwrap();
        assert_eq!(present_at(&mut p, ms(6), s, &f, 4, 2, [0, 0, 1, 1]), Presented::Deferred);
        // Drawn: the next present goes, with a new callback.
        drawn(&mut p);
        assert!(!p.waiting(7, ms(16)));
        assert!(p.windows[&7].callback.is_none(), "the done callback's handle is let go");
        assert_eq!(present_at(&mut p, ms(16), s, &f, 4, 2, [0, 0, 1, 1]), Presented::Shown);
        assert_eq!(log(&mut p)[2..], ["frame", "commit surface 4096 buffer 4 damage_buffer 0,0 1x1"]);
        // No callback (an occluded window): 50 ms later the present goes,
        // the old callback dropped for the new one.
        assert_eq!(present_at(&mut p, ms(65), s, &f, 4, 2, [0, 0, 1, 1]), Presented::Deferred);
        assert!(p.waiting(7, ms(65)) && !p.waiting(7, ms(66)));
        assert_eq!(present_at(&mut p, ms(66), s, &f, 4, 2, [0, 0, 1, 1]), Presented::Shown);
        let l = log(&mut p);
        assert_eq!(l[0], "drop callback");
        assert_eq!(l[l.len() - 2..], ["frame", "commit surface 4096 buffer 6 damage_buffer 0,0 1x1"]);
        // A deferred present that has no buffer either stays deferred.
        assert_eq!(present_at(&mut p, ms(67), s, &f, 4, 2, [0, 0, 1, 1]), Presented::Deferred);
        drawn(&mut p);
        assert_eq!(present_at(&mut p, ms(68), s, &f, 4, 2, [0, 0, 1, 1]), Presented::Deferred, "three busy");
        assert!(log(&mut p).is_empty());
    }

    /// D1034: a pending frame callback that may never come is dropped when
    /// the window is hidden, reset (shown, exposed, resized), given to
    /// Vulkan or destroyed, and at teardown; the next present after each
    /// goes at once.
    #[test]
    fn hide_reset_hold_and_destroy_drop_the_pending_callback() {
        let mut p = Presenter::<Fake>::default();
        let f = frame(4, 2, 8);
        let s = surface(4, 2, false);
        let t = Instant::now();
        let go = |p: &mut Presenter<Fake>, at| present_at(p, at, s, &f, 4, 2, [0, 0, 4, 2]);
        let release_all = |p: &mut Presenter<Fake>| {
            let keys: Vec<u64> = p.windows[&7].slots.iter().map(|s| s.buffer.1).collect();
            p.wire.as_mut().unwrap().releases.extend(keys);
            p.dispatch().unwrap();
        };
        assert_eq!(go(&mut p, t), Presented::Shown);
        // Hidden, then shown: no wait for the unmapped surface's callback.
        assert!(p.waiting(7, t));
        p.hide(7);
        assert!(!p.waiting(7, t));
        assert_eq!(log(&mut p).iter().filter(|l| *l == "drop callback").count(), 1);
        release_all(&mut p);
        assert_eq!(go(&mut p, t), Presented::Shown);
        // Reset (SDL's show, expose, a new pixel size).
        p.reset(7);
        release_all(&mut p);
        assert_eq!(go(&mut p, t), Presented::Shown);
        assert_eq!(log(&mut p).iter().filter(|l| *l == "drop callback").count(), 1);
        // Held by Vulkan and given back: the first GDI commit goes at once.
        p.suspend(7);
        assert!(!p.waiting(7, t), "held: presents are skipped, not deferred");
        assert_eq!(log(&mut p)[0], "drop callback");
        assert_eq!(go(&mut p, t), Presented::Skipped, "held");
        p.resume(7);
        assert!(!log(&mut p).contains(&"drop callback".to_string()), "dropped once");
        assert_eq!(go(&mut p, t), Presented::Shown);
        // Destroyed: the callback goes before the buffers.
        assert_eq!(p.forget(7), None);
        assert_eq!(log(&mut p).iter().rev().find(|l| !l.starts_with("destroy")).unwrap(), "drop callback");
        // Teardown forgets each window (as above) before wl_shm goes.
        assert_eq!(go(&mut p, t), Presented::Shown);
        assert!(p.windows[&7].callback.is_some());
        assert!(p.teardown().is_empty());
        assert!(p.wire.is_none() && p.windows.is_empty());
    }
}
