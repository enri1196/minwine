//! Injected input through the queues, raw input, DirectInput and the
//! low-level hooks (D1208), against the injected events of Task 27's and
//! Task 28's Windows runs.
use super::*;
use nt_layer::CallCtx;
use nt_layer::hooks::wh;
use nt_layer::messages::{Filter, Next};
use nt_layer::rawinput::{RIDEV_NOLEGACY, WM_INPUT};
use nt_layer::sync::Engine;
use nt_layer::windows::{Class, Phase};
use platform::video::Command as Video;

const TID: u32 = 2;
const HOOKER: u32 = 3;

/// Two visible top-level windows of thread 2, 240 by 200, at (100, 50) and
/// (500, 400); the first is foreground with the focus and has the pointer
/// at (120, 80).
fn desktop() -> (Desktop, u64, u64, Engine) {
    let engine = Engine::new();
    let mut ui = Desktop::default();
    ui.display.known = true;
    ui.display.topology.update(&crate::geometry::stand_in());
    let ctx = CallCtx { pid: 1, tid: TID };
    ui.queues.create(TID, engine.ready_source());
    ui.queues.create(HOOKER, engine.ready_source());
    let class = Class {
        pid: 1,
        instance: 1,
        name: "inject".into(),
        proc: 1,
        style: 0,
        class_extra: Vec::new(),
        window_extra: 0,
        icon: 0,
        cursor: 0,
        brush: 0,
        menu: 0,
        small_icon: 0,
        live: 0,
        unicode: true,
        system: false,
    };
    let atom = ui.windows.register(class).unwrap();
    let mut make = |x: i32, y: i32| {
        let hwnd = ui.windows.reserve(atom, ctx, 0x1000_0000, 0, 0, 240, 200).unwrap();
        let w = ui.windows.get_mut(hwnd).unwrap();
        w.phase = Phase::Live;
        w.visible = true;
        w.geo.context = Some(display::dpi::Context::of(display::dpi::Awareness::Unaware, 96));
        w.geo.rect = display::Rect::new(x, y, x + 240, y + 200);
        w.geo.client = display::Rect::new(0, 0, 240, 200);
        w.geo.asked = (240, 200);
        hwnd
    };
    let (a, b) = (make(100, 50), make(500, 400));
    let Desktop { windows, input, .. } = &mut ui;
    let (_, p) = input.set_foreground(windows, a, true).unwrap();
    while input.next(p).is_some() {}
    let (_, p) = input.set_focus(windows, TID, a).unwrap();
    while input.next(p).is_some() {}
    ui.input.keyboard = true;
    (ui.mouse.x, ui.mouse.y, ui.mouse.over, ui.mouse.known) = (120, 80, a, true);
    (ui, a, b, engine)
}

fn key(vk: u32, scan: i32, flags: u32) -> InjectedInput {
    InjectedInput { extra: 0x55, kind: INPUT_KEYBOARD, flags, data: vk, x: scan, ..InjectedInput::default() }
}

fn mouse_input(flags: u32, x: i32, y: i32, data: u32) -> InjectedInput {
    InjectedInput { extra: 0x1234, kind: INPUT_MOUSE, flags, data, x, y, ..InjectedInput::default() }
}

fn inject(ui: &mut Desktop, inputs: &[InjectedInput]) -> Sent {
    let mut errors = Vec::new();
    let s = send(ui, inputs, 9, &mut errors);
    assert!(errors.iter().all(|e| e.starts_with("restriction ")), "{errors:?}");
    s
}

fn all(n: u64) -> Sent {
    Sent { count: n, error: 0, held: false }
}

const REFUSED: Sent = Sent { count: 0, error: ERROR_ACCESS_DENIED, held: false };

#[derive(Debug, PartialEq)]
enum Got {
    /// The device, the data, the extra information.
    Raw(u64, Data, u32),
    Key(u32, u64, u64, u64, u32),
    /// The kind, the window, the point, the extra information.
    Pointer(Kind, u64, (i32, i32), u64),
}

fn drain(ui: &mut Desktop) -> Vec<Got> {
    let mut out = Vec::new();
    loop {
        match ui.queues.next(TID, Filter::default(), true, u32::MAX, 9, &(), &|_| true) {
            Next::Input(m) if m.message == WM_INPUT => {
                let r = ui.queues.raw.read(TID, m.lparam).unwrap();
                out.push(Got::Raw(r.device, r.data, r.extra));
            }
            Next::Input(m) => out.push(Got::Key(m.message, m.wparam, m.lparam, m.extra, m.time)),
            Next::Pointer(m) => {
                let p = m.pointer.unwrap();
                out.push(Got::Pointer(p.kind, p.root, (p.x, p.y), m.extra));
                ui.queues.complete(TID, None, 9);
            }
            Next::Empty => return out,
            other => panic!("{other:?}"),
        }
    }
}

