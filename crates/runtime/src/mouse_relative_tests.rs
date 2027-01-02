//! Relative mode (D432, D428 item 3): when the foreground toplevel enters
//! and leaves SDL relative mode, the commands sent only on changes, and the
//! virtual cursor that SDL's deltas move.
use super::*;
use nt_layer::CallCtx;
use nt_layer::messages::{Filter, Next};
use nt_layer::rawinput::{Data, MOUSE_DEVICE, RIDEV_CAPTUREMOUSE, RIDEV_NOLEGACY, RIDEV_REMOVE, WM_INPUT};
use nt_layer::sync::Engine;
use nt_layer::windows::{Class, Phase};

const TID: u32 = 2;

/// A visible, unaware top-level window of thread 2 at (100, 50), its
/// client 240 by 200 at the window's origin (screen (100, 50, 340, 250)),
/// SDL's logical size the same; a second one at (500, 400). The first is
/// foreground with the focus, and the process holds the native focus.
fn desktop() -> (Desktop, u64, u64, Engine) {
    let engine = Engine::new();
    let mut ui = Desktop::default();
    ui.display.known = true;
    ui.display.topology.update(&crate::geometry::stand_in());
    let ctx = CallCtx { pid: 1, tid: TID };
    ui.queues.create(ctx.tid, engine.ready_source());
    let class = Class {
        pid: 1,
        instance: 1,
        name: "rel".into(),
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
    foreground(&mut ui, a);
    ui.input.keyboard = true;
    (ui, a, b, engine)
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
    raw.register(&[(1, 2, flags, hwnd)], &|h| windows.get(h).ok().map(|w| w.owner.tid)).unwrap();
}

fn fixed(v: f64) -> i32 {
    (v * f64::from(platform::video::FIXED_ONE)).round() as i32
}

fn event(ui: &mut Desktop, e: WindowEvent) {
    let mut errors = Vec::new();
    assert!(pointer_event(ui, &e, 5, &mut errors));
    assert!(errors.is_empty(), "{errors:?}");
}

/// SDL's relative motion: its own position frozen at (5, 5).
fn rel(hwnd: u64, dx: f64, dy: f64) -> WindowEvent {
    WindowEvent::PointerMotion {
        id: hwnd,
        x: fixed(5.0),
        y: fixed(5.0),
        dx: fixed(dx),
        dy: fixed(dy),
        relative: true,
        source: 0,
    }
}

/// A plan's relative-mode and warp commands (the confinement's aside).
fn commands(ui: &mut Desktop) -> Vec<Video> {
    pointer_plan(ui).0.into_iter().filter(|c| !matches!(c, Video::MouseRect { .. })).collect()
}

#[derive(Debug, PartialEq)]
enum Got {
    Raw(i32, i32),
    Move(i32, i32),
}

fn drain(ui: &mut Desktop) -> Vec<Got> {
    let mut out = Vec::new();
    loop {
        match ui.queues.next(TID, Filter::default(), true, u32::MAX, 5, &(), &|_| true) {
            Next::Input(m) if m.message == WM_INPUT => {
                let r = ui.queues.raw.read(TID, m.lparam).unwrap();
                assert_eq!(r.device, MOUSE_DEVICE);
                let Data::Mouse { flags, x, y, .. } = r.data else { panic!("a mouse record") };
                assert_eq!(flags, 0, "relative records");
                out.push(Got::Raw(x, y));
            }
            Next::Pointer(m) => {
                let p = m.pointer.unwrap();
                assert_eq!(p.kind, Kind::Move);
                out.push(Got::Move(p.x, p.y));
                ui.queues.complete(TID, None, 5);
            }
            Next::Empty => return out,
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn relative_mode_follows_d432s_conditions() {
    let (mut ui, a, b, _e) = desktop();
    assert_eq!(wanted_relative(&ui), None, "nothing asks for it");
    // A raw mouse with legacy messages: not relative mode.
    register(&mut ui, 0, 0);
    assert_eq!(wanted_relative(&ui), None);
    // RIDEV_NOLEGACY, then RIDEV_CAPTUREMOUSE.
    register(&mut ui, RIDEV_NOLEGACY, 0);
    assert_eq!(wanted_relative(&ui), Some(a));
    register(&mut ui, RIDEV_NOLEGACY | RIDEV_CAPTUREMOUSE, a);
    assert_eq!(wanted_relative(&ui), Some(a));
    // No native focus: off; the registration holds, so the focus coming
    // back turns it on again.
    ui.input.keyboard = false;
    assert_eq!(wanted_relative(&ui), None);
    ui.input.keyboard = true;
    assert_eq!(wanted_relative(&ui), Some(a));
    // The activation moves it to the new foreground toplevel.
    foreground(&mut ui, b);
    assert_eq!(wanted_relative(&ui), Some(b));
    foreground(&mut ui, a);
    // The registration removed.
    register(&mut ui, RIDEV_REMOVE, 0);
    assert_eq!(wanted_relative(&ui), None);

    // SDL2's pattern: a hidden cursor and a clip inside the client.
    ui.mouse.clip = Some((150, 100, 200, 150));
    assert_eq!(wanted_relative(&ui), None, "the cursor shows");
    ui.cursors.show(false);
    assert_eq!(wanted_relative(&ui), Some(a));
    // The whole client is inside; one pixel beyond it is not.
    ui.mouse.clip = Some((100, 50, 340, 250));
    assert_eq!(wanted_relative(&ui), Some(a));
    ui.mouse.clip = Some((100, 50, 341, 250));
    assert_eq!(wanted_relative(&ui), None, "a clip outside the client");
    ui.mouse.clip = Some((99, 60, 200, 150));
    assert_eq!(wanted_relative(&ui), None);
    // SDL2's 1x1 clip at the centre, and an empty one, are inside.
    ui.mouse.clip = Some((220, 150, 221, 151));
    assert_eq!(wanted_relative(&ui), Some(a));
    ui.mouse.clip = Some((220, 150, 220, 150));
    assert_eq!(wanted_relative(&ui), Some(a));
    // ClipCursor(NULL).
    ui.mouse.clip = None;
    assert_eq!(wanted_relative(&ui), None);
    ui.mouse.clip = Some((150, 100, 200, 150));
    // The cursor shown again; then SetCursor(NULL) hides it.
    ui.cursors.show(true);
    assert_eq!(wanted_relative(&ui), None);
    ui.cursors.set(0).unwrap();
    assert_eq!(wanted_relative(&ui), Some(a));
    // Another toplevel activated: the clip is not inside its client.
    foreground(&mut ui, b);
    assert_eq!(wanted_relative(&ui), None, "deactivation");
    foreground(&mut ui, a);
    assert_eq!(wanted_relative(&ui), Some(a));
    ui.input.keyboard = false;
    assert_eq!(wanted_relative(&ui), None, "focus loss");
    ui.input.keyboard = true;
    // The window destroyed.
    ui.windows.release(a).unwrap();
    assert_eq!(wanted_relative(&ui), None, "destruction");
}

#[test]
fn only_changes_are_sent_and_leaving_warps_to_the_virtual_cursor() {
    let (mut ui, a, b, _e) = desktop();
    (ui.mouse.x, ui.mouse.y) = (160, 90);
    assert!(pointer_plan(&mut ui).0.is_empty());
    register(&mut ui, RIDEV_NOLEGACY, 0);
    assert_eq!(commands(&mut ui), [Video::RelativeMouse { id: a, on: true }]);
    assert!(pointer_plan(&mut ui).0.is_empty(), "no change, nothing sent");
    assert_eq!(ui.mouse.relative_sent, Some(a));
    // Activation of B: A leaves (back at the virtual cursor, on A's
    // surface), B enters.
    foreground(&mut ui, b);
    assert_eq!(
        commands(&mut ui),
        [
            Video::RelativeMouse { id: a, on: false },
            Video::Warp { id: a, x: fixed(60.5), y: fixed(40.5) },
            Video::RelativeMouse { id: b, on: true },
        ]
    );
    // Leaving while the virtual cursor is off B's surface: no warp.
    register(&mut ui, RIDEV_REMOVE, 0);
    assert_eq!(commands(&mut ui), [Video::RelativeMouse { id: b, on: false }]);
    assert!(pointer_plan(&mut ui).0.is_empty());
    // A focus loss: off with no warp (the pointer is another client's);
    // the focus back: on again.
    foreground(&mut ui, a);
    register(&mut ui, RIDEV_NOLEGACY, 0);
    assert_eq!(commands(&mut ui), [Video::RelativeMouse { id: a, on: true }]);
    ui.input.keyboard = false;
    assert_eq!(commands(&mut ui), [Video::RelativeMouse { id: a, on: false }]);
    assert!(pointer_plan(&mut ui).0.is_empty());
    ui.input.keyboard = true;
    assert_eq!(commands(&mut ui), [Video::RelativeMouse { id: a, on: true }]);
    // With a clip: the confinement first, then relative mode; leaving it
    // keeps the confinement (SDL makes it again after its lock).
    register(&mut ui, RIDEV_REMOVE, 0);
    ui.cursors.show(false);
    ui.mouse.clip = Some((150, 100, 200, 150));
    let (all, beyond) = pointer_plan(&mut ui);
    assert!(!beyond);
    assert_eq!(all, [Video::MouseRect { id: a, rect: Some((50, 50, 50, 50)) }]);
    assert!(pointer_plan(&mut ui).0.is_empty(), "the same relative window, the same clip");
    ui.cursors.show(true);
    assert_eq!(
        pointer_plan(&mut ui).0,
        [Video::RelativeMouse { id: a, on: false }, Video::Warp { id: a, x: fixed(60.5), y: fixed(40.5) }]
    );
    // The window destroyed: SDL has nothing to warp, nor a mode to end.
    ui.cursors.show(false);
    assert_eq!(commands(&mut ui), [Video::RelativeMouse { id: a, on: true }]);
    ui.windows.release(a).unwrap();
    let (all, _) = pointer_plan(&mut ui);
    assert_eq!(all, [Video::RelativeMouse { id: a, on: false }, Video::MouseRect { id: a, rect: None }]);
    assert!(pointer_plan(&mut ui).0.is_empty());
}

#[test]
fn deltas_move_the_virtual_cursor_for_raw_input_and_wm_mousemove() {
    let (mut ui, a, _b, _e) = desktop();
    // SDL2's relative mode: raw input with legacy messages, a hidden
    // cursor, a clip inside the client.
    register(&mut ui, 0, 0);
    ui.cursors.set(0).unwrap();
    ui.mouse.clip = Some((150, 100, 250, 200));
    (ui.mouse.x, ui.mouse.y) = (200, 150);
    assert!(pointer_plan(&mut ui).0.contains(&Video::RelativeMouse { id: a, on: true }));
    // 1.5 then 1.5 pixels: whole pixels now, the fraction carried, both in
    // the raw records (D431) and the virtual cursor; SDL's frozen absolute
    // place (5, 5) is never the cursor.
    event(&mut ui, rel(a, 1.5, -1.5));
    assert_eq!(drain(&mut ui), [Got::Raw(1, -1), Got::Move(201, 149)]);
    event(&mut ui, rel(a, 1.5, -1.5));
    assert_eq!(drain(&mut ui), [Got::Raw(2, -2), Got::Move(203, 147)]);
    assert_eq!((ui.mouse.x, ui.mouse.y), (203, 147));
    // Clamped to the clip (and the deltas still reach raw input whole).
    event(&mut ui, rel(a, 500.0, 500.0));
    assert_eq!(drain(&mut ui), [Got::Raw(500, 500), Got::Move(249, 199)]);
    // A press acts at the virtual cursor, not at SDL's point.
    event(
        &mut ui,
        WindowEvent::PointerButton { id: a, button: 0, down: true, x: fixed(5.0), y: fixed(5.0), source: 0 },
    );
    assert_eq!((ui.mouse.x, ui.mouse.y), (249, 199));
    let Next::Input(m) = ui.queues.next(TID, Filter::default(), true, u32::MAX, 5, &(), &|_| true) else {
        panic!("WM_INPUT first")
    };
    assert_eq!(m.message, WM_INPUT);
    let Next::Pointer(m) = ui.queues.next(TID, Filter::default(), true, u32::MAX, 5, &(), &|_| true) else {
        panic!("then the press")
    };
    assert_eq!((m.pointer.unwrap().x, m.pointer.unwrap().y), (249, 199));
    ui.queues.complete(TID, None, 5);
    // A low-level hook sees where the next delta takes it, nothing moves.
    ui.mouse.clip = None;
    assert_eq!(virtual_point(&ui, a, fixed(3.0), fixed(-4.0)), (252, 195));
    assert_eq!(press_point(&ui, a, fixed(5.0), fixed(5.0)), (249, 199));
    assert_eq!((ui.mouse.x, ui.mouse.y), (249, 199));
    // Without a clip, the virtual screen bounds it.
    event(&mut ui, rel(a, -5000.0, 5000.0));
    assert_eq!((ui.mouse.x, ui.mouse.y), (0, 1079));
}

#[test]
fn set_cursor_pos_in_relative_mode_moves_the_virtual_cursor_without_a_warp() {
    let (mut ui, a, _b, _e) = desktop();
    ui.cursors.show(false);
    ui.mouse.clip = Some((150, 100, 250, 200));
    pointer_plan(&mut ui);
    assert_eq!(ui.mouse.relative_sent, Some(a));
    // A game recentring the cursor: placed, a move record follows (as the
    // warp's motion does outside relative mode), nothing for SDL.
    let mut errors = Vec::new();
    let (x, y) = ui.mouse.bounded(400, 120, screen(&ui));
    relative_set_pos(&mut ui, x, y, 5, &mut errors);
    assert!(errors.is_empty());
    assert_eq!((ui.mouse.x, ui.mouse.y), (249, 120));
    assert!(pointer_plan(&mut ui).0.is_empty(), "no warp");
    assert_eq!(drain(&mut ui), [Got::Move(249, 120)]);
    // Under RIDEV_NOLEGACY no legacy message follows.
    register(&mut ui, RIDEV_NOLEGACY, 0);
    relative_set_pos(&mut ui, 200, 150, 5, &mut errors);
    assert_eq!((ui.mouse.x, ui.mouse.y), (200, 150));
    assert_eq!(drain(&mut ui), []);
    // Outside relative mode it does nothing here (set_pos warps instead).
    register(&mut ui, RIDEV_REMOVE, 0);
    ui.cursors.show(true);
    pointer_plan(&mut ui);
    relative_set_pos(&mut ui, 160, 110, 5, &mut errors);
    assert_eq!((ui.mouse.x, ui.mouse.y), (200, 150));
}

#[test]
fn empty_clip_and_fullscreen_hidden_cursor_confine_pointer() {
    let (mut ui, a, _b, _e) = desktop();
    // An empty clip rectangle pins to (l - 1, t - 1) and still confines on
    // Wayland to a 1x1 logical rect inside the surface.
    ui.mouse.clip = Some((220, 150, 220, 150));
    let (all, beyond) = pointer_plan(&mut ui);
    assert!(!beyond);
    assert_eq!(all, [Video::MouseRect { id: a, rect: Some((119, 99, 1, 1)) }]);
    ui.mouse.clip = None;
    assert_eq!(pointer_plan(&mut ui).0, [Video::MouseRect { id: a, rect: None }]);

    // Focused fullscreen window with a hidden cursor confines to the surface
    // even without ClipCursor, and releases when cursor shows or focus leaves.
    ui.windows.get_mut(a).unwrap().geo.fullscreen = true;
    ui.cursors.show(false);
    assert_eq!(pointer_plan(&mut ui).0, [Video::MouseRect { id: a, rect: Some((0, 0, 240, 200)) }]);
    ui.input.keyboard = false;
    assert_eq!(pointer_plan(&mut ui).0, [Video::MouseRect { id: a, rect: None }]);
    ui.input.keyboard = true;
    assert_eq!(pointer_plan(&mut ui).0, [Video::MouseRect { id: a, rect: Some((0, 0, 240, 200)) }]);
    ui.cursors.show(true);
    assert_eq!(pointer_plan(&mut ui).0, [Video::MouseRect { id: a, rect: None }]);

    // On its monitor, the confinement is the output's logical size, not a
    // stale size asked before fullscreen (D995).
    let (mon, ow, oh) = {
        let m = ui.display.topology.primary().unwrap();
        (m.handle, m.output.logical.width(), m.output.logical.height())
    };
    let w = ui.windows.get_mut(a).unwrap();
    w.geo.fullscreen_monitor = mon;
    w.geo.asked = (ow * 4 / 5, oh * 4 / 5);
    ui.cursors.show(false);
    assert_eq!(pointer_plan(&mut ui).0, [Video::MouseRect { id: a, rect: Some((0, 0, ow, oh)) }]);
}

/// [`pointer_plan_if_changed`]'s plan, empty when it was skipped.
fn planned(ui: &mut Desktop) -> Option<Vec<Video>> {
    pointer_plan_if_changed(ui).map(|(c, _)| c)
}

#[test]
fn a_skipped_plan_still_follows_every_change_it_reads() {
    let (mut ui, a, b, _e) = desktop();
    // Whatever this thread planned before: once planned, the same state is
    // skipped, as its plan would be empty.
    planned(&mut ui);
    assert_eq!(planned(&mut ui), None, "nothing changed");
    // The clip with a hidden cursor (SDL2's pattern): the confinement and
    // relative mode, then nothing again.
    ui.mouse.clip = Some((150, 100, 200, 150));
    assert_eq!(
        planned(&mut ui),
        Some(vec![Video::MouseRect { id: a, rect: Some((50, 50, 50, 50)) }]),
        "the cursor shows: no relative mode yet"
    );
    assert_eq!(planned(&mut ui), None);
    ui.cursors.show(false);
    assert_eq!(planned(&mut ui), Some(vec![Video::RelativeMouse { id: a, on: true }]));
    assert_eq!(planned(&mut ui), None);
    // Another clip: a new confinement.
    ui.mouse.clip = Some((160, 100, 200, 150));
    assert_eq!(planned(&mut ui), Some(vec![Video::MouseRect { id: a, rect: Some((60, 50, 40, 50)) }]));
    assert_eq!(planned(&mut ui), None);
    // The window moved: the same physical clip is elsewhere in it.
    let w = ui.windows.get_mut(a).unwrap();
    w.geo.rect = display::Rect::new(110, 50, 350, 250);
    assert_eq!(planned(&mut ui), Some(vec![Video::MouseRect { id: a, rect: Some((50, 50, 40, 50)) }]));
    assert_eq!(planned(&mut ui), None);
    // The cursor shown: relative mode ends.
    ui.cursors.show(true);
    let got = planned(&mut ui).expect("planned");
    assert_eq!(got.first(), Some(&Video::RelativeMouse { id: a, on: false }));
    assert_eq!(planned(&mut ui), None);
    // The foreground moves to B: A's confinement goes.
    ui.cursors.show(false);
    planned(&mut ui);
    foreground(&mut ui, b);
    let got = planned(&mut ui).expect("planned");
    assert!(got.contains(&Video::RelativeMouse { id: a, on: false }), "{got:?}");
    assert!(got.contains(&Video::MouseRect { id: a, rect: None }), "{got:?}");
    assert_eq!(planned(&mut ui), None);
    // The focus lost and back.
    foreground(&mut ui, a);
    planned(&mut ui);
    ui.input.keyboard = false;
    assert!(planned(&mut ui).is_some_and(|c| !c.is_empty()));
    ui.input.keyboard = true;
    assert!(planned(&mut ui).is_some_and(|c| !c.is_empty()));
    assert_eq!(planned(&mut ui), None);
    // A raw mouse with RIDEV_NOLEGACY: relative mode without a hidden
    // cursor.
    ui.cursors.show(true);
    ui.mouse.clip = None;
    planned(&mut ui);
    register(&mut ui, RIDEV_NOLEGACY, 0);
    assert_eq!(planned(&mut ui), Some(vec![Video::RelativeMouse { id: a, on: true }]));
    assert_eq!(planned(&mut ui), None);
    // What was sent changed under another path (sync_pointer's plan): the
    // key sees it.
    register(&mut ui, RIDEV_REMOVE, 0);
    assert_eq!(pointer_plan(&mut ui).0.first(), Some(&Video::RelativeMouse { id: a, on: false }));
    assert_eq!(planned(&mut ui), Some(vec![]), "re-planned, nothing left to send");
    // The monitors changed: re-planned.
    assert_eq!(planned(&mut ui), None);
    let mut outs = crate::geometry::stand_in();
    outs[0].scale_milli = 2000;
    ui.display.topology.update(&outs);
    assert!(planned(&mut ui).is_some(), "a new topology");
    assert_eq!(planned(&mut ui), None);
    // Fullscreen with a hidden cursor (D995): the surface's confinement.
    ui.windows.get_mut(a).unwrap().geo.fullscreen = true;
    // With the cursor shown and no clip the plan reads no geometry: the
    // change is skipped, and still followed once the cursor hides.
    assert_eq!(planned(&mut ui), None, "the cursor shows");
    ui.cursors.show(false);
    let got = planned(&mut ui).expect("planned");
    assert!(matches!(got.as_slice(), [Video::MouseRect { id, rect: Some(_) }] if *id == a), "{got:?}");
    assert_eq!(planned(&mut ui), None);
}
