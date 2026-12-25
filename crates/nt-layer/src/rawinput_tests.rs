//! Raw input against native runs r1 to r3 of `m9_mouse_probe`
//! (`docs/m9-evidence/task28-mouse-probe-r*-windows`); line names in
//! comments.
use super::*;
use crate::messages::{Filter, Message, Next, Queues, qs};
use crate::sync::Engine;

const A: u64 = 0x10;
const O: u64 = 0x20;

/// Window A belongs to thread 1, O to thread 2; anything else is no
/// window.
fn window_tid(h: u64) -> Option<u32> {
    match h {
        A => Some(1),
        O => Some(2),
        _ => None,
    }
}

fn reg(raw: &mut RawInput, page: u16, usage: u16, flags: u32, hwnd: u64) -> Result<(), u32> {
    raw.register(&[(page, usage, flags, hwnd)], &window_tid).map(|_| ())
}

#[test]
fn registration_follows_run_r1() {
    let mut r = RawInput::default();
    assert_eq!(r.registered(), []);
    // reg-mouse, reg-mouse-again-hwnd: one entry per pair, replaced.
    assert_eq!(reg(&mut r, 1, 2, 0, 0), Ok(()));
    assert_eq!(reg(&mut r, 1, 2, 0, A), Ok(()));
    assert_eq!(r.registered(), [(1, 2, 0, A)]);
    // The 87s.
    for (page, usage, flags, hwnd) in [
        (1, 2, RIDEV_REMOVE, A),      // reg-remove-with-hwnd
        (1, 2, RIDEV_INPUTSINK, 0),   // reg-inputsink-no-hwnd
        (1, 2, RIDEV_EXINPUTSINK, 0), // EXINPUTSINK needs a window too
        (0, 2, 0, 0),                 // reg-page0
        (1, 0, 0, 0),                 // reg-usage0
        (1, 2, RIDEV_PAGEONLY, 0),    // reg-pageonly-usage
        (1, 5, RIDEV_EXCLUDE, A),     // reg-exclude-hwnd
        (1, 2, 0, 0x1234),            // reg-bad-hwnd
    ] {
        assert_eq!(reg(&mut r, page, usage, flags, hwnd), Err(87), "{page}/{usage}/{flags:#x}/{hwnd:#x}");
    }
    // The 1004s.
    for (page, usage, flags, hwnd) in [
        (1, 2, RIDEV_CAPTUREMOUSE, A),                  // reg-capturemouse-alone
        (1, 2, RIDEV_CAPTUREMOUSE | RIDEV_NOLEGACY, 0), // reg-capturemouse-nolegacy-no-hwnd
        (1, 2, RIDEV_CAPTUREMOUSE, 0),                  // reg-nohotkeys-mouse
        (1, 2, RIDEV_APPKEYS, 0),                       // reg-appkeys-mouse
        (1, 6, RIDEV_APPKEYS, 0),                       // reg-appkeys-keyboard-alone
        (1, 2, 0x2, 0),                                 // reg-unknown-flag
        (1, 2, 0x8000_0000, 0),                         // reg-unknown-flag-high
    ] {
        assert_eq!(reg(&mut r, page, usage, flags, hwnd), Err(1004), "{page}/{usage}/{flags:#x}/{hwnd:#x}");
    }
    // Accepted.
    for (page, usage, flags, hwnd) in [
        (1, 2, RIDEV_INPUTSINK, A),
        (1, 2, RIDEV_EXINPUTSINK, A),
        (1, 2, RIDEV_INPUTSINK | RIDEV_EXINPUTSINK, A),
        (1, 2, RIDEV_CAPTUREMOUSE | RIDEV_NOLEGACY, A),
        (1, 2, RIDEV_NOLEGACY, 0),
        (1, 6, RIDEV_APPKEYS | RIDEV_NOLEGACY, 0),
        (1, 6, RIDEV_CAPTUREMOUSE | RIDEV_NOLEGACY, A),
        (1, 6, 0, 0),
        (1, 0, RIDEV_PAGEONLY, 0),
        (1, 4, RIDEV_EXCLUDE, 0),
        (1, 5, RIDEV_INPUTSINK | RIDEV_DEVNOTIFY, A),
        (1, 4, RIDEV_INPUTSINK | RIDEV_DEVNOTIFY, A),
        (0xFF00, 1, 0, 0),
    ] {
        assert_eq!(reg(&mut r, page, usage, flags, hwnd), Ok(()), "{page}/{usage}/{flags:#x}/{hwnd:#x}");
    }
    // reg-list-many: sorted, without DEVNOTIFY.
    let many = [(1, 0, 0x20, 0), (1, 2, 0x30, 0), (1, 4, 0x100, A), (1, 5, 0x100, A), (1, 6, 0, 0), (0xFF00, 1, 0, 0)];
    assert_eq!(r.registered(), many);
    // reg-other-thread-hwnd, then the thread ends.
    assert_eq!(reg(&mut r, 1, 2, 0, O), Ok(()));
    assert_eq!(r.registered()[1], (1, 2, 0, O));
    r.end_thread(2);
    let gone = [(1, 0, 0x20, 0), (1, 4, 0x100, A), (1, 5, 0x100, A), (1, 6, 0, 0), (0xFF00, 1, 0, 0)];
    assert_eq!(r.registered(), gone);
    // reg-two-one-bad: nothing changes.
    assert_eq!(r.register(&[(1, 2, 0, 0), (1, 6, RIDEV_REMOVE, A)], &window_tid), Err(87));
    assert_eq!(r.registered(), gone);
    // Removals, of a pair never registered too (reg-remove-never).
    assert_eq!(reg(&mut r, 1, 6, RIDEV_REMOVE, 0), Ok(()));
    assert_eq!(reg(&mut r, 1, 7, RIDEV_REMOVE, 0), Ok(()));
    assert_eq!(reg(&mut r, 1, 0, RIDEV_REMOVE | RIDEV_PAGEONLY, 0), Ok(()));
    assert_eq!(r.registered(), [(1, 4, 0x100, A), (1, 5, 0x100, A), (0xFF00, 1, 0, 0)]);
    // Ending a thread without registrations of its own keeps the rest.
    r.end_thread(1);
    assert_eq!(r.registered(), [(0xFF00, 1, 0, 0)]);
}

