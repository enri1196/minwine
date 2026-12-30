//! DirectInput's devices fed from SDL's events (D463): DIK codes, motion,
//! the wheel and buttons from the raw-input path, the exclusive keyboard's
//! and mouse's suppressed messages, the exclusive mouse's relative mode and
//! cursor, and the foreground rules.
use super::*;
use crate::mouse::{pointer_event, pointer_plan};
use guest_mem::{GuestMemoryExt, GuestPtr, VecMemory};
use nt_layer::CallCtx;
use nt_layer::dinput::{
    AcquireNote, DIDF_RELAXIS, DIDFT_ANYINSTANCE, DIDFT_AXIS, DIDFT_BUTTON, DIDFT_OPTIONAL, DISCL_EXCLUSIVE,
    DISCL_FOREGROUND, DISCL_NONEXCLUSIVE, GUID_KEY, GUID_SYS_KEYBOARD, GUID_SYS_MOUSE, GUID_X_AXIS, GUID_Y_AXIS,
    GUID_Z_AXIS, Guid, INPUTLOST, S_OK,
};
use nt_layer::messages::{Filter, Message, Next};
use nt_layer::sync::Engine;
use nt_layer::windows::Class;
use nt_types::abi::{DiDataFormat, DiDeviceObjectData, DiObjectDataFormat, DiPropDword, DiPropHeader};
use platform::video::{Command as Video, WindowEvent};

const TID: u32 = 2;
const GUID_AT: u64 = 0x1_0000;
const FORMAT_AT: u64 = 0x1_1000;
const OBJS_AT: u64 = 0x1_2000;
const OUT: u64 = 0x2_0000;

/// Two visible top-level windows of thread 2, (100, 50, 340, 250) and
/// (500, 400, 740, 600), SDL's logical sizes the same; the first is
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
        name: "di".into(),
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

fn fixed(v: f64) -> i32 {
    (v * f64::from(platform::video::FIXED_ONE)).round() as i32
}

fn event(ui: &mut Desktop, e: WindowEvent) {
    let mut errors = Vec::new();
    assert!(pointer_event(ui, &e, 5, &mut errors));
    assert!(errors.is_empty(), "{errors:?}");
}

fn motion(hwnd: u64, x: f64, y: f64) -> WindowEvent {
    WindowEvent::PointerMotion { id: hwnd, x: fixed(x), y: fixed(y), dx: 0, dy: 0, relative: false, source: 0 }
}

fn mem() -> VecMemory {
    let m = VecMemory::new();
    m.map(0x1_0000, 0x4_0000);
    m
}

/// A device of `g` with format `objs` (`size` bytes, relative axes), the
/// level `coop` on `hwnd`, BUFFERSIZE 16, acquired.
fn device(
    ui: &mut Desktop,
    m: &VecMemory,
    g: &Guid,
    objs: &[(Guid, u32, u32)],
    size: u32,
    coop: u32,
    hwnd: u64,
) -> u64 {
    m.write_pod(GuestPtr::new(GUID_AT), g).unwrap();
    let id = ui.dinput.create(m, GUID_AT, false, 0).unwrap() >> 32;
    let format = DiDataFormat {
        size: size_of::<DiDataFormat>() as u32,
        obj_size: size_of::<DiObjectDataFormat>() as u32,
        flags: DIDF_RELAXIS,
        data_size: size,
        num_objs: objs.len() as u32,
        _pad0: [0; 4],
        objects: OBJS_AT,
    };
    m.write_pod(GuestPtr::new(FORMAT_AT), &format).unwrap();
    let (array, guids) = (GuestPtr::<DiObjectDataFormat>::new(OBJS_AT), GuestPtr::<Guid>::new(OUT + 0x1_0000));
    for (i, &(g, ofs, ty)) in objs.iter().enumerate() {
        let guid = if g == Guid::default() { 0 } else { guids.add(i).addr() };
        if guid != 0 {
            m.write_pod(guids.add(i), &g).unwrap();
        }
        m.write_pod(array.add(i), &DiObjectDataFormat { guid, ofs, ty, flags: 0, _pad0: [0; 4] }).unwrap();
    }
    assert_eq!(ui.dinput.set_format(m, id, FORMAT_AT), Ok(0));
    assert_eq!(ui.dinput.set_coop(id, nt_layer::dinput::CoopWindow::Valid(hwnd), coop), Ok(0));
    // DIPROP_BUFFERSIZE 16.
    let header = DiPropHeader {
        size: size_of::<DiPropDword>() as u32,
        header_size: size_of::<DiPropHeader>() as u32,
        obj: 0,
        how: 0,
    };
    m.write_pod(GuestPtr::new(FORMAT_AT), &DiPropDword { header, data: 16 }).unwrap();
    assert_eq!(ui.dinput.set_prop(m, id, 1, FORMAT_AT), Ok(0));
    let f = focus(ui);
    assert_eq!(ui.dinput.acquire(id, &f).unwrap().0, S_OK);
    id
}