fn register(ui: &mut Desktop, usage: u16, flags: u32) {
    let Desktop { raw, windows, .. } = ui;
    raw.register(&[(1, usage, flags, 0)], &|h| windows.get(h).ok().map(|w| w.owner.tid)).unwrap();
}

#[test]
fn one_input_makes_its_events_in_order() {
    let acts = |i: InjectedInput| events(&i).into_iter().map(|e| e.act).collect::<Vec<_>>();
    let m = Move { x: 3, y: -4, absolute: false, desktop: false };
    let all_in_one = MOUSE_MOVE | 0x2 | 0x4 | MOUSE_WHEEL;
    assert_eq!(
        acts(mouse_input(all_in_one, 3, -4, -120i32 as u32)),
        [Act::Move(m), Act::Button(0, true), Act::Button(0, false), Act::Wheel(false, -120)]
    );
    assert_eq!(acts(mouse_input(MOUSE_XDOWN, 0, 0, 3)), [Act::Button(3, true), Act::Button(4, true)]);
    assert_eq!(acts(mouse_input(MOUSE_XUP, 0, 0, 2)), [Act::Button(4, false)]);
    assert_eq!(acts(mouse_input(0x10, 0, 0, 0)), [Act::Button(1, false)]);
    // Nothing named, nothing done.
    assert!(acts(mouse_input(0, 5, 5, 5)).is_empty());
    let unit = Act::Key(keys::Injected { key: InjectedCode::Unicode(0xD83D), down: false });
    assert_eq!(acts(key(0, 0xD83D, KEY_UNICODE | KEY_UP)), [unit]);
}

#[test]
fn keys_reach_the_focus_window_with_extra_information_and_time() {
    let (mut ui, _, _, _e) = desktop();
    let mut up = key(0x41, 0x1E, KEY_UP);
    up.time = 77;
    assert_eq!(inject(&mut ui, &[key(0x41, 0x1E, 0)]), all(1));
    assert!(ui.input.async_keys.down(0x41), "si-async-a-before-get 1");
    assert!(ui.input.pressed.remove(&0x41), "async-after-down 1 1");
    assert_eq!(ui.input.last_input, Some(9));
    assert_eq!(inject(&mut ui, &[up]), all(1));
    assert!(ui.input.pressed.is_empty(), "a release is no press");
    assert_eq!(
        drain(&mut ui),
        [Got::Key(0x100, 0x41, 0x1E_0001, 0x55, 9), Got::Key(0x101, 0x41, 0xC01E_0001, 0x55, 77)]
    );
    // Raw input first; an injected record names no device.
    register(&mut ui, 6, 0);
    assert_eq!(inject(&mut ui, &[key(0xA3, 0x1D, KEY_EXTENDED)]), all(1));
    assert_eq!(ui.input.pressed, [0xA3, 0x11].into());
    let data = Data::Keyboard { make: 0x1D, flags: raw::RI_KEY_E0, vk: 0x11, message: 0x100 };
    assert_eq!(drain(&mut ui), [Got::Raw(0, data, 0x55), Got::Key(0x100, 0x11, 0x11D_0001, 0x55, 9)]);
}

#[test]
fn keys_without_a_foreground_window_are_refused() {
    let (mut ui, _, _, _e) = desktop();
    let Desktop { windows, input, .. } = &mut ui;
    let p = input.native_lost(windows);
    while input.next(p).is_some() {}
    assert_eq!(ui.input.foreground_window(), 0);
    assert_eq!(inject(&mut ui, &[key(0x41, 0x1E, 0)]), REFUSED);
    assert!(!ui.input.async_keys.down(0x41));
}

#[test]
fn a_relative_move_warps_the_pointer_and_its_echo_is_dropped() {
    let (mut ui, a, _, _e) = desktop();
    register(&mut ui, 2, 0);
    // t-raw-move-rel: the motion as given, flags 0, the extra information.
    assert_eq!(inject(&mut ui, &[mouse_input(MOUSE_MOVE, 7, 0, 0)]), all(1));
    let data = Data::Mouse { flags: 0, buttons: 0, data: 0, x: 7, y: 0 };
    assert_eq!(drain(&mut ui), [Got::Raw(0, data, 0x1234), Got::Pointer(Kind::Move, a, (127, 80), 0x1234)]);
    let (x, y) = mouse::logical_of(&ui, a, 127, 80).unwrap();
    let (commands, _) = mouse::pointer_plan(&mut ui);
    assert_eq!(commands, [Video::Warp { id: a, x, y }]);
    assert!(mouse::pointer_plan(&mut ui).0.is_empty(), "sent once");
    // The compositor's motion to the same point is no second move; the next
    // one is the user's.
    let motion = WindowEvent::PointerMotion { id: a, x, y, dx: 0, dy: 0, relative: false, source: 0 };
    assert!(mouse::injected_echo(&mut ui, &motion, 20));
    assert!(!mouse::injected_echo(&mut ui, &motion, 20));
    // An echo that never comes stops counting.
    inject(&mut ui, &[mouse_input(MOUSE_MOVE, 0, 0, 0)]);
    assert!(!mouse::injected_echo(&mut ui, &motion, 200));
}