#[test]
fn the_registration_of_a_kind_and_its_notifications() {
    let mut r = RawInput::default();
    assert_eq!(r.for_kind(Kind::Mouse), None);
    reg(&mut r, 1, 0, RIDEV_PAGEONLY | RIDEV_DEVNOTIFY, 0).unwrap();
    // A page-only registration of page 1 takes both kinds.
    assert!(r.for_kind(Kind::Mouse).is_some() && r.for_kind(Kind::Keyboard).is_some());
    let added = r.register(&[(1, 2, RIDEV_EXCLUDE, 0)], &window_tid).unwrap();
    assert_eq!(RawInput::kinds_of(&added[0]), [Kind::Mouse]);
    // Excluded: the mouse is not taken any more, the keyboard still is.
    assert_eq!(r.for_kind(Kind::Mouse), None);
    assert!(r.for_kind(Kind::Keyboard).is_some_and(|x| x.devnotify()));
    reg(&mut r, 1, 2, RIDEV_NOLEGACY, A).unwrap();
    let m = r.for_kind(Kind::Mouse).unwrap();
    assert!(m.nolegacy() && !m.devnotify() && !m.background());
    assert_eq!(m.hwnd, A);
}

#[test]
fn a_mouse_without_legacy_messages_asks_for_relative_mode() {
    // D432's first case: a raw mouse with RIDEV_NOLEGACY or
    // RIDEV_CAPTUREMOUSE (which needs NOLEGACY, r1 `reg-capturemouse-*`).
    let mut r = RawInput::default();
    assert!(!r.captures_mouse());
    reg(&mut r, 1, 2, 0, 0).unwrap();
    reg(&mut r, 1, 6, RIDEV_NOLEGACY, 0).unwrap();
    assert!(!r.captures_mouse(), "legacy mouse messages, a keyboard without them");
    reg(&mut r, 1, 2, RIDEV_NOLEGACY, 0).unwrap();
    assert!(r.captures_mouse());
    reg(&mut r, 1, 2, RIDEV_NOLEGACY | RIDEV_CAPTUREMOUSE, A).unwrap();
    assert!(r.captures_mouse());
    // A page-only registration is no NOLEGACY (one mode field).
    reg(&mut r, 1, 2, RIDEV_REMOVE, 0).unwrap();
    assert!(!r.captures_mouse(), "the registration removed");
    reg(&mut r, 1, 0, RIDEV_PAGEONLY, 0).unwrap();
    assert!(!r.captures_mouse());
    // The registration goes with its window's thread.
    reg(&mut r, 1, 2, RIDEV_NOLEGACY | RIDEV_CAPTUREMOUSE, A).unwrap();
    r.end_thread(1);
    assert!(!r.captures_mouse());
}

