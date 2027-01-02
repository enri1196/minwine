//! Raw input from SDL's events (D431) against native runs r1 to r3 of
//! `m9_mouse_probe`: WM_INPUT before the legacy message, the records'
//! forms, RIDEV_NOLEGACY and RIDEV_DEVNOTIFY.
use super::*;
use nt_layer::CallCtx;
use nt_layer::messages::{Filter, Next};
use nt_layer::rawinput::{GIDC_ARRIVAL, GIDC_REMOVAL, MOUSE_DEVICE, RIDEV_DEVNOTIFY, RIDEV_NOLEGACY};
use nt_layer::sync::Engine;
use nt_layer::windows::{Class, Phase};
use platform::video::WindowEvent;

const TID: u32 = 2;

/// A visible top-level window of thread 2 at (100, 50), 240 by 200,
/// SDL's logical size the same, foreground with the focus.
fn desktop() -> (Desktop, u64, Engine) {
    let engine = Engine::new();
    let mut ui = Desktop::default();
    ui.display.known = true;
    ui.display.topology.update(&crate::geometry::stand_in());
    let ctx = CallCtx { pid: 1, tid: TID };
    ui.queues.create(ctx.tid, engine.ready_source());
    let class = Class {
        pid: 1,
        instance: 1,
        name: "raw".into(),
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
    let hwnd = ui.windows.reserve(atom, ctx, 0x1000_0000, 0, 100, 50, 240).unwrap();
    {
        let w = ui.windows.get_mut(hwnd).unwrap();
        w.phase = Phase::Live;
        w.visible = true;
        w.geo.context = Some(display::dpi::Context::of(display::dpi::Awareness::Unaware, 96));
        w.geo.rect = display::Rect::new(100, 50, 340, 250);
        w.geo.client = display::Rect::new(0, 0, 240, 200);
        w.geo.asked = (240, 200);
    }
    (ui, hwnd, engine)
}

fn foreground(ui: &mut Desktop, hwnd: u64) {
    let Desktop { windows, input, .. } = ui;
    let (_, p) = input.set_foreground(windows, hwnd, true).unwrap();
    while input.next(p).is_some() {}
    let (_, p) = input.set_focus(windows, TID, hwnd).unwrap();
    while input.next(p).is_some() {}
}

fn register(ui: &mut Desktop, flags: u32, hwnd: u64) {
    let Desktop { raw, windows, .. } = ui;
    let added = raw.register(&[(1, 2, flags, hwnd)], &|h| windows.get(h).ok().map(|w| w.owner.tid)).unwrap();
    arrivals(ui, &added, 1);
}

fn fixed(v: f64) -> i32 {
    (v * f64::from(platform::video::FIXED_ONE)).round() as i32
}

fn motion(hwnd: u64, x: f64, dx: f64, relative: bool) -> WindowEvent {
    WindowEvent::PointerMotion { id: hwnd, x: fixed(x), y: fixed(30.0), dx: fixed(dx), dy: 0, relative, source: 0 }
}

/// The thread's queue in order: WM_INPUT's mouse data, or a pointer
/// record's kind (completed as dropped).
#[derive(Debug, PartialEq)]
enum Got {
    Raw(Data),
    Pointer(nt_layer::mouse::Kind),
    Message(u32, u64, u64),
}

fn drain(ui: &mut Desktop) -> Vec<Got> {
    let mut out = Vec::new();
    loop {
        match ui.queues.next(TID, Filter::default(), true, u32::MAX, 5, &(), &|_| true) {
            Next::Input(m) if m.message == raw::WM_INPUT => {
                let r = ui.queues.raw.read(TID, m.lparam).expect("readable after its removal");
                assert_eq!((r.device, r.wparam, m.wparam), (MOUSE_DEVICE, 0, 0));
                out.push(Got::Raw(r.data));
            }
            Next::Pointer(m) => {
                out.push(Got::Pointer(m.pointer.unwrap().kind));
                ui.queues.complete(TID, None, 5);
            }
            Next::Input(m) | Next::Message(m) => out.push(Got::Message(m.message, m.wparam, m.lparam)),
            Next::Empty => return out,
            other => panic!("{other:?}"),
        }
    }
}

fn event(ui: &mut Desktop, e: WindowEvent) {
    let mut errors = Vec::new();
    assert!(crate::mouse::pointer_event(ui, &e, 5, &mut errors));
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn raw_mouse_records_come_before_the_pointer_records() {
    use nt_layer::mouse::Kind as P;
    let (mut ui, hwnd, _e) = desktop();
    // Nothing registered: the legacy path alone.
    event(&mut ui, motion(hwnd, 20.0, 0.0, false));
    assert_eq!(drain(&mut ui), [Got::Pointer(P::Move)]);
    register(&mut ui, 0, hwnd);
    // Not foreground: no raw input (nothing in the background).
    event(&mut ui, motion(hwnd, 20.0, 0.0, false));
    assert_eq!(drain(&mut ui), [Got::Pointer(P::Move)]);
    foreground(&mut ui, hwnd);
    let _ = drain(&mut ui);
    // Outside relative mode: the absolute place on the virtual screen
    // (r1 `t-raw-abs`: f0x3); the cursor is at (120, 80).
    event(&mut ui, motion(hwnd, 20.0, 3.0, false));
    let v = ui.display.topology.virtual_screen(display::topology::View::Physical);
    let (x, y) = raw::normalized(120, 80, v.left, v.top, v.right - v.left, v.bottom - v.top);
    assert!(x > 0 && y > 0 && x < 65535 && y < 65535);
    let abs = |buttons: u16, data: u16| Got::Raw(Data::Mouse { flags: 3, buttons, data, x, y });
    assert_eq!(drain(&mut ui), [abs(0, 0), Got::Pointer(P::Move)]);
    // A click: t-raw-click's order, each record before its message.
    event(
        &mut ui,
        WindowEvent::PointerButton { id: hwnd, button: 0, down: true, x: fixed(20.0), y: fixed(30.0), source: 0 },
    );
    event(
        &mut ui,
        WindowEvent::PointerButton { id: hwnd, button: 0, down: false, x: fixed(20.0), y: fixed(30.0), source: 0 },
    );
    assert_eq!(
        drain(&mut ui),
        [abs(1, 0), Got::Pointer(P::Button(0, true)), abs(2, 0), Got::Pointer(P::Button(0, false))]
    );
    // The wheel: one record per event, never coalesced (t-raw-wheel).
    for wheel_y in [500, 500, -500] {
        event(&mut ui, WindowEvent::PointerWheel { id: hwnd, x: fixed(20.0), y: fixed(30.0), wheel_x: 0, wheel_y });
    }
    event(&mut ui, WindowEvent::PointerWheel { id: hwnd, x: fixed(20.0), y: fixed(30.0), wheel_x: 1000, wheel_y: 0 });
    assert_eq!(
        drain(&mut ui),
        [
            abs(0x400, 60),
            abs(0x400, 60),
            abs(0x400, -60i16 as u16),
            Got::Pointer(P::Wheel(false, 60)),
            abs(0x800, 120),
            Got::Pointer(P::Wheel(true, 120)),
        ]
    );
    // SDL relative mode: its deltas, fractions carried; a button then has
    // no motion.
    event(&mut ui, motion(hwnd, 20.0, 1.5, true));
    event(&mut ui, motion(hwnd, 20.0, 1.5, true));
    event(
        &mut ui,
        WindowEvent::PointerButton { id: hwnd, button: 1, down: true, x: fixed(20.0), y: fixed(30.0), source: 0 },
    );
    let rel = |buttons: u16, x: i32| Got::Raw(Data::Mouse { flags: 0, buttons, data: 0, x, y: 0 });
    assert_eq!(
        drain(&mut ui),
        [rel(0, 1), rel(0, 2), Got::Pointer(P::Move), rel(4, 0), Got::Pointer(P::Button(1, true))]
    );
}

#[test]
fn nolegacy_keeps_the_raw_records_and_the_key_state_only() {
    let (mut ui, hwnd, _e) = desktop();
    foreground(&mut ui, hwnd);
    let _ = drain(&mut ui);
    register(&mut ui, RIDEV_NOLEGACY, hwnd);
    // r1 `t-raw-nolegacy-click-move`: no WM_LBUTTONDOWN, no WM_MOUSEMOVE.
    event(&mut ui, motion(hwnd, 24.0, 0.0, false));
    event(
        &mut ui,
        WindowEvent::PointerButton { id: hwnd, button: 0, down: true, x: fixed(24.0), y: fixed(30.0), source: 0 },
    );
    let got = drain(&mut ui);
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(got.iter().all(|g| matches!(g, Got::Raw(_))));
    // The cursor, the asynchronous button and the thread's key state follow.
    assert_eq!((ui.mouse.x, ui.mouse.y, ui.mouse.down), (124, 80, 1));
    assert_eq!(ui.input.state(TID).keys.0[1] & 0x80, 0x80);
    event(
        &mut ui,
        WindowEvent::PointerButton { id: hwnd, button: 0, down: false, x: fixed(24.0), y: fixed(30.0), source: 0 },
    );
    let _ = drain(&mut ui);
    assert_eq!(ui.input.state(TID).keys.0[1] & 0x80, 0);
}

#[test]
fn devnotify_posts_arrivals_and_removals() {
    let (mut ui, hwnd, _e) = desktop();
    // r1 `t-raw-devnotify`: one arrival for the mouse at registration.
    register(&mut ui, RIDEV_DEVNOTIFY, hwnd);
    let change = |w: u64| Got::Message(raw::WM_INPUT_DEVICE_CHANGE, w, MOUSE_DEVICE);
    assert_eq!(drain(&mut ui), [change(GIDC_ARRIVAL)]);
    // SDL's device events: a removal, nothing for no change, an arrival.
    device_change(&mut ui, Kind::Mouse, false, 2);
    device_change(&mut ui, Kind::Mouse, false, 2);
    assert!(!ui.mouse.present);
    device_change(&mut ui, Kind::Mouse, true, 3);
    // The keyboard is not registered: no notification, but its presence.
    device_change(&mut ui, Kind::Keyboard, false, 3);
    assert!(!ui.raw.keyboard);
    assert_eq!(drain(&mut ui), [change(GIDC_REMOVAL), change(GIDC_ARRIVAL)]);
    assert_eq!(devices(&ui), [Kind::Mouse]);
    // Without the flag, nothing.
    register(&mut ui, 0, hwnd);
    device_change(&mut ui, Kind::Mouse, false, 4);
    assert_eq!(drain(&mut ui), []);
}