#[test]
fn absolute_moves_cover_the_primary_monitor() {
    let (mut ui, a, b, _e) = desktop();
    let (_, _, w, h) = primary(&ui).unwrap();
    let to = |v: i32, size: i32| (v * 0x1_0000 + size - 1) / size;
    register(&mut ui, 2, 0);
    let abs = MOUSE_MOVE | MOUSE_ABSOLUTE;
    assert_eq!(inject(&mut ui, &[mouse_input(abs, to(200, w), to(100, h), 0)]), all(1));
    let data = Data::Mouse { flags: 1, buttons: 0, data: 0, x: to(200, w), y: to(100, h) };
    assert_eq!(drain(&mut ui), [Got::Raw(0, data, 0x1234), Got::Pointer(Kind::Move, a, (200, 100), 0x1234)]);
    // Another window of the process sees the move; the pointer stays.
    mouse::pointer_plan(&mut ui);
    assert_eq!(inject(&mut ui, &[mouse_input(abs | MOUSE_VIRTUALDESK, to(600, w), to(500, h), 0)]), all(1));
    let got = drain(&mut ui);
    assert!(matches!(got[0], Got::Raw(0, Data::Mouse { flags: 3, .. }, _)), "{got:?}");
    assert_eq!(got[1], Got::Pointer(Kind::Move, b, (600, 500), 0x1234));
    assert!(mouse::pointer_plan(&mut ui).0.is_empty());
    // A click there is that window's too.
    assert_eq!(inject(&mut ui, &[mouse_input(0x2, 0, 0, 0)]), all(1));
    assert_eq!(drain(&mut ui)[1], Got::Pointer(Kind::Button(0, true), b, (600, 500), 0x1234));
    // Off the process's windows it would be another program's.
    assert_eq!(inject(&mut ui, &[mouse_input(abs, to(400, w), to(20, h), 0)]), REFUSED);
    assert_eq!((ui.mouse.x, ui.mouse.y), (600, 500));
}

#[test]
fn a_relative_move_stops_at_the_surface_but_raw_input_has_it_all() {
    let (mut ui, a, _, _e) = desktop();
    register(&mut ui, 2, 0);
    assert_eq!(inject(&mut ui, &[mouse_input(MOUSE_MOVE, -300, 5, 0)]), all(1));
    let data = Data::Mouse { flags: 0, buttons: 0, data: 0, x: -300, y: 5 };
    assert_eq!(drain(&mut ui), [Got::Raw(0, data, 0x1234), Got::Pointer(Kind::Move, a, (100, 85), 0x1234)]);
    // With the pointer over no window of the process there is none to move.
    (ui.mouse.over, ui.mouse.x, ui.mouse.y) = (0, 400, 20);
    assert_eq!(inject(&mut ui, &[mouse_input(MOUSE_MOVE, 1, 1, 0)]), REFUSED);
    assert_eq!(inject(&mut ui, &[mouse_input(0x2, 0, 0, 0)]), REFUSED);
    assert_eq!(ui.mouse.down, 0);
}

#[test]
fn buttons_and_the_wheel_act_at_the_cursor() {
    let (mut ui, a, _, _e) = desktop();
    let inputs = [mouse_input(0x2, 0, 0, 0), mouse_input(0x4, 0, 0, 0), mouse_input(MOUSE_WHEEL, 0, 0, -120i32 as u32)];
    assert_eq!(inject(&mut ui, &inputs), all(3));
    assert_eq!([(); 2].map(|()| ui.mouse.async_key(1)), [Some((false, true)), Some((false, false))]);
    assert_eq!(ui.mouse.async_key(0x41), None);
    let at = |k| Got::Pointer(k, a, (120, 80), 0x1234);
    assert_eq!(drain(&mut ui), [at(Kind::Button(0, true)), at(Kind::Button(0, false)), at(Kind::Wheel(false, -120))]);
    // RIDEV_NOLEGACY: the record alone, and the key state follows.
    register(&mut ui, 2, RIDEV_NOLEGACY);
    assert_eq!(inject(&mut ui, &inputs[..1]), all(1));
    let data = Data::Mouse { flags: 0, buttons: raw::button_flags(0, true), data: 0, x: 0, y: 0 };
    assert_eq!(drain(&mut ui), [Got::Raw(0, data, 0x1234)]);
    assert_eq!(ui.mouse.down, 1);
    assert!(ui.input.state(TID).keys.down(1));
}