#[test]
fn devices_answer_as_run_r1() {
    // ridi-name-chars-w: the size counts the terminating zero.
    for k in [Kind::Mouse, Kind::Keyboard] {
        assert!(k.name().starts_with(r"\\?\"));
        assert_eq!(Kind::of_handle(k.handle()), Some(k));
        assert_eq!(k.handle() >> 16, 2);
    }
    assert!(Kind::Mouse.name().ends_with("{378de44c-56ef-11d1-bc8c-00a0c91405dd}"));
    assert!(Kind::Keyboard.name().ends_with("{884b96c3-56ef-11d1-bc8c-00a0c91405dd}"));
    assert_eq!(Kind::of_handle(0x1234), None);
    let word = |b: &[u8], i: usize| u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap());
    let m = guest_mem::to_bytes(&Kind::Mouse.info());
    assert_eq!((0..6).map(|i| word(&m, i)).collect::<Vec<_>>(), [32, 0, 256, 5, 0, 1]);
    let k = guest_mem::to_bytes(&Kind::Keyboard.info());
    assert_eq!((0..8).map(|i| word(&k, i)).collect::<Vec<_>>(), [32, 1, 81, 0, 1, 12, 3, 101]);
}

#[test]
fn records_have_windows_layouts() {
    let m = Record {
        device: MOUSE_DEVICE,
        wparam: RIM_INPUT,
        data: Data::Mouse { flags: 0, buttons: button_flags(1, false), data: 0, x: -3, y: 7 },
        extra: 0x55,
    };
    let b = m.bytes();
    assert_eq!((m.size(), b.len()), (48, 48));
    assert_eq!(&b[0..8], &[0, 0, 0, 0, 48, 0, 0, 0]);
    assert_eq!(u64::from_le_bytes(b[8..16].try_into().unwrap()), MOUSE_DEVICE);
    assert_eq!(u16::from_le_bytes([b[28], b[29]]), 0x8, "the right button's up");
    assert_eq!(i32::from_le_bytes(b[36..40].try_into().unwrap()), -3);
    assert_eq!(i32::from_le_bytes(b[40..44].try_into().unwrap()), 7);
    // t-raw-move-rel's e0x55: the event's extra information.
    assert_eq!(u32::from_le_bytes(b[44..48].try_into().unwrap()), 0x55);
    // t-raw-buttons and t-raw-wheel's flags.
    let flags: Vec<u16> = (0..5).flat_map(|b| [button_flags(b, true), button_flags(b, false)]).collect();
    assert_eq!(flags, [0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x100, 0x200]);
    // t-raw-key-rctrl: mk 0x1d, f 0x2 and 0x3, vk 0x11; Pause's e1.
    let k = Record { device: KEYBOARD_DEVICE, wparam: 0, data: key_data(0xE01D, false, 0x11, 0x101), extra: 0 };
    let b = k.bytes();
    assert_eq!((k.size(), b.len()), (40, 40));
    assert_eq!(&b[0..8], &[1, 0, 0, 0, 40, 0, 0, 0]);
    assert_eq!(&b[24..36], &[0x1D, 0, 3, 0, 0, 0, 0x11, 0, 0x01, 0x01, 0, 0]);
    assert_eq!(
        key_data(0xE11D, true, 0x13, 0x100),
        Data::Keyboard { make: 0x1D, flags: RI_KEY_E1, vk: 0x13, message: 0x100 }
    );
    assert_eq!(key_data(0x1E, true, 0x41, 0x100), Data::Keyboard { make: 0x1E, flags: 0, vk: 0x41, message: 0x100 });
}

#[test]
fn motion_and_the_wheel_carry_their_fractions() {
    let mut r = RawInput::default();
    // 1.5 + 1.5 + -0.25: whole units now, the sum exact.
    assert_eq!(r.relative_motion(384, 0, 256), (1, 0));
    assert_eq!(r.relative_motion(384, -64, 256), (2, 0));
    assert_eq!(r.relative_motion(-64, -192, 256), (0, -1));
    // A tenth of a notch is 12; quarters add up to a notch.
    assert_eq!(r.wheel_units(false, 100), 12);
    assert_eq!((0..4).map(|_| r.wheel_units(true, 250)).sum::<i32>(), 120);
    // A high-resolution step (1/120 notch, 8 or 9 thousandths) is one unit
    // each time; 120 of them a notch.
    let steps: Vec<i32> = (0..120).map(|i| r.wheel_units(false, if i % 3 == 2 { 9 } else { 8 })).collect();
    assert!(steps.iter().all(|&u| u == 1), "{steps:?}");
    assert_eq!(r.wheel_units(false, -1000), -120);
    // The virtual screen's corners.
    assert_eq!(normalized(0, 0, 0, 0, 1024, 768), (0, 0));
    assert_eq!(normalized(1023, 767, 0, 0, 1024, 768), (65472, 65451));
    assert_eq!(normalized(512, 384, 0, 0, 1024, 768), (32768, 32768));
    assert_eq!(normalized(-10, 5000, 0, 0, 1024, 768), (0, 65535));
}

fn queues(engine: &Engine) -> Queues {
    let mut q = Queues::default();
    q.create(1, engine.ready_source());
    q.create(2, engine.ready_source());
    q
}

fn mouse(x: i32) -> Record {
    Record { device: MOUSE_DEVICE, wparam: 0, data: Data::Mouse { flags: 0, buttons: 0, data: 0, x, y: 0 }, extra: 0 }
}

fn raw(q: &mut Queues, tid: u32, x: i32) -> u64 {
    q.raw_input(tid, Message { hwnd: A, ..Message::default() }, mouse(x), 0).unwrap()
}

fn take(q: &mut Queues, tid: u32, remove: bool) -> Next {
    q.next(tid, Filter::default(), remove, u32::MAX, 0, &(), &|_| true)
}

#[test]
fn a_record_reads_from_its_removal_to_the_next_retrieval() {
    let engine = Engine::new();
    let mut q = queues(&engine);
    let h = raw(&mut q, 1, 2);
    assert_ne!(h, 0);
    assert!(h >> 31 == 0, "fits in 31 bits");
    // raw-status-after-move 0x4000400.
    assert_eq!(q.status(1, qs::RAWINPUT, 0, false), 0x400_0400);
    // life-noremove-read: a peek leaves it unreadable; the same handle.
    let Next::Input(m) = take(&mut q, 1, false) else { panic!("WM_INPUT") };
    assert_eq!((m.hwnd, m.message, m.wparam, m.lparam), (A, WM_INPUT, RIM_INPUT, h));
    assert_eq!(q.raw.read(1, h), None);
    assert_eq!(q.raw.queued(1, h), Some(mouse(2)));
    // life-after-remove: it reads, again and again; not for another
    // thread.
    let Next::Input(m) = take(&mut q, 1, true) else { panic!("WM_INPUT") };
    assert_eq!(m.lparam, h);
    assert_eq!(q.raw.read(1, h), Some(mouse(2)));
    assert_eq!(q.raw.read(1, h), Some(mouse(2)));
    assert_eq!(q.raw.read(2, h), None);
    // A peek that finds nothing, or leaves a message, keeps it.
    assert_eq!(take(&mut q, 1, false), Next::Empty);
    q.post(1, Message { hwnd: A, message: 0x8002, ..Message::default() }, 0).unwrap();
    assert!(matches!(take(&mut q, 1, false), Next::Message(_)));
    assert_eq!(q.raw.read(1, h), Some(mouse(2)));
    // life-nodef-after-next-message: the next retrieval ends it.
    assert!(matches!(take(&mut q, 1, true), Next::Message(_)));
    assert_eq!(q.raw.read(1, h), None);
    assert_eq!(q.raw.live(), 0);
    // A stale handle stays stale when its slot is used again.
    let h2 = raw(&mut q, 1, 3);
    assert_ne!(h2, h);
    let Next::Input(_) = take(&mut q, 1, true) else { panic!("WM_INPUT") };
    assert_eq!(q.raw.read(1, h), None);
    assert_eq!(q.raw.read(1, h2), Some(mouse(3)));
    // The next WM_INPUT's removal ends the previous one too.
    let h3 = raw(&mut q, 1, 4);
    let Next::Input(_) = take(&mut q, 1, true) else { panic!("WM_INPUT") };
    assert_eq!((q.raw.read(1, h2), q.raw.read(1, h3)), (None, Some(mouse(4))));
    for bad in [0, 0x1234, u64::MAX, h3 | 1 << 40] {
        assert_eq!(q.raw.read(1, bad), None, "{bad:#x}");
    }
}

#[test]
fn raw_input_is_never_coalesced_and_comes_first() {
    let engine = Engine::new();
    let mut q = queues(&engine);
    let h1 = raw(&mut q, 1, 1);
    let h2 = raw(&mut q, 1, 2);
    q.input(1, Message { hwnd: A, message: 0x100, wparam: 0x41, lparam: 1, ..Message::default() }, 0).unwrap();
    let order: Vec<_> = std::iter::from_fn(|| match take(&mut q, 1, true) {
        Next::Input(m) => Some((m.message, m.lparam)),
        _ => None,
    })
    .collect();
    assert_eq!(order, [(WM_INPUT, h1), (WM_INPUT, h2), (0x100, 1)]);
    // A retrieval of other types leaves WM_INPUT for later.
    let h3 = raw(&mut q, 1, 3);
    assert_eq!(q.next(1, Filter::default(), true, qs::KEY, 0, &(), &|_| true), Next::Empty);
    let f = Filter { hwnd: 0, min: WM_INPUT, max: WM_INPUT };
    let Next::Input(m) = q.next(1, f, true, qs::RAWINPUT, 0, &(), &|_| true) else { panic!("WM_INPUT") };
    assert_eq!(m.lparam, h3);
}

#[test]
fn get_raw_input_buffer_takes_the_queued_records() {
    let engine = Engine::new();
    let mut q = queues(&engine);
    let hs: Vec<u64> = (1..=3).map(|x| raw(&mut q, 1, x)).collect();
    // One only peeked still counts as queued.
    let Next::Input(_) = take(&mut q, 1, false) else { panic!("WM_INPUT") };
    assert_eq!(q.raw_queued(2), []);
    let queued = q.raw_queued(1);
    assert_eq!(queued.iter().map(|(h, _)| *h).collect::<Vec<_>>(), hs);
    // The peek marked the queue seen: present, not new.
    assert_eq!(q.status(1, qs::RAWINPUT, 0, false), 0x400_0000);
    // rib-read: they go with their WM_INPUT messages.
    for (h, _) in queued {
        q.raw_taken(1, h);
    }
    // rib-status-after 0x400, rib-left-wm-input 0.
    assert_eq!(q.status(1, qs::RAWINPUT, 0, false), 0x400);
    assert_eq!(take(&mut q, 1, true), Next::Empty);
    assert_eq!(q.raw.live(), 0);
    for h in hs {
        assert_eq!(q.raw.read(1, h), None);
    }
}

#[test]
fn records_end_with_their_window_or_their_thread() {
    let engine = Engine::new();
    let mut q = queues(&engine);
    raw(&mut q, 1, 1);
    q.raw_input(2, Message { hwnd: O, ..Message::default() }, mouse(2), 0).unwrap();
    let h = raw(&mut q, 1, 3);
    q.remove_window(A);
    assert_eq!(q.raw.live(), 1);
    assert_eq!(q.raw.queued(1, h), None);
    q.end_thread(2, 0);
    assert_eq!(q.raw.live(), 0);
}