fn keyboard(ui: &mut Desktop, m: &VecMemory, coop: u32, hwnd: u64) -> u64 {
    let objs: Vec<_> = (0..256u32).map(|i| (GUID_KEY, i, DIDFT_OPTIONAL | DIDFT_BUTTON | (i << 8))).collect();
    device(ui, m, &GUID_SYS_KEYBOARD, &objs, 256, coop, hwnd)
}

fn mouse(ui: &mut Desktop, m: &VecMemory, coop: u32, hwnd: u64) -> u64 {
    let any = DIDFT_ANYINSTANCE;
    let objs = [
        (GUID_X_AXIS, 0, DIDFT_AXIS | any),
        (GUID_Y_AXIS, 4, DIDFT_AXIS | any),
        (GUID_Z_AXIS, 8, DIDFT_OPTIONAL | DIDFT_AXIS | any),
        (Guid::default(), 12, DIDFT_BUTTON | any),
        (Guid::default(), 13, DIDFT_BUTTON | any),
    ];
    device(ui, m, &GUID_SYS_MOUSE, &objs, 16, coop, hwnd)
}

/// The device's records: (dwOfs, dwData as signed, dwTimeStamp).
fn records(ui: &mut Desktop, m: &VecMemory, id: u64) -> Vec<(u32, i32, u32)> {
    let v = ui.dinput.data(m, id, 24, OUT, 64, 0).unwrap();
    assert!(v as u32 <= 1, "{v:#x}");
    let out = GuestPtr::<DiDeviceObjectData>::new(OUT);
    (0..(v >> 32) as usize)
        .map(|i| {
            let r = m.read_pod(out.add(i)).unwrap();
            (r.ofs, r.data as i32, r.time_stamp)
        })
        .collect()
}