/// A low-level hook of another thread sees the event first, with the
/// injected flag, and what follows waits for its answer (D442).
#[test]
fn a_low_level_hook_holds_injected_events() {
    let (mut ui, a, _, _e) = desktop();
    ui.hooks.install(wh::KEYBOARD_LL, 0x5000, 0, HOOKER, 0, false).unwrap();
    ui.hooks.install(wh::MOUSE_LL, 0x5000, 0, HOOKER, 0, false).unwrap();
    let next = |ui: &mut Desktop| {
        let n = ui.queues.next(HOOKER, Filter::default(), true, u32::MAX, 9, &(), &|_| true);
        let Next::Sent(id, e) = n else { panic!("no hook call: {n:?}") };
        (id, ui.hooks.low_level_event(e.wparam).unwrap())
    };
    let u32_at = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let held = Sent { count: 1, error: 0, held: true };
    // Two inputs: the call stops at the first.
    assert_eq!(inject(&mut ui, &[key(0x41, 0x1E, 0), key(0x41, 0x1E, KEY_UP)]), held);
    assert!(!ui.input.async_keys.down(0x41));
    let (id, l) = next(&mut ui);
    assert_eq!((l.id, l.message, l.len), (wh::KEYBOARD_LL, 0x100, 24));
    assert_eq!([0, 4, 8, 12, 16].map(|i| u32_at(&l.data, i)), [0x41, 0x1E, keys::LLKHF_INJECTED, 9, 0x55]);
    ui.queues.received(HOOKER, id, 0, 9);
    release_held(&mut ui, 9);
    assert_eq!(drain(&mut ui), [Got::Key(0x100, 0x41, 0x1E_0001, 0x55, 9)]);
    // A move the hook refuses goes nowhere; the point it saw is the
    // destination.
    assert_eq!(inject(&mut ui, &[mouse_input(MOUSE_MOVE, 5, 6, 0)]), held);
    let (id, l) = next(&mut ui);
    assert_eq!((l.id, l.message), (wh::MOUSE_LL, 0x200));
    assert_eq!([0, 4, 12, 16, 24].map(|i| u32_at(&l.data, i)), [125, 86, LLMHF_INJECTED, 9, 0x1234]);
    ui.queues.received(HOOKER, id, 1, 9);
    release_held(&mut ui, 9);
    assert!(drain(&mut ui).is_empty());
    assert_eq!((ui.mouse.x, ui.mouse.y, ui.mouse.over), (120, 80, a));
}

#[test]
fn blocked_input_is_left_out_and_injected_input_is_not() {
    // BlockInput (D1317): the user's moves, buttons and keys do nothing, the
    // blocking thread's SendInput does.
    let (mut ui, a, _b, _engine) = desktop();
    let step = |ui: &mut Desktop, x: i32| {
        let (x, y) = (x * platform::video::FIXED_ONE, 30 * platform::video::FIXED_ONE);
        let e = WindowEvent::PointerMotion { id: a, x, y, dx: 0, dy: 0, relative: false, source: 0 };
        let button = WindowEvent::PointerButton { id: a, button: 0, down: true, x, y, source: 0 };
        deliver_events(ui, vec![Event::Window(e), Event::Window(button)], 7, true);
    };
    assert!(ui.input.block(HOOKER, true));
    step(&mut ui, 40);
    assert_eq!((ui.mouse.x, ui.mouse.y, ui.mouse.down), (120, 80, 0));
    assert_eq!(ui.input.last_input, None);
    assert!(drain(&mut ui).is_empty());
    assert_eq!(inject(&mut ui, &[mouse_input(MOUSE_MOVE, 3, 4, 0)]), all(1));
    assert_eq!((ui.mouse.x, ui.mouse.y), (123, 84));
    assert_eq!(drain(&mut ui), [Got::Pointer(Kind::Move, a, (123, 84), 0x1234)]);
    assert!(ui.input.block(HOOKER, false));
    step(&mut ui, 40);
    assert_eq!((ui.mouse.x, ui.mouse.y, ui.mouse.down), (140, 80, 1));
    // Both moves are in the history (GetMouseMovePointsEx), newest first.
    let kept = ui.mouse.trail.up_to((140, 80), 0, 9, |x, y| (x, y)).unwrap();
    let kept: Vec<_> = kept.iter().map(|s| (s.x, s.y, s.time, s.extra)).collect();
    assert_eq!(kept, [(140, 80, 7, 0), (123, 84, 9, 0x1234)]);
}

const LLMHF_INJECTED: u32 = 1;