/// A key as the key path gives it to raw input: evdev `code` and its key
/// message for thread 2.
fn key(ui: &mut Desktop, code: u16, down: bool, now: u64) -> bool {
    let m = Message { message: if down { 0x100 } else { 0x101 }, ..Message::default() };
    let mut errors = Vec::new();
    let suppressed = crate::rawinput::key(ui, code, down, &[(TID, m)], now, &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
    suppressed
}

#[test]
fn keys_reach_devices_by_dik_code_and_an_exclusive_keyboard_stops_key_messages() {
    let (mut ui, a, b, _e) = desktop();
    let m = mem();
    let k = keyboard(&mut ui, &m, DISCL_FOREGROUND | DISCL_NONEXCLUSIVE, a);
    // A (evdev 30), the right Ctrl (97: E0 1D), Pause (119: E1 1D); the
    // time stamp is the message time.
    for (code, down) in [(30, true), (30, true), (30, false), (97, true), (97, false), (119, true), (119, false)] {
        assert!(!key(&mut ui, code, down, 40), "a non-exclusive keyboard leaves the messages");
    }
    let r = records(&mut ui, &m, k);
    assert_eq!(r, [(0x1E, 0x80, 40), (0x1E, 0, 40), (0x9D, 0x80, 40), (0x9D, 0, 40), (0xC5, 0x80, 40), (0xC5, 0, 40)]);
    // An exclusive keyboard suppresses the key messages while its window
    // is the foreground window (r2 `dx-kbd-msgs-acquired`).
    let x = keyboard(&mut ui, &m, DISCL_FOREGROUND | DISCL_EXCLUSIVE, a);
    assert!(key(&mut ui, 30, true, 41));
    assert!(key(&mut ui, 30, false, 41));
    assert_eq!(records(&mut ui, &m, x).len(), 2);
    // Another window comes to the foreground: both are lost, the messages
    // come back, nothing is recorded.
    foreground(&mut ui, b);
    assert!(!key(&mut ui, 30, true, 42));
    assert_eq!(ui.dinput.data(&m, x, 24, OUT, 64, 0), Ok(u64::from(INPUTLOST)));
    assert_eq!(ui.dinput.data(&m, k, 24, OUT, 64, 0), Ok(u64::from(INPUTLOST)));
    // A key with no scan code makes no record (D406's unmapped keys never
    // reach raw input either).
    foreground(&mut ui, a);
    let f = focus(&ui);
    assert_eq!(ui.dinput.acquire(k, &f).unwrap(), (S_OK, AcquireNote::default()));
    assert!(!key(&mut ui, 0x2FF, true, 43));
    // The buffer kept the taps made before the loss, not the press during it.
    assert_eq!(records(&mut ui, &m, k), [(0x1E, 0x80, 41), (0x1E, 0, 41)]);
}

#[test]
fn pointer_events_feed_the_mouse_in_physical_pixels() {
    let (mut ui, a, _b, _e) = desktop();
    let m = mem();
    let id = mouse(&mut ui, &m, DISCL_FOREGROUND | DISCL_NONEXCLUSIVE, a);
    event(&mut ui, motion(a, 20.0, 30.0));
    event(&mut ui, motion(a, 24.0, 33.0));
    event(
        &mut ui,
        WindowEvent::PointerButton { id: a, button: 0, down: true, x: fixed(24.0), y: fixed(33.0), source: 0 },
    );
    event(
        &mut ui,
        WindowEvent::PointerButton { id: a, button: 1, down: true, x: fixed(24.0), y: fixed(33.0), source: 0 },
    );
    // One notch (1000 thousandths) is 120; a horizontal wheel has no object.
    event(&mut ui, WindowEvent::PointerWheel { id: a, x: fixed(24.0), y: fixed(33.0), wheel_x: 0, wheel_y: -1000 });
    event(&mut ui, WindowEvent::PointerWheel { id: a, x: fixed(24.0), y: fixed(33.0), wheel_x: 1000, wheel_y: 0 });
    let r: Vec<_> = records(&mut ui, &m, id).into_iter().map(|(o, d, _)| (o, d)).collect();
    // The first move has no earlier place: no motion.
    assert_eq!(r, [(0, 4), (4, 3), (12, 0x80), (13, 0x80), (8, -120)]);
    // The legacy records still come: a non-exclusive mouse.
    let mut kinds = Vec::new();
    while let Next::Pointer(p) = ui.queues.next(TID, Filter::default(), true, u32::MAX, 5, &(), &|_| true) {
        kinds.push(p.pointer.unwrap().kind);
        ui.queues.complete(TID, None, 5);
    }
    use nt_layer::mouse::Kind as P;
    // (The two moves coalesce, as Windows' WM_MOUSEMOVE does.)
    assert_eq!(kinds[..3], [P::Move, P::Button(0, true), P::Button(1, true)]);
}

#[test]
fn an_exclusive_mouse_takes_relative_mode_the_cursor_and_the_mouse_messages() {
    let (mut ui, a, b, _e) = desktop();
    let m = mem();
    event(&mut ui, motion(a, 20.0, 30.0));
    assert_eq!((ui.mouse.x, ui.mouse.y), (120, 80));
    let _ = pointer_plan(&mut ui);
    while let Next::Pointer(_) = ui.queues.next(TID, Filter::default(), true, u32::MAX, 5, &(), &|_| true) {
        ui.queues.complete(TID, None, 5);
    }
    let id = mouse(&mut ui, &m, DISCL_FOREGROUND | DISCL_EXCLUSIVE, a);
    // The cursor goes to the centre of the window's rectangle (r3
    // `dx-mouse-acquired-cursor-rel window-centre`), and SDL relative mode
    // starts on that window.
    assert!(sync(&mut ui));
    assert_eq!((ui.mouse.x, ui.mouse.y), (220, 150));
    assert_eq!(crate::mouse::wanted_relative(&ui), Some(a));
    let plan: Vec<_> = pointer_plan(&mut ui).0.into_iter().filter(|c| !matches!(c, Video::MouseRect { .. })).collect();
    assert_eq!(plan, [Video::RelativeMouse { id: a, on: true }]);
    // SDL's deltas reach the device; no pointer message is queued.
    let rel = |dx: f64, dy: f64| WindowEvent::PointerMotion {
        id: a,
        x: fixed(5.0),
        y: fixed(5.0),
        dx: fixed(dx),
        dy: fixed(dy),
        relative: true,
        source: 0,
    };
    event(&mut ui, rel(3.0, 2.0));
    event(&mut ui, WindowEvent::PointerButton { id: a, button: 0, down: true, x: 0, y: 0, source: 0 });
    event(&mut ui, WindowEvent::PointerWheel { id: a, x: 0, y: 0, wheel_x: 0, wheel_y: 1000 });
    let r: Vec<_> = records(&mut ui, &m, id).into_iter().map(|(o, d, _)| (o, d)).collect();
    assert_eq!(r, [(0, 3), (4, 2), (12, 0x80), (8, 120)]);
    assert_eq!(ui.queues.next(TID, Filter::default(), true, u32::MAX, 5, &(), &|_| true), Next::Empty);
    // Unacquire: the cursor goes back where it was; relative mode ends with
    // a warp there.
    assert_eq!(ui.dinput.unacquire(id), Ok(0));
    assert!(sync(&mut ui));
    assert_eq!((ui.mouse.x, ui.mouse.y), (120, 80));
    let plan: Vec<_> = pointer_plan(&mut ui).0.into_iter().filter(|c| !matches!(c, Video::MouseRect { .. })).collect();
    assert!(
        matches!(plan[..], [Video::RelativeMouse { id, on: false }, Video::Warp { id: w, .. }] if id == a && w == a),
        "{plan:?}"
    );
    // Losing the foreground ends it the same way.
    let f = focus(&ui);
    assert_eq!(ui.dinput.acquire(id, &f).unwrap().0, S_OK);
    assert!(sync(&mut ui));
    assert_eq!((ui.mouse.x, ui.mouse.y), (220, 150));
    foreground(&mut ui, b);
    assert!(sync(&mut ui));
    assert_eq!((ui.mouse.x, ui.mouse.y), (120, 80));
    assert_eq!(crate::mouse::wanted_relative(&ui), None);
    assert!(!sync(&mut ui), "nothing more to do");
}

#[test]
fn cooperative_windows_are_live_top_level_windows_or_the_desktop() {
    let (mut ui, a, _b, _e) = desktop();
    assert_eq!(coop_window(&ui, 0), CoopWindow::Null);
    assert_eq!(coop_window(&ui, a), CoopWindow::Valid(a));
    assert_eq!(coop_window(&ui, crate::geometry::DESKTOP_HWND), CoopWindow::Valid(crate::geometry::DESKTOP_HWND));
    assert_eq!(coop_window(&ui, 0x7777), CoopWindow::Invalid);
    ui.windows.get_mut(a).unwrap().parent = 0x1234;
    assert_eq!(coop_window(&ui, a), CoopWindow::Invalid, "a child");
    ui.windows.get_mut(a).unwrap().parent = 0;
    ui.windows.get_mut(a).unwrap().phase = Phase::Destroying;
    assert_eq!(coop_window(&ui, a), CoopWindow::Invalid, "a destroyed window");
}
