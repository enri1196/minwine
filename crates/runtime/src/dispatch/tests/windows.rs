//! End-to-end private bridge with deterministic SDL and guest callback doubles.
use super::*;
use guest_mem::{GuestPtr, field};
use nt_types::abi::{
    CompositionForm, InputContext, Msg, Plain, RawInputDevice, RawInputDeviceList, RawInputHeader, RawKeyboard,
    RawMouse, Rect, RidDeviceInfo, RidDeviceInfoKeyboard, WndClassExW,
};
use nt_types::window::{self as op, HookStep, ImeEvent, MessageRecord, WindowCall, WindowResult};
use platform::{
    service::{Backend, Owner},
    video::Command as Video,
};
#[derive(Default)]
struct Native {
    fail: Arc<AtomicBool>,
    trace: Arc<Mutex<Vec<Video>>>,
    events: Arc<Mutex<Vec<platform::video::WindowEvent>>>,
    /// The size a `Place` answers, one unit to a pixel; an empty answer
    /// without one.
    place: Arc<Mutex<Option<(i32, i32)>>>,
}
impl Backend for Native {
    fn tid(&self) -> u32 {
        123
    }
    fn initialize_video(&mut self) -> Result<String, String> {
        Ok("wayland".into())
    }
    fn pump(&mut self) {}
    fn window_events(&mut self) -> Vec<platform::video::WindowEvent> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }
    fn shutdown(&mut self) {}
    fn window(&mut self, c: Video) -> Result<Vec<u8>, String> {
        self.trace.lock().unwrap().push(c.clone());
        if matches!(c, Video::Create { .. }) && self.fail.load(Ordering::Relaxed) {
            return Err("injected create failure".into());
        }
        if let (Video::Place { .. }, Some((w, h))) = (&c, *self.place.lock().unwrap()) {
            return Ok([0, 0, w, h, w, h, 0].iter().flat_map(|v: &i32| v.to_le_bytes()).collect());
        }
        Ok(if matches!(c, Video::Create { .. }) { b"wayland".to_vec() } else { Vec::new() })
    }
}
/// Window procedures are user32's to call (M9 Task 23): the runtime never
/// calls guest code for a window.
struct NoProc;
impl GuestCaller for NoProc {
    fn call(&self, entry: u64, _f: &Win64CallFrame) -> Result<GuestReturn, RunError> {
        panic!("the runtime called guest code {entry:#x} for a window");
    }
}
fn win(t: &T, operation: u32, args: &[u64]) -> (u64, u32) {
    let at = t.page + 0x400;
    let out = t.page + 0x500;
    let mut call = WindowCall::default();
    call.args[..args.len()].copy_from_slice(args);
    t.mem.write_pod(GuestPtr::new(at), &call).unwrap();
    assert_eq!(t.status(RawCall::new(Sysno::MinwineWindow, &[u64::from(operation), at, out])), NtStatus::SUCCESS);
    let r = t.mem.read_pod(GuestPtr::<WindowResult>::new(out)).unwrap();
    (r.value, r.error)
}
/// Eight `u64` slots at `at`, read by hand: the geometry answers' bytes,
/// as an independent check of their structs (D706).
fn record(t: &T, at: u64) -> [u64; 8] {
    t.mem.read_pod(GuestPtr::<[u64; 8]>::new(at)).unwrap()
}
/// The record's message arm (D694).
fn message_record(t: &T, at: u64) -> MessageRecord {
    t.mem.read_pod(GuestPtr::new(at)).unwrap()
}
#[test]
fn creation_steps_roll_back_and_no_window_callback_runs_on_the_host() {
    let t = T::new("window-rollback");
    t.mock();
    let base_out = t.page + 0x600;
    assert_eq!(
        t.status(RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode("fixdll.dll"), base_out])),
        NtStatus::SUCCESS
    );
    let base = t.mem.read_u64(base_out).unwrap();
    let _current = threads::enter(Current {
        gw: t.rt.gw.clone(),
        ctx: t.rt.ctx,
        info: ThreadInfo::new(1, 0),
        caller: Arc::new(NoProc),
    });
    let native = Native::default();
    let fail = native.fail.clone();
    let trace = native.trace.clone();
    let events = native.events.clone();
    let (mut owner, client) = Owner::new(native);
    t.rt.platform.set(client.clone()).unwrap();
    let join = std::thread::spawn(move || owner.run(|| {}));
    let name = t.page + 0x900;
    t.mem.write(name, &[b'w', 0, 0, 0]).unwrap();
    let mut wc = [0; 80];
    wc[..4].copy_from_slice(&80u32.to_le_bytes());
    wc[8..16].copy_from_slice(&(base + 0x1000).to_le_bytes());
    wc[24..32].copy_from_slice(&base.to_le_bytes());
    wc[64..72].copy_from_slice(&name.to_le_bytes());
    let class = t.page + 0x800;
    t.mem.write(class, &wc).unwrap();
    let (atom, error) = win(&t, op::REGISTER, &[class, 0]);
    assert_eq!(error, 0);
    assert_ne!(atom, 0);
    let mut cs = [0; 80];
    cs[8..16].copy_from_slice(&base.to_le_bytes());
    cs[64..72].copy_from_slice(&atom.to_le_bytes());
    cs[32..36].copy_from_slice(&200u32.to_le_bytes());
    cs[36..40].copy_from_slice(&300u32.to_le_bytes());
    let create = t.page + 0x1000;
    t.mem.write(create, &cs).unwrap();
    // A native failure rolls the reservation back.
    fail.store(true, Ordering::Relaxed);
    assert_eq!(win(&t, op::CREATE, &[create]), (0, 50));
    assert_eq!(lock(&t.rt.windows).windows.class(atom as u16).unwrap().live, 0);
    fail.store(false, Ordering::Relaxed);
    // user32's rejection (WM_NCCREATE returned FALSE) rolls it back too.
    let (hwnd, e) = win(&t, op::CREATE, &[create]);
    assert_eq!(e, 0);
    let rec = t.page + 0x3000;
    assert_eq!(win(&t, op::PROC, &[hwnd, rec]), (1, 0));
    assert_eq!(message_record(&t, rec).proc, base + 0x1000, "the class procedure, for user32 to call");
    assert_eq!(win(&t, op::CREATE_DONE, &[hwnd, 0]), (0, 0));
    assert!(lock(&t.rt.windows).windows.get(hwnd).is_err());
    assert_eq!(lock(&t.rt.windows).windows.class(atom as u16).unwrap().live, 0);
    let (hwnd, e) = win(&t, op::CREATE, &[create]);
    assert_eq!(e, 0);
    assert_eq!(win(&t, op::CREATE_DONE, &[hwnd, 1]), (hwnd, 0));
    // A compositor size for a hidden window is no geometry work (M9 Task
    // 25, D341); a close request is WM_CLOSE.
    events.lock().unwrap().extend([
        platform::video::WindowEvent::Size(hwnd, 300, 200, 300, 200),
        platform::video::WindowEvent::Close(hwnd),
    ]);
    // A platform round trip pumps the injected native events before acknowledgement.
    assert_eq!(win(&t, op::SHOW, &[hwnd, 0]), (0, 0));
    let msg = t.page + 0x2000;
    assert_eq!(win(&t, op::PEEK, &[msg, hwnd, 0x10, 0x10, 1, rec]), (1, 0));
    // DispatchMessage names the procedure; user32 calls it.
    assert_eq!(win(&t, op::DISPATCH, &[hwnd, 0x10, 0, 0, rec]), (1, 0));
    assert_eq!(message_record(&t, rec).kind, nt_types::window::record::LOCAL);
    assert!(lock(&t.rt.windows).windows.get(hwnd).is_ok(), "native close is application policy");
    assert_eq!(win(&t, op::UNREGISTER, &[atom, base]), (0, 1412));
    assert_eq!(win(&t, op::DESTROY, &[hwnd]), (1, 0));
    assert_eq!(win(&t, op::DESTROY, &[hwnd]), (0, 1400), "already being destroyed");
    assert_eq!(win(&t, op::DESTROY_DONE, &[hwnd]), (1, 0));
    assert_eq!(win(&t, op::GET, &[t.page + 0x2000, hwnd, 0, 0, 0, rec]), (u64::MAX, 1400));
    assert_eq!(win(&t, op::UNREGISTER, &[atom, base]), (1, 0));
    assert!(trace.lock().unwrap().iter().filter(|c| matches!(c, Video::Destroy { .. })).count() >= 3);
    client.stop();
    join.join().unwrap();
}
/// D1310: BeginPaint's DC and the update region it takes, and those of an
/// erase, are of one moment. A window that another thread resizes and
/// invalidates all the time never gets a DC smaller than the update region,
/// whose rest would be validated and never painted.
#[test]
fn a_paint_places_its_dc_with_its_update_region() {
    let t = T::new("window-paint-place");
    t.mock();
    let base_out = t.page + 0x600;
    assert_eq!(
        t.status(RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode("fixdll.dll"), base_out])),
        NtStatus::SUCCESS
    );
    let base = t.mem.read_u64(base_out).unwrap();
    let _current = threads::enter(Current {
        gw: t.rt.gw.clone(),
        ctx: t.rt.ctx,
        info: ThreadInfo::new(1, 0),
        caller: Arc::new(NoProc),
    });
    let (mut owner, client) = Owner::new(Native::default());
    t.rt.platform.set(client.clone()).unwrap();
    let join = std::thread::spawn(move || owner.run(|| {}));
    let (name, class, create) = (t.page + 0x900, t.page + 0x800, t.page + 0x1000);
    t.mem.write(name, &[b'p', 0, 0, 0]).unwrap();
    let wc = WndClassExW {
        cb_size: 80,
        wnd_proc: base + 0x1000,
        instance: base,
        class_name: name,
        ..WndClassExW::default()
    };
    t.mem.write_pod(GuestPtr::new(class), &wc).unwrap();
    let (atom, _) = win(&t, op::REGISTER, &[class, 0]);
    let mut cs = [0; 80];
    cs[8..16].copy_from_slice(&base.to_le_bytes());
    cs[64..72].copy_from_slice(&atom.to_le_bytes());
    cs[32..36].copy_from_slice(&200u32.to_le_bytes());
    cs[36..40].copy_from_slice(&300u32.to_le_bytes());
    t.mem.write(create, &cs).unwrap();
    let (hwnd, _) = win(&t, op::CREATE, &[create]);
    assert_eq!(win(&t, op::CREATE_DONE, &[hwnd, 1]), (hwnd, 0));

    // With a window region the DC has a visible region of its own, which
    // follows the client's size.
    let resize = |ui: &mut nt_layer::windows::Desktop, n: i32| {
        let w = ui.windows.get_mut(hwnd).unwrap();
        w.visible = true;
        w.geo.client = display::Rect::sized(0, 0, n, n);
        w.geo.rect = w.geo.client;
        w.resized(n, n, 0);
        w.invalidate(None, true);
    };
    {
        let mut ui = lock(&t.rt.windows);
        let whole = gdi::region::Region::from_rect(gdi::rect::Rect::sized(1000, 1000));
        ui.windows.get_mut(hwnd).unwrap().region = Some((whole, 1));
        resize(&mut ui, 100);
    }
    // The clip of a DC: the update region it draws within, and its place.
    let parts = |hdc: u64| {
        let g = lock(&t.rt.gdi);
        let gdi::objects::DcKind::Window(w) = &g.dc(hdc).unwrap().kind else { panic!("a window DC") };
        (w.vis.as_ref().unwrap().bounds(), w.place_vis.as_ref().unwrap().bounds())
    };
    let (ps, rec) = (t.page + 0x2000, t.page + 0x3000);
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            for n in (1..).map(|k| 100 + k % 2 * 50) {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                resize(&mut lock(&t.rt.windows), n);
            }
        });
        let mut wrong = 0;
        for _ in 0..1000 {
            let (r, e) = win(&t, op::ERASE_NOW, &[hwnd, rec]);
            assert_eq!((r, e), (1, 0));
            let hdc = t.mem.read_pod(GuestPtr::<op::PaintRecord>::new(rec)).unwrap().hdc;
            if hdc != 0 {
                let (update, place) = parts(hdc);
                wrong += usize::from(update != place);
                win(&t, op::ERASE_DONE, &[hwnd, hdc, 1]);
            }
            let (hdc, e) = win(&t, op::BEGIN_PAINT, &[hwnd, ps, rec]);
            assert_eq!(e, 0);
            let (update, place) = parts(hdc);
            // Empty when nothing was invalidated since the last paint.
            wrong += usize::from(!update.is_empty() && update != place);
            assert_eq!(win(&t, op::END_PAINT, &[hwnd, ps]), (1, 0));
        }
        stop.store(true, Ordering::Relaxed);
        assert_eq!(wrong, 0, "DCs that are not their update region's");
    });
    client.stop();
    join.join().unwrap();
}
/// GetClassInfoEx's answer for each character set and instance, and a class
/// registered with the procedure handle it gives (D1103); the control messages
/// that cannot be posted (D1104).
#[test]
fn class_information_is_the_callers_and_pointers_are_not_posted() {
    let t = T::new("window-class-info");
    t.mock();
    let base_out = t.page + 0x600;
    assert_eq!(
        t.status(RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode("fixdll.dll"), base_out])),
        NtStatus::SUCCESS
    );
    let base = t.mem.read_u64(base_out).unwrap();
    let (name, class, info) = (t.page + 0x900, t.page + 0x800, t.page + 0x1000);
    let register = |letter: u8, procedure: u64, ansi: u64| {
        t.mem.write(name, &[letter, 0, 0, 0]).unwrap();
        let wc = WndClassExW {
            cb_size: 80,
            wnd_proc: procedure,
            instance: base,
            class_name: name,
            ..WndClassExW::default()
        };
        t.mem.write_pod(GuestPtr::new(class), &wc).unwrap();
        win(&t, op::REGISTER, &[class, ansi])
    };
    let ask = |instance: u64, atom: u64, flags: u64| {
        t.mem.write_pod(GuestPtr::new(info), &WndClassExW { cb_size: 7, ..WndClassExW::default() }).unwrap();
        let r = win(&t, op::CLASS, &[op::class::INFO, instance, atom, info, flags]);
        (r, t.mem.read_pod(GuestPtr::<WndClassExW>::new(info)).unwrap())
    };
    let (wide, error) = register(b'w', base + 0x1000, 0);
    assert_eq!(error, 0);
    let (r, w) = ask(base, wide, 0);
    assert_eq!((r, w.wnd_proc, w.instance, w.cb_size), ((wide, 0), base + 0x1000, base, 7));
    let (r, a) = ask(base, wide, op::class::INFO_ANSI);
    assert_eq!((r, a.wnd_proc & !0xFFFF), ((wide, 0), 0xFFFF_0000));
    // Without an instance the program's own class is not found, but to make
    // a window.
    assert_eq!(ask(0, wide, 0).0, (0, 1411));
    let (r, c) = ask(0, wide, op::class::INFO_CREATE);
    assert_eq!((r, c.instance), ((wide, 0), base));
    // An ANSI class with that handle has the Unicode procedure.
    let (same, error) = register(b's', a.wnd_proc, 1);
    assert_eq!(error, 0);
    assert_eq!(ask(base, same, 0).1.wnd_proc, base + 0x1000);
    assert_eq!(ask(base, same, op::class::INFO_ANSI).1.wnd_proc, a.wnd_proc);
    // An ANSI class the other way.
    let (ansi, error) = register(b'a', base + 0x1010, 1);
    assert_eq!(error, 0);
    assert_eq!(ask(base, ansi, op::class::INFO_ANSI).1.wnd_proc, base + 0x1010);
    let handle = ask(base, ansi, 0).1.wnd_proc;
    assert!(handle != a.wnd_proc && handle & !0xFFFF == 0xFFFF_0000);
    assert_eq!(win(&t, op::CLASS, &[op::class::INFO, base, wide, 0x10]), (0, 998));

    // LB_ADDSTRING, CB_GETLBTEXT, EM_REPLACESEL, whatever their lParam;
    // LB_RESETCONTENT goes on to the thread, which there is none of.
    for m in [0x180, 0x148, 0xC2] {
        assert_eq!(win(&t, op::POST_THREAD, &[0xFFFF_FFF0, m, 0, 0]), (0, 1159), "{m:#x}");
        assert_eq!(win(&t, op::POST, &[0, m, 0, 0]), (0, 1159), "{m:#x}");
    }
    assert_eq!(win(&t, op::POST_THREAD, &[0xFFFF_FFF0, 0x184, 0, 0]), (0, 1444));
}
/// D543: a message-only window has no native window, so nothing about it
/// reaches the platform: not its creation, title, show, size, icon or
/// destruction.
#[test]
fn message_only_windows_send_nothing_to_the_platform() {
    let t = T::new("window-message-only");
    t.mock();
    let base_out = t.page + 0x600;
    assert_eq!(
        t.status(RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode("fixdll.dll"), base_out])),
        NtStatus::SUCCESS
    );
    let base = t.mem.read_u64(base_out).unwrap();
    let _current = threads::enter(Current {
        gw: t.rt.gw.clone(),
        ctx: t.rt.ctx,
        info: ThreadInfo::new(1, 0),
        caller: Arc::new(NoProc),
    });
    let native = Native::default();
    let trace = native.trace.clone();
    let (mut owner, client) = Owner::new(native);
    t.rt.platform.set(client.clone()).unwrap();
    let join = std::thread::spawn(move || owner.run(|| {}));
    let name = t.page + 0x900;
    t.mem.write(name, &[b'm', 0, 0, 0]).unwrap();
    let mut wc = [0; 80];
    wc[..4].copy_from_slice(&80u32.to_le_bytes());
    wc[8..16].copy_from_slice(&(base + 0x1000).to_le_bytes());
    wc[24..32].copy_from_slice(&base.to_le_bytes());
    wc[64..72].copy_from_slice(&name.to_le_bytes());
    let class = t.page + 0x800;
    t.mem.write(class, &wc).unwrap();
    let (atom, _) = win(&t, op::REGISTER, &[class, 0]);
    let title = t.page + 0x980;
    t.mem.write(title, &[b't', 0, b'1', 0, 0, 0]).unwrap();
    let mut cs = [0; 80];
    cs[8..16].copy_from_slice(&base.to_le_bytes());
    // hwndParent HWND_MESSAGE, a title.
    cs[24..32].copy_from_slice(&(-3i64 as u64).to_le_bytes());
    cs[56..64].copy_from_slice(&title.to_le_bytes());
    cs[64..72].copy_from_slice(&atom.to_le_bytes());
    let create = t.page + 0x1000;
    t.mem.write(create, &cs).unwrap();
    let (hwnd, e) = win(&t, op::CREATE, &[create]);
    assert_eq!(e, 0);
    assert_eq!(win(&t, op::CREATE_DONE, &[hwnd, 1]), (hwnd, 0));
    assert!(lock(&t.rt.windows).windows.get(hwnd).unwrap().message_only);
    // SetWindowText keeps the text; ShowWindow does nothing.
    let text = t.page + 0xA00;
    t.mem.write(text, &[b'x', 0, 0, 0]).unwrap();
    assert_eq!(win(&t, op::TEXT, &[hwnd, nt_types::window::text::SET, text]), (1, 0));
    assert_eq!(lock(&t.rt.windows).windows.get(hwnd).unwrap().text, [u16::from(b'x')]);
    assert_eq!(win(&t, op::SHOW, &[hwnd, 5]), (0, 0));
    // Any window command for it is dropped before the platform.
    assert!(t.rt.video(Video::Resize { id: hwnd, width: 10, height: 10 }));
    assert!(t.rt.video(Video::Raise { id: hwnd }));
    assert_eq!(win(&t, op::DESTROY, &[hwnd]), (1, 0));
    assert_eq!(win(&t, op::DESTROY_DONE, &[hwnd]), (1, 0));
    let sent: Vec<Video> = trace.lock().unwrap().iter().filter(|c| c.window().is_some()).cloned().collect();
    assert_eq!(sent, [], "no window command for a message-only window");
    client.stop();
    join.join().unwrap();
}
/// M9 Task 46 (D443): a window made with WS_EX_LAYERED gets an SDL window
/// with an alpha channel and is not shown until its attributes come; the
/// alpha reaches the compositor as the opacity, the colour key as the
/// frame's shape; clearing WS_EX_LAYERED undoes both.
#[test]
fn layered_windows_wait_for_their_attributes_and_reach_the_compositor() {
    let t = T::new("window-layered");
    t.mock();
    let base_out = t.page + 0x600;
    assert_eq!(
        t.status(RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode("fixdll.dll"), base_out])),
        NtStatus::SUCCESS
    );
    let base = t.mem.read_u64(base_out).unwrap();
    let _current = threads::enter(Current {
        gw: t.rt.gw.clone(),
        ctx: t.rt.ctx,
        info: ThreadInfo::new(1, 0),
        caller: Arc::new(NoProc),
    });
    let native = Native::default();
    let trace = native.trace.clone();
    let (mut owner, client) = Owner::new(native);
    t.rt.platform.set(client.clone()).unwrap();
    let join = std::thread::spawn(move || owner.run(|| {}));
    let name = t.page + 0x900;
    t.mem.write(name, &[b'l', 0, 0, 0]).unwrap();
    let mut wc = [0; 80];
    wc[..4].copy_from_slice(&80u32.to_le_bytes());
    wc[8..16].copy_from_slice(&(base + 0x1000).to_le_bytes());
    wc[24..32].copy_from_slice(&base.to_le_bytes());
    wc[64..72].copy_from_slice(&name.to_le_bytes());
    let class = t.page + 0x800;
    t.mem.write(class, &wc).unwrap();
    let (atom, _) = win(&t, op::REGISTER, &[class, 0]);
    let mut cs = [0; 80];
    cs[8..16].copy_from_slice(&base.to_le_bytes());
    cs[64..72].copy_from_slice(&atom.to_le_bytes());
    cs[32..36].copy_from_slice(&40u32.to_le_bytes());
    cs[36..40].copy_from_slice(&60u32.to_le_bytes());
    cs[48..52].copy_from_slice(&0x8000_0000u32.to_le_bytes());
    cs[72..76].copy_from_slice(&0x8_0000u32.to_le_bytes());
    let create = t.page + 0x1000;
    t.mem.write(create, &cs).unwrap();
    let (hwnd, e) = win(&t, op::CREATE, &[create]);
    assert_eq!(e, 0);
    assert_eq!(win(&t, op::CREATE_DONE, &[hwnd, 1]), (hwnd, 0));
    assert!(
        trace.lock().unwrap().iter().any(|c| matches!(c, Video::Create { id, transparent: true, .. } if *id == hwnd))
    );
    let shows = |trace: &Arc<Mutex<Vec<Video>>>| {
        trace.lock().unwrap().iter().filter(|c| matches!(c, Video::Show { visible: true, .. })).count()
    };
    win(&t, op::SHOW, &[hwnd, 5]);
    assert_eq!(shows(&trace), 0, "held until the attributes");
    use nt_types::window::shape as sel;
    assert_eq!(win(&t, op::SHAPE, &[sel::LAYERED_SET, hwnd, 0x00FF_00FF, 128, 3]), (1, 0));
    assert_eq!(shows(&trace), 1, "shown now");
    assert!(trace.lock().unwrap().iter().any(|c| matches!(c, Video::Opacity { alpha: 128, .. })));
    let shape = || lock(&t.rt.frames).get(&hwnd).map(|f| lock(f).shape.clone()).unwrap();
    assert_eq!(shape().and_then(|s| s.key), Some(0x00FF_00FF));
    // A window that is not layered refuses the attributes.
    let ex = 0u64;
    win(&t, op::LONG, &[hwnd, (-20i64) as u64, 1, ex, 4, 0]);
    assert!(trace.lock().unwrap().iter().any(|c| matches!(c, Video::Opacity { alpha: 255, .. })));
    assert_eq!(shape(), None);
    assert_eq!(win(&t, op::SHAPE, &[sel::LAYERED_SET, hwnd, 0, 128, 2]), (0, 87));
    assert_eq!(win(&t, op::DESTROY, &[hwnd]), (1, 0));
    assert_eq!(win(&t, op::DESTROY_DONE, &[hwnd]), (1, 0));
    client.stop();
    join.join().unwrap();
}

/// The display structures the host writes and reads keep their SDK bytes
/// and ranges (D688 rule 13: written before they became structs, at the
/// literal offsets of `wingdi.h` and `winuser.h`): DISPLAY_DEVICEW/A
/// (up to `cb`), DEVMODEA (124 bytes) and DEVMODEW (188, or 220 for the Ex
/// call), ICONMETRICSW/A, MONITORINFO(EX)A, and ChangeDisplaySettingsA's
/// DEVMODEA. The stand-in monitor is 1920 x 1080 at 96 DPI.
#[test]
fn display_structures_keep_their_sdk_bytes() {
    let t = T::new("window-display-bytes");
    let out = t.page + 0x3000;
    let fill = |n: usize| t.mem.write(out, &vec![0xAA; n]).unwrap();
    let bytes = |n: usize| t.mem.read_vec(out, n).unwrap();
    let u16_at = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let u32_at = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let wide = |b: &[u8], i: usize, n: usize| -> String {
        let u: Vec<u16> = (0..n).map(|k| u16_at(b, i + 2 * k)).take_while(|&c| c != 0).collect();
        String::from_utf16(&u).unwrap()
    };
    let narrow = |b: &[u8], i: usize, n: usize| -> String {
        String::from_utf8(b[i..i + n].iter().copied().take_while(|&c| c != 0).collect()).unwrap()
    };
    // EnumDisplayDevicesW/A, adapter 0: cb, DeviceName 4, DeviceString,
    // StateFlags, the empty id and key; nothing past cb.
    for (ansi, cb, string_at, flags_at) in [(0u64, 840usize, 68, 324), (1, 424, 36, 164)] {
        fill(900);
        t.mem.write_u32(out, cb as u32).unwrap();
        assert_eq!(win(&t, op::DISPLAY_DEVICE, &[0, 0, out, 0, ansi]), (1, 0));
        let b = bytes(900);
        assert_eq!(u32_at(&b, 0), cb as u32);
        let (name, string) = if ansi == 0 {
            (wide(&b, 4, 32), wide(&b, string_at, 128))
        } else {
            (narrow(&b, 4, 32), narrow(&b, string_at, 128))
        };
        assert!(name.starts_with(r"\\.\DISPLAY"), "{name}");
        assert_eq!(string, "minwine Wayland display");
        assert_eq!(u32_at(&b, flags_at), 5, "attached and primary");
        assert!(b[flags_at + 4..cb].iter().all(|&x| x == 0), "the id and key are empty");
        assert!(b[cb..].iter().all(|&x| x == 0xAA), "nothing past cb");
        // A small cb: only that much (run r3, device-small-cb).
        fill(900);
        t.mem.write_u32(out, 10).unwrap();
        assert_eq!(win(&t, op::DISPLAY_DEVICE, &[0, 0, out, 0, ansi]), (1, 0));
        let b = bytes(900);
        assert_eq!(u32_at(&b, 0), 10);
        assert!(b[10..].iter().all(|&x| x == 0xAA), "nothing past a small cb");
    }
    // EnumDisplaySettings(Ex)W/A, the current mode: dmSize, dmFields, the
    // bits, width, height and frequency; nothing past dmSize.
    const ENUM_CURRENT: u64 = 0xFFFF_FFFF;
    for (ansi, ex, size, name_units, off) in
        [(1u64, 0u64, 124usize, 32usize, 32usize), (0, 0, 188, 32, 64), (0, 1, 220, 32, 64)]
    {
        fill(256);
        assert_eq!(win(&t, op::DISPLAY_SETTINGS, &[0, ENUM_CURRENT, out, 0, ex, ansi]), (1, 0));
        let b = bytes(256);
        let name = if ansi == 0 { wide(&b, 0, name_units) } else { narrow(&b, 0, name_units) };
        assert_eq!(name, "CDD");
        assert_eq!(u16_at(&b, off), 0x0401, "dmSpecVersion");
        assert_eq!(u16_at(&b, off + 4) as usize, size, "dmSize");
        assert_eq!(u32_at(&b, off + 8), 0x207C_00A0, "dmFields");
        let at = 2 * off + 40;
        assert_eq!(u32_at(&b, at + 4), 1920, "dmPelsWidth");
        assert_eq!(u32_at(&b, at + 8), 1080, "dmPelsHeight");
        assert_eq!(u32_at(&b, at + 12), 0, "dmDisplayFlags");
        assert!(b[size..].iter().all(|&x| x == 0xAA), "nothing past dmSize");
        // ChangeDisplaySettings(CDS_TEST) with what was read: the mode
        // exists; a dmSize one short of dmDisplayFrequency's end is a bad
        // mode.
        let dm = out;
        assert_eq!(win(&t, op::CHANGE_DISPLAY, &[0, dm, 0, 2, 0, ansi]), (0, 0));
        t.mem.write(dm + off as u64 + 4, &((at + 19) as u16).to_le_bytes()).unwrap();
        assert_eq!(win(&t, op::CHANGE_DISPLAY, &[0, dm, 0, 2, 0, ansi]), ((-2i64) as u64, 0));
    }
    // SPI_GETICONMETRICS W/A: cbSize, the spacings, iTitleWrap 1, then the
    // LOGFONT at 16 (its face at 44).
    for (ansi, cb) in [(0u64, 108usize), (1, 76)] {
        fill(128);
        t.mem.write_u32(out, cb as u32).unwrap();
        assert_eq!(win(&t, op::SPI, &[0x2D, 0, out, 0, 0, 0, ansi]), (1, 0));
        let b = bytes(128);
        assert_eq!(u32_at(&b, 0), cb as u32);
        assert_eq!(u32_at(&b, 4), u32_at(&b, 8), "the two spacings");
        assert_ne!(u32_at(&b, 4), 0);
        assert_eq!(u32_at(&b, 12), 1, "iTitleWrap");
        assert_eq!(u32_at(&b, 16 + 16), 400, "lfWeight");
        let face = if ansi == 0 { wide(&b, 44, 32) } else { narrow(&b, 44, 32) };
        assert!(!face.is_empty());
        assert!(b[cb..].iter().all(|&x| x == 0xAA), "nothing past cbSize");
    }
    // GetMonitorInfoA, MONITORINFO and MONITORINFOEXA: cbSize, the
    // rectangles at 4 and 20, MONITORINFOF_PRIMARY at 36, the device at
    // 40; nothing past cbSize.
    assert_eq!(win(&t, op::MONITORS, &[out, 4, 0]), (1, 0));
    let h = t.mem.read_u64(out).unwrap();
    for cb in [40usize, 72] {
        fill(128);
        assert_eq!(win(&t, op::MONITOR_INFO, &[h, out, 1, cb as u64]), (1, 0));
        let b = bytes(128);
        assert_eq!(u32_at(&b, 0), cb as u32);
        assert_eq!((u32_at(&b, 12), u32_at(&b, 16)), (1920, 1080), "rcMonitor's right and bottom");
        assert_eq!(u32_at(&b, 36), 1, "primary");
        if cb == 72 {
            assert!(narrow(&b, 40, 32).starts_with(r"\\.\DISPLAY"));
        }
        assert!(b[cb..].iter().all(|&x| x == 0xAA), "nothing past cbSize");
    }
}

#[test]
fn output_faults_precede_side_effects_and_quit_is_not_a_dispatch() {
    let t = T::new("window-bad-pointers");
    let at = t.page + 0x400;
    t.mem.write(at, &[0; 96]).unwrap();
    assert_eq!(
        t.status(RawCall::new(Sysno::MinwineWindow, &[u64::from(op::QUIT), at, 0x7000_0000])),
        NtStatus::ACCESS_VIOLATION
    );
    let msg = t.page + 0x2000;
    let rec = t.page + 0x3000;
    assert_eq!(win(&t, op::PEEK, &[msg, 0, 0, 0, 1, rec]), (0, 0));
    assert_eq!(win(&t, op::REGISTER, &[0]), (0, 998));
    assert_eq!(win(&t, op::CREATE, &[u64::MAX]), (0, 998));
    assert_eq!(win(&t, op::GET, &[0]), (u64::MAX, 998));
    assert_eq!(win(&t, op::QUIT, &[99]), (0, 0));
    assert_eq!(win(&t, op::PEEK, &[msg, 0, 0xffff, 0xffff, 0, rec]), (1, 0));
    assert_eq!(win(&t, op::GET, &[msg, 0, 0xffff, 0xffff, 0, rec]), (0, 0));
    assert_eq!(t.mem.read_pod(GuestPtr::<Msg>::new(msg)).unwrap().w_param, 99);
    assert_eq!(win(&t, op::DISPATCH, &[0, 0x12, 99, 0, rec]), (0, 0));
    // A message whose parameters are pointers is never posted (run r1).
    assert_eq!(win(&t, op::POST, &[0, 0x0C, 0, 0x1000]), (0, 1159));
    // LB_DIR and CB_DIR go only with user32's own copy, whatever wParam says
    // (D1315); no other message does.
    for m in [0x18D, 0x145] {
        assert_eq!(win(&t, op::POST, &[0, m, 0x8000_0010, 0x1000]), (0, 1159));
        assert_eq!(win(&t, op::POST, &[0, m, 0x10, 0x1000, 1]), (1, 0));
        assert_eq!(win(&t, op::PEEK, &[msg, 0, m, m, 1, rec]), (1, 0));
    }
    assert_eq!(win(&t, op::POST, &[0, 0x0C, 0, 0x1000, 1]), (0, 1159));
    // Status bits: posted, then seen.
    assert_eq!(win(&t, op::POST, &[0, 0x8000, 0, 0]), (1, 0));
    assert_eq!(win(&t, op::QUEUE_STATUS, &[0x4FF]), (0x80008, 0));
    assert_eq!(win(&t, op::QUEUE_STATUS, &[0x4FF]), (0x80000, 0));
    assert_eq!(win(&t, op::QUEUE_STATUS, &[0xFFFF]), (0, 1004));
    // Timers: an id, and its WM_TIMER once due.
    assert_eq!(win(&t, op::SET_TIMER, &[0, 0, 10, 0]).1, 0);
    std::thread::sleep(std::time::Duration::from_millis(30));
    assert_eq!(win(&t, op::PEEK, &[msg, 0, 0x113, 0x113, 1, rec]), (1, 0));
}
/// M9 Task 25's operations check their arguments with Windows' errors
/// (D339 to D343): bad pointers, windows, monitors, flags and sizes. Without
/// a platform the process sees the stand-in monitor (D340).
#[test]
fn geometry_operations_check_their_arguments() {
    use nt_types::window::dpi as sel;
    let t = T::new("window-geometry-args");
    let rec = t.page + 0x3000;
    let info = t.page + 0x3100;
    let name = t.page + 0x3200;
    let bad = 0x7000_0000u64;
    let no_window = 0x4d57_0000_0001_0001u64;
    // DPI awareness (D339).
    assert_eq!(win(&t, op::DPI, &[sel::THREAD]), (0x6010, 0));
    assert_eq!(win(&t, op::DPI, &[sel::SET_THREAD, 0x1234]), (0, 87));
    assert_eq!(win(&t, op::DPI, &[sel::VALID, 0x11]), (0, 87));
    assert_eq!(win(&t, op::DPI, &[sel::EQUAL, u64::MAX - 1, 0x6011]), (1, 0));
    assert_eq!(win(&t, op::DPI, &[sel::SET_PROCESS, u64::MAX - 77]), (0, 87));
    assert_eq!(win(&t, op::DPI, &[sel::SET_PROCESS, u64::MAX - 3]), (1, 0));
    assert_eq!(win(&t, op::DPI, &[sel::SET_PROCESS, u64::MAX - 3]), (0, 5));
    assert_eq!(win(&t, op::DPI, &[sel::SET_SHCORE, 2]), (0x8007_0005, 0));
    assert_eq!(win(&t, op::DPI, &[sel::THREAD]), (0x22, 0));
    assert_eq!(win(&t, op::DPI, &[sel::WINDOW, no_window]), (0, 1400));
    // Metrics and frames (D343): the stand-in monitor is 1920 x 1080.
    assert_eq!(win(&t, op::METRICS, &[0, 0, 0]), (1920, 0));
    assert_eq!(win(&t, op::METRICS, &[200, 0, 0]), (0, 87));
    assert_eq!(win(&t, op::METRICS, &[2, 0, 1]), (0, 87));
    assert_eq!(win(&t, op::ADJUST, &[rec, 0x00CF_0000, 0, 0, 0, 1]), (0, 87));
    assert_eq!(win(&t, op::ADJUST, &[bad, 0x00CF_0000, 0, 0, 96, 1]), (0, 998));
    assert_eq!(win(&t, op::ADJUST, &[rec, 0x00CF_0000, 0, 0, 96, 1]), (1, 0));
    assert_eq!(record(&t, rec)[..4], [8, 31, 8, 8]);
    assert_eq!(win(&t, op::SPI, &[0x30, 0, 0, 0, 0, 0, 0]), (0, 998));
    assert_eq!(win(&t, op::SPI, &[0x30, 0, info, 0, 96, 1, 0]), (0, 87));
    assert_eq!(win(&t, op::SPI, &[0x1234, 0, info, 0, 0, 0, 0]), (0, 50));
    // Monitors (D340).
    assert_eq!(win(&t, op::MONITORS, &[rec, 4, 0]), (1, 0));
    let h = t.mem.read_u64(rec).unwrap();
    assert_eq!(h & !0xFFFF, 0x1_0000);
    assert_eq!(win(&t, op::MONITORS, &[bad, 4, 0]), (0, 998));
    assert_eq!(win(&t, op::MONITOR_INFO, &[h, info, 0, 39]), (0, 87));
    assert_eq!(win(&t, op::MONITOR_INFO, &[0x1234, info, 0, 40]), (0, 1461));
    assert_eq!(win(&t, op::MONITOR_INFO, &[h, bad, 0, 40]), (0, 998));
    assert_eq!(win(&t, op::MONITOR_INFO, &[h, info, 0, 104]), (1, 0));
    assert_eq!(win(&t, op::MONITOR_FROM, &[0, 10, 10, 3]), (0, 1004));
    assert_eq!(win(&t, op::MONITOR_FROM, &[0, 10, 10, 0]), (h, 0));
    assert_eq!(win(&t, op::MONITOR_FROM, &[0, (-10i64) as u64, 10, 0]), (0, 0));
    assert_eq!(win(&t, op::MONITOR_FROM, &[2, no_window, 0, 2]), (0, 1400));
    assert_eq!(win(&t, op::MONITOR_FROM, &[1, bad, 0, 2]), (0, 998));
    assert_eq!(win(&t, op::MONITOR_DPI, &[0x1234, 0]), (0x8007_0006u64 << 32, 0));
    assert_eq!(win(&t, op::MONITOR_DPI, &[h, 0]), (96, 0));
    // Display modes (D342).
    let dev: Vec<u8> = r"\\.\DISPLAY9\0".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    t.mem.write(name, &dev).unwrap();
    assert_eq!(win(&t, op::DISPLAY_SETTINGS, &[name, u64::from(u32::MAX), info, 0, 0, 0]), (0, 0));
    assert_eq!(win(&t, op::DISPLAY_SETTINGS, &[0, u64::from(u32::MAX), bad, 0, 0, 0]), (0, 998));
    assert_eq!(win(&t, op::CHANGE_DISPLAY, &[0, 0, 1, 2, 0, 0]), ((-5i64) as u64, 0));
    assert_eq!(win(&t, op::CHANGE_DISPLAY, &[0, 0, 0, 0x7FFF_FFFF, 0, 0]), (0, 87));
    assert_eq!(win(&t, op::CHANGE_DISPLAY, &[name, 0, 0, 2, 0, 0]), ((-5i64) as u64, 0));
    assert_eq!(win(&t, op::CHANGE_DISPLAY, &[0, 0, 0, 0, 0, 0]), (0, 0));
    // Geometry (D341).
    assert_eq!(win(&t, op::WINDOW_RECT, &[no_window, info]), (0, 1400));
    assert_eq!(win(&t, op::WINDOW_RECT, &[0x1_0010, bad]), (0, 998));
    assert_eq!(win(&t, op::WINDOW_RECT, &[0x1_0010, info]), (1, 0));
    assert_eq!(win(&t, op::MAP_POINTS, &[0, 0, bad, 1]), (0, 998));
    assert_eq!(win(&t, op::MAP_POINTS, &[no_window, 0, info, 1]), (0, 1400));
    assert_eq!(win(&t, op::POS_BEGIN, &[no_window, 0, 0, 0, 0, 0, 0, info, 0]), (0, 1400));
    assert_eq!(win(&t, op::POS_BEGIN, &[0x1_0010, 0, 0, 0, 0, 0, 0, info, 0]), (0, 0));
    t.mem.write(rec, &[0; 64]).unwrap();
    assert_eq!(win(&t, op::SHOW_PLAN, &[no_window, 1, rec, 0]), (0, 1400));
    assert_eq!(win(&t, op::SHOW_PLAN, &[0x1_0010, 77, rec, 0]), (0, 0));
    assert_eq!(win(&t, op::SHOW_ASYNC, &[no_window, 5]), (0, 1400));
    assert_eq!(win(&t, op::WINDOW_STATE, &[no_window, 0]), (0, 1400));
    assert_eq!(win(&t, op::WINDOW_STATE, &[0x1_0010, 1]), (0, 0));
    assert_eq!(win(&t, op::DESKTOP, &[]), (0x1_0010, 0));
    t.mem.write(info, &[0; 44]).unwrap();
    assert_eq!(win(&t, op::PLACEMENT, &[no_window, info, 1]), (0, 87));
    assert_eq!(win(&t, op::PLACEMENT, &[0x1_0010, info, 0]), (1, 0));
    assert_eq!(t.mem.read_u32(info).unwrap(), 44);
}
/// The geometry answers that write fewer slots than the record (D694's
/// shorter answers) and the monitor list (D706) write their bytes and
/// nothing else (D688 rules 10 and 13: written before they became
/// structs): ADJUST four slots, MONITORS 24 bytes an entry, SHOW_PLAN six
/// slots (slot 6, user32's MINMAXINFO address, only read), POS_DEFAULT,
/// CREATE_GEOMETRY step 2 and DPI_CHANGE their slots after a zero one, and
/// CREATE_GEOMETRY step 0 reads its two addresses.
#[test]
fn geometry_answers_write_their_slots_and_nothing_else() {
    use nt_layer::windows::ShowState;
    let t = T::new("window-geometry-answers");
    let rec = t.page + 0x3000;
    let mm = t.page + 0x3100;
    let rect = t.page + 0x3200;
    let wpos = t.page + 0x3300;
    let fill = || t.mem.write(rec, &[0xAA; 64]).unwrap();
    let slots = || record(&t, rec);
    let untouched = |from: usize| {
        let b = t.mem.read_vec(rec, 64).unwrap();
        assert!(b[from..].iter().all(|&x| x == 0xAA), "nothing written from byte {from}");
    };
    let lo_hi = |lo: i32, hi: i32| u64::from((lo as u32 & 0xFFFF) | ((hi as u32 & 0xFFFF) << 16));
    // ADJUST: the four frame thicknesses, sign-extended.
    fill();
    assert_eq!(win(&t, op::ADJUST, &[rec, 0x00CF_0000, 0, 0, 96, 1]), (1, 0));
    assert_eq!(slots()[..4], [8, 31, 8, 8]);
    untouched(32);
    // MONITORS: the handle, then the RECT; none with no capacity.
    fill();
    assert_eq!(win(&t, op::MONITORS, &[rec, 0, 0]), (1, 0));
    untouched(0);
    assert_eq!(win(&t, op::MONITORS, &[rec, 1, 0]), (1, 0));
    let monitor = slots()[0];
    assert_eq!(monitor & !0xFFFF, 0x1_0000);
    assert_eq!(t.mem.read_vec(rec + 8, 16).unwrap(), display::Rect::new(0, 0, 1920, 1080).to_bytes());
    untouched(24);
    // A window of this thread, 100 x 200 at (10, 20), its client at
    // (4, 30) to (96, 190).
    let h = live_window(&t, "geometry-answers");
    {
        let mut ui = lock(&t.rt.windows);
        let w = ui.windows.get_mut(h).unwrap();
        w.geo.rect = display::Rect::new(10, 20, 110, 220);
        w.geo.normal = w.geo.rect;
        w.geo.client = display::Rect::new(4, 30, 96, 190);
        w.geo.need_size = false;
    }
    let (mv, sz) = (lo_hi(14, 50), lo_hi(92, 160));
    // POS_DEFAULT: a zero slot, WM_MOVE's lParam, WM_SIZE's wParam and
    // lParam.
    t.mem.write(wpos, &[0; 40]).unwrap();
    fill();
    assert_eq!(win(&t, op::POS_DEFAULT, &[h, wpos, rec]), (64 | 128, 0));
    assert_eq!(slots()[..4], [0, mv, 0, sz]);
    untouched(32);
    // CREATE_GEOMETRY step 0 reads the RECT and MINMAXINFO addresses and
    // writes the window rectangle into the RECT; step 2 writes four slots,
    // all zero while the window still needs WM_SIZE.
    t.mem.write(rec, &[0xAA; 64]).unwrap();
    t.mem.write(rec, &rect.to_le_bytes()).unwrap();
    t.mem.write(rec + 8, &0u64.to_le_bytes()).unwrap();
    assert_eq!(win(&t, op::CREATE_GEOMETRY, &[h, 0, rec]), (1, 0));
    assert_eq!(slots()[..2], [rect, 0]);
    untouched(16);
    assert_eq!(t.mem.read_vec(rect, 16).unwrap(), display::Rect::new(10, 20, 110, 220).to_bytes());
    fill();
    assert_eq!(win(&t, op::CREATE_GEOMETRY, &[h, 2, rec]), (64 | 128 | 512, 0));
    assert_eq!(slots()[..4], [0, mv, 0, sz]);
    untouched(32);
    lock(&t.rt.windows).windows.get_mut(h).unwrap().geo.need_size = true;
    fill();
    assert_eq!(win(&t, op::CREATE_GEOMETRY, &[h, 2, rec]), (0, 0));
    assert_eq!(slots()[..4], [0, 0, 0, 0]);
    untouched(32);
    // SHOW_PLAN: six slots; slot 6 is read, never written. SW_SHOW of a
    // hidden window: WM_SHOWWINDOW(TRUE), then SetWindowPos(SWP_SHOWWINDOW
    // | SWP_NOMOVE | SWP_NOSIZE).
    let show_with = |minmax: u64| {
        fill();
        t.mem.write(rec + 48, &minmax.to_le_bytes()).unwrap();
    };
    show_with(0);
    assert_eq!(win(&t, op::SHOW_PLAN, &[h, 5, rec, 0]), (0, 0));
    assert_eq!(slots()[..7], [16 | 2 | 1, 0, 0, 0, 0, 0x43, 0]);
    untouched(56);
    // SW_MAXIMIZE asks for WM_GETMINMAXINFO first, then takes its answer
    // from slot 6.
    show_with(0);
    assert_eq!(win(&t, op::SHOW_PLAN, &[h, 3, rec, 0]), (0, 0));
    assert_eq!(slots()[..7], [8, 0, 0, 0, 0, 0, 0]);
    untouched(56);
    assert_eq!(win(&t, op::POS_MINMAX, &[h, mm]), (1, 0));
    show_with(mm);
    assert_eq!(win(&t, op::SHOW_PLAN, &[h, 3, rec, 0]), (0, 0));
    let s = slots();
    assert_eq!((s[0], s[5], s[6]), (16 | 2 | 1, 0x8060, mm));
    assert!(s[3] as i64 > 0 && s[4] as i64 > 0, "the maximized size: {s:?}");
    untouched(56);
    assert_eq!(lock(&t.rt.windows).windows.get(h).unwrap().geo.state, ShowState::Normal);
    // DPI_CHANGE: the window's monitor went from 192 to 96 DPI: the
    // suggested rectangle keeps its top-left and halves its size; a zero
    // slot, the new DPI, not per-monitor v2.
    {
        let mut ui = lock(&t.rt.windows);
        let w = ui.windows.get_mut(h).unwrap();
        w.geo.monitor = monitor;
        w.geo.monitor_dpi = 192;
    }
    fill();
    assert_eq!(win(&t, op::DPI_CHANGE, &[h, rect, rec]), (1, 0));
    assert_eq!(slots()[..3], [0, 96, 0]);
    untouched(24);
    assert_eq!(t.mem.read_vec(rect, 16).unwrap(), display::Rect::new(10, 20, 60, 120).to_bytes());
}

/// Expedition 33 multi-monitor regression: moving a borderless per-monitor
/// window from a 125% secondary monitor into fullscreen on a 100% primary
/// monitor updates `monitor`, queues `WM_DPICHANGED`, sends `Video::Fullscreen`
/// without a stale `Video::Resize(2048, 1152)`, drops stale `FROM_COMPOSITOR`
/// moves while fullscreen, and keeps the monitor rect on `DPI_CHANGE`.
/// D1205: a window that covers its monitor in a mode the program set is
/// fullscreen in that mode's size, whether the mode or the window came first;
/// a mode change alone touches no other window, and the output's own mode asks
/// for none.
#[test]
fn fullscreen_follows_the_mode_the_program_set() {
    use display::Rect as R;
    use display::topology::Output;
    use nt_types::window::pos;

    let t = T::new("fullscreen-mode");
    let native = Native::default();
    let trace = native.trace.clone();
    let (mut owner, client) = Owner::new(native);
    t.rt.platform.set(client.clone()).unwrap();
    let join = std::thread::spawn(move || owner.run(|| {}));
    let h = live_window(&t, "fs-mode");
    let other = live_window(&t, "beside");
    let out = Output {
        key: 3,
        name: "DP-1".into(),
        logical: R::sized(0, 0, 1920, 1080),
        usable: R::sized(0, 0, 1920, 1080),
        pixels: (1920, 1080),
        scale_milli: 1000,
        refresh_mhz: 60_000,
        primary: true,
        compositor_primary: true,
        connector: None,
        edid: None,
    };
    {
        let mut ui = lock(&t.rt.windows);
        ui.display.known = true;
        ui.display.topology.update(&[out]);
        for (id, style, r) in
            [(h, 0x9400_0000, R::sized(0, 0, 1280, 720)), (other, 0x14CF_0000, R::sized(0, 0, 800, 600))]
        {
            let w = ui.windows.get_mut(id).unwrap();
            w.style = style;
            w.visible = true;
            w.geo.rect = r;
            w.geo.normal = r;
            w.geo.client = R::sized(0, 0, r.width(), r.height());
            w.geo.asked = (r.width(), r.height());
        }
    }
    let devmode = t.page + 0x3400;
    let change = |w: u32, height: u32| {
        let dm = nt_types::abi::DevModeW {
            size: size_of::<nt_types::abi::DevModeW>() as u16,
            fields: 0x18_0000,
            pels_width: w,
            pels_height: height,
            ..Default::default()
        };
        t.mem.write(devmode, &guest_mem::to_bytes(&dm)).unwrap();
        trace.lock().unwrap().clear();
        assert_eq!(win(&t, op::CHANGE_DISPLAY, &[0, devmode, 0, 4, 0, 0]), (0, 0));
        fullscreens(&trace)
    };
    let geo = |id: u64| {
        let ui = lock(&t.rt.windows);
        let g = &ui.windows.get(id).unwrap().geo;
        (g.fullscreen, g.fullscreen_mode, g.asked)
    };
    // The window was there first: the mode makes it cover its monitor.
    assert_eq!(change(1280, 720), [(h, true, 3, Some((1280, 720)))]);
    assert_eq!(geo(h), (true, Some((1280, 720)), (1280, 720)));
    assert!(!geo(other).0);
    // The same mode again changes nothing.
    assert_eq!(change(1280, 720), []);
    // Another mode: the window still has the old size, until it is placed.
    assert_eq!(change(800, 600), []);
    assert_eq!(geo(h).1, Some((1280, 720)));
    let place = |w: i32, height: i32| {
        let (wpos, params) = (t.page + 0x3000, t.page + 0x3100);
        trace.lock().unwrap().clear();
        win(&t, op::POS_BEGIN, &[h, 0, 0, 0, w as u64, height as u64, 0x14, wpos, 0]);
        win(&t, op::POS_CALC, &[wpos, 0, params]);
        t.mem.write(params, &R::new(0, 0, w, height).to_bytes()).unwrap();
        assert_ne!(win(&t, op::POS_COMMIT, &[wpos, params]).0 & pos::CHANGED, 0);
        fullscreens(&trace)
    };
    assert_eq!(place(800, 600), [(h, true, 3, Some((800, 600)))]);
    // Back to the output's mode, and the window with it: SDL's desktop mode.
    assert_eq!(change(1920, 1080), []);
    assert_eq!(place(1920, 1080), [(h, true, 3, None)]);
    assert_eq!(geo(h), (true, None, (1920, 1080)));
    // Smaller than the monitor: no longer fullscreen.
    assert_eq!(place(640, 480), [(h, false, 0, None)]);
    assert_eq!(geo(h), (false, None, (640, 480)));

    client.stop();
    join.join().unwrap();
}

/// A fullscreen request: window, on, SDL display, mode.
type Fullscreen = (u64, bool, u32, Option<(i32, i32)>);

/// The fullscreen requests in `trace`.
fn fullscreens(trace: &std::sync::Mutex<Vec<Video>>) -> Vec<Fullscreen> {
    let commands = trace.lock().unwrap();
    commands
        .iter()
        .filter_map(|c| match c {
            Video::Fullscreen { id, on, display, mode } => Some((*id, *on, *display, *mode)),
            _ => None,
        })
        .collect()
}

#[test]
fn fullscreen_monitor_change_updates_dpi_and_drops_stale_compositor_move() {
    use display::Rect as R;
    use display::dpi::{Awareness, Context};
    use display::topology::Output;
    use nt_types::window::pos;

    let t = T::new("fullscreen-monitor-dpi");
    let native = Native::default();
    let trace = native.trace.clone();
    let (mut owner, client) = Owner::new(native);
    t.rt.platform.set(client.clone()).unwrap();
    let join = std::thread::spawn(move || owner.run(|| {}));

    let h = live_window(&t, "fs-mon");
    let primary_out = Output {
        key: 3,
        name: "DP-1".into(),
        logical: R::sized(1728, 816, 2560, 1440),
        usable: R::sized(1728, 816, 2560, 1440),
        pixels: (2560, 1440),
        scale_milli: 1000,
        refresh_mhz: 60_000,
        primary: false,
        compositor_primary: true,
        connector: None,
        edid: None,
    };
    let vertical_out = Output {
        key: 4,
        name: "DP-2".into(),
        logical: R::sized(0, 0, 1728, 3072),
        usable: R::sized(0, 0, 1728, 3072),
        pixels: (2160, 3840),
        scale_milli: 1250,
        refresh_mhz: 60_000,
        primary: false,
        compositor_primary: false,
        connector: None,
        edid: None,
    };
    let primary = {
        let mut ui = lock(&t.rt.windows);
        ui.display.known = true;
        ui.display.process.set_context(display::dpi::PER_MONITOR_AWARE_V2).unwrap();
        ui.display.topology.update(&[vertical_out, primary_out]);
        let primary = ui.display.topology.by_key(3).unwrap().handle;
        let secondary = ui.display.topology.by_key(4).unwrap().handle;
        let w = ui.windows.get_mut(h).unwrap();
        w.style = 0x9400_0000;
        w.visible = true;
        w.geo.context = Some(Context::of(Awareness::PerMonitorV2, 96));
        w.geo.rect = R::sized(-2160, -816, 2160, 3840);
        w.geo.normal = w.geo.rect;
        w.geo.client = R::sized(0, 0, 2160, 3840);
        w.geo.monitor = secondary;
        w.geo.monitor_dpi = 120;
        w.geo.asked = (1728, 3072);
        primary
    };
    trace.lock().unwrap().clear();

    // Move borderless window to cover primary (0, 0, 2560, 1440) at 100% scale.
    let wpos = t.page + 0x3000;
    let params = t.page + 0x3100;
    let rect = t.page + 0x3200;
    let rec = t.page + 0x3300;
    assert_eq!(win(&t, op::POS_BEGIN, &[h, 0, 0, 0, 2560, 1440, 0x14, wpos, 0]), (pos::CHANGING | pos::CHANGED, 0));
    assert_eq!(win(&t, op::POS_CALC, &[wpos, 0, params]), (pos::NCCALC, 0));
    t.mem.write(params, &R::new(0, 0, 2560, 1440).to_bytes()).unwrap();
    assert_eq!(win(&t, op::POS_COMMIT, &[wpos, params]), (pos::CHANGED | pos::ERASE, 0));
    {
        let ui = lock(&t.rt.windows);
        let w = ui.windows.get(h).unwrap();
        assert!(w.geo.fullscreen);
        assert_eq!(w.geo.monitor, primary);
        // A per-monitor window keeps its DPI until its WM_DPICHANGED (D340).
        assert_eq!(w.geo.monitor_dpi, 120);
        assert_eq!(w.geo.dpi_queued, 96);
        assert_eq!(w.geo.asked, (2560, 1440));
    }
    let cmds = trace.lock().unwrap().clone();
    assert!(cmds.contains(&Video::Fullscreen { id: h, on: true, display: 3, mode: None }), "{cmds:?}");
    assert!(
        !cmds.iter().any(|c| matches!(c, Video::Resize { .. })),
        "must not send stale resize on fullscreen: {cmds:?}"
    );

    // Stale compositor move (`private::GEOMETRY`: SWP_NOSIZE + FROM_COMPOSITOR)
    // is dropped while fullscreen.
    assert_eq!(
        win(&t, op::POS_BEGIN, &[h, 0, (-2160i64) as u64, (-31i64) as u64, 0, 0, 0x15, wpos, pos::FROM_COMPOSITOR]),
        (0, 0)
    );

    // The queued DPI_CHANGE on a fullscreen window suggests the monitor's
    // full rect, not a scaled-down rect that would knock it out of fullscreen.
    assert_eq!(win(&t, op::DPI_CHANGE, &[h, rect, rec]), (1, 0));
    assert_eq!(t.mem.read_vec(rect, 16).unwrap(), R::new(0, 0, 2560, 1440).to_bytes());
    {
        let ui = lock(&t.rt.windows);
        let w = ui.windows.get(h).unwrap();
        assert_eq!((w.geo.monitor_dpi, w.geo.dpi_queued), (96, 0));
    }

    client.stop();
    join.join().unwrap();
}
/// D1101: a window's show and the size a tiling compositor gives it instead
/// (OpenTTD under sway). SDL reports only sizes that change, so the size
/// asked is never reported: the compositor's is taken all the same, whether
/// it comes while SDL runs the show's commands or after them, and each later
/// one too. It is not cut by the default maximum track size, which has no
/// room for the frame around a client that fills the output; a maximum of
/// the program's own bounds it.
#[test]
fn a_shown_window_takes_the_size_the_compositor_gives_it() {
    use display::Rect as R;
    use display::dpi::{Awareness, Context};
    use display::topology::Output;
    use nt_types::window::{pos, private};
    use platform::video::WindowEvent as E;

    let t = T::new("show-compositor-size");
    t.mock();
    let native = Native::default();
    let events = native.events.clone();
    let trace = native.trace.clone();
    let place = native.place.clone();
    let (mut owner, client) = Owner::new(native);
    t.rt.platform.set(client.clone()).unwrap();
    // As the runtime's waker: events reach the windows before the command
    // whose pump brought them is answered.
    let (source, windows) = (client.clone(), t.rt.windows.clone());
    client.set_waker(Arc::new(move || {
        for e in source.drain_window_events() {
            crate::geometry::geometry_event(&mut lock(&windows), &e, 0);
        }
    }));
    let join = std::thread::spawn(move || owner.run(|| {}));
    // The thread's message queue.
    assert_eq!(win(&t, op::PEEK, &[t.page + 0x2000, 0, 0, 0, 0, t.page + 0x3300]), (0, 0));

    let (wpos, params, minmax) = (t.page + 0x3000, t.page + 0x3100, t.page + 0x3200);
    let client_of = |h: u64| {
        let ui = lock(&t.rt.windows);
        let c = ui.windows.get(h).unwrap().geo.client;
        (c.width(), c.height())
    };
    // One SetWindowPos as user32 does it, WM_NCCALCSIZE's frame 8, 31, 8, 8.
    let set_pos = |h: u64, cx: i32, cy: i32, flags: u64, how: u64, max: Option<(i32, i32)>| {
        if win(&t, op::POS_BEGIN, &[h, 0, 0, 0, cx as u64, cy as u64, flags, wpos, how]) == (0, 0) {
            return;
        }
        assert_eq!(win(&t, op::POS_MINMAX, &[h, minmax]).1, 0);
        if let Some((w, h)) = max {
            t.mem.write(minmax + 32, &[w.to_le_bytes(), h.to_le_bytes()].concat()).unwrap();
        }
        let (steps, e) = win(&t, op::POS_CALC, &[wpos, minmax, params]);
        assert_eq!(e, 0);
        let calculated = steps & pos::NCCALC != 0;
        if calculated {
            let b = t.mem.read_vec(params, 16).unwrap();
            let v = |i: usize| i32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap());
            t.mem.write(params, &R::new(v(0) + 8, v(1) + 31, v(2) - 8, v(3) - 8).to_bytes()).unwrap();
        }
        assert_eq!(win(&t, op::POS_COMMIT, &[wpos, if calculated { params } else { 0 }]).1, 0);
    };
    // How many sizes are queued as geometry work (the work reads the size
    // itself when it runs).
    let work = || {
        let mut ui = lock(&t.rt.windows);
        let ui = &mut *ui;
        let mut sizes = 0;
        while let nt_layer::messages::Next::Sent(id, e) =
            ui.queues.next(t.rt.ctx.tid, Default::default(), true, u32::MAX, 1000, &ui.windows, &|_| true)
        {
            sizes += i32::from(e.message == private::SIZE);
            ui.queues.received(t.rt.ctx.tid, id, 0, 1000);
        }
        sizes
    };
    // A size of the compositor's: SDL holds it and reports it at the pump of
    // the next command.
    let configure = |h: u64, sizes: &[(i32, i32)]| {
        *place.lock().unwrap() = sizes.last().copied();
        events.lock().unwrap().extend(sizes.iter().map(|&(w, ht)| E::Size(h, w, ht, w, ht)));
    };
    let hidden = |name: &str| {
        let h = live_window(&t, name);
        let mut ui = lock(&t.rt.windows);
        ui.display.known = true;
        let _ = ui.display.process.set_context(display::dpi::PER_MONITOR_AWARE_V2);
        ui.display.topology.update(&[Output {
            key: 1,
            name: "HEADLESS-1".into(),
            logical: R::sized(0, 0, 1280, 800),
            usable: R::sized(0, 0, 1280, 800),
            pixels: (1280, 800),
            scale_milli: 1000,
            refresh_mhz: 60_000,
            primary: true,
            compositor_primary: false,
            connector: None,
            edid: None,
        }]);
        let monitor = ui.display.topology.by_key(1).unwrap().handle;
        let w = ui.windows.get_mut(h).unwrap();
        w.style = 0x00CF_0000;
        w.visible = false;
        w.geo.context = Some(Context::of(Awareness::PerMonitorV2, 96));
        w.geo.rect = R::sized(0, 0, 976, 639);
        w.geo.normal = w.geo.rect;
        w.geo.client = R::sized(8, 31, 960, 600);
        w.geo.monitor = monitor;
        w.geo.monitor_dpi = 96;
        w.geo.need_size = false;
        w.geo.asked = (960, 600);
        h
    };
    let show = |h: u64| set_pos(h, 0, 0, 0x43, 0, None);
    let answer = |h: u64, max| set_pos(h, 0, 0, 0x14, pos::FROM_COMPOSITOR, max);

    // The compositor's size comes with the show's commands.
    let h = hidden("tiled-during");
    configure(h, &[(1280, 800), (1280, 800)]);
    show(h);
    assert_eq!(work(), 1, "one SetWindowPos with the size that came with the show");
    answer(h, None);
    assert_eq!(client_of(h), (1280, 800), "the client is the compositor's, not cut by the track size");
    assert_eq!(work(), 0);

    // It comes after them, in the first report there is.
    let h = hidden("tiled-after");
    configure(h, &[]);
    show(h);
    assert_eq!(work(), 0);
    for size in [(1280, 800), (1600, 900), (1920, 1080), (1280, 800)] {
        configure(h, &[size]);
        // Any command: its pump reports the size.
        let c = platform::service::Command::Window(Video::Place { id: h });
        client.submit(client.generation(), c).unwrap().wait(std::time::Duration::from_secs(10)).unwrap();
        assert_eq!(work(), 1, "{size:?} is work for the window");
        answer(h, None);
        assert_eq!(client_of(h), size);
        assert_eq!(work(), 0);
    }

    // A late answer to a size the program has replaced since: the window goes
    // to the last one (D1205).
    let h = hidden("late-answer");
    configure(h, &[]);
    show(h);
    set_pos(h, 816, 639, 0x16, 0, None);
    set_pos(h, 416, 339, 0x16, 0, None);
    assert_eq!((client_of(h), work()), ((400, 300), 0));
    // SDL's own two, then the compositor's for the first.
    configure(h, &[(800, 600), (400, 300), (800, 600)]);
    let c = platform::service::Command::Window(Video::Place { id: h });
    client.submit(client.generation(), c).unwrap().wait(std::time::Duration::from_secs(10)).unwrap();
    assert_eq!(work(), 1);
    answer(h, None);
    assert_eq!(client_of(h), (400, 300));
    assert!(matches!(trace.lock().unwrap().last(), Some(Video::Resize { id, width: 400, height: 300 }) if *id == h));

    // SDL's own steps to the size asked are none.
    let h = hidden("own-steps");
    configure(h, &[(1, 1), (960, 600)]);
    show(h);
    assert_eq!(work(), 0);
    assert_eq!(client_of(h), (960, 600));

    // The program's own maximum still bounds the window.
    let h = hidden("own-maximum");
    configure(h, &[(1280, 800)]);
    show(h);
    assert_eq!(work(), 1);
    answer(h, Some((1016, 739)));
    assert_eq!(client_of(h), (1000, 700));

    client.stop();
    join.join().unwrap();
}
/// M9 Task 04 follow-up's operations (D344) on bad windows, the desktop
/// window and bad pointers: Windows' errors, IsWindow's untouched error.
#[test]
fn state_text_and_parent_operations_check_their_arguments() {
    use nt_types::window::{query as q, text as tx};
    let t = T::new("window-state-args");
    let desk = 0x1_0010u64;
    let no_window = 0x4d57_0000_0001_0001u64;
    let buf = t.page + 0x3000;
    // IsWindow never sets an error; the others ERROR_INVALID_WINDOW_HANDLE.
    assert_eq!(win(&t, op::QUERY, &[no_window, q::IS_WINDOW]), (0, 0));
    assert_eq!(win(&t, op::QUERY, &[0, q::IS_WINDOW]), (0, 0));
    for which in [q::VISIBLE, q::ENABLED, q::THREAD, q::PROCESS, q::PARENT] {
        assert_eq!(win(&t, op::QUERY, &[no_window, which]), (0, 1400), "selector {which}");
    }
    assert_eq!(win(&t, op::QUERY, &[no_window, 99]), (0, 1400));
    // The desktop window: a window, visible, enabled, no owner or parent.
    assert_eq!(win(&t, op::QUERY, &[desk, q::IS_WINDOW]), (1, 0));
    assert_eq!(win(&t, op::QUERY, &[desk, q::VISIBLE]), (1, 0));
    assert_eq!(win(&t, op::QUERY, &[desk, q::ENABLED]), (1, 0));
    assert_eq!(win(&t, op::QUERY, &[desk, q::THREAD]), (0, 0));
    assert_eq!(win(&t, op::QUERY, &[desk, q::PARENT]), (0, 0));
    assert_eq!(win(&t, op::ENABLE, &[no_window, 0]), (0, 1400));
    assert_eq!(win(&t, op::TEXT, &[no_window, tx::SET, 0]), (0, 1400));
    assert_eq!(win(&t, op::TEXT, &[no_window, tx::GET, buf, 10]), (0, 1400));
    assert_eq!(win(&t, op::TEXT, &[no_window, tx::LENGTH]), (0, 1400));
    // A bad text pointer is refused before any window is looked at.
    assert_eq!(win(&t, op::TEXT, &[no_window, tx::SET, 0x7000_0000]), (0, 998));
    assert_eq!(win(&t, op::TEXT, &[no_window, 7]), (0, 87));
    // SetParent: the desktop window answers NULL with no error.
    assert_eq!(win(&t, op::SET_PARENT, &[desk, 0]), (0, 0));
    assert_eq!(win(&t, op::SET_PARENT, &[no_window, 0]), (0, 1400));
    // SetClassLongPtr: the desktop's class is not the process's; a bad window.
    assert_eq!(win(&t, op::CLASS_LONG, &[desk, (-26i64) as u64, 1, 0, 8, 0]), (0, 5));
    assert_eq!(win(&t, op::CLASS_LONG, &[no_window, (-26i64) as u64, 1, 0, 8, 0]), (0, 1400));
    assert_eq!(win(&t, op::CLASS_LONG, &[no_window, (-24i64) as u64, 1, 0, 4, 0]), (0, 1413));
}
/// M9 Task 26's operations (D366 to D401) on bad windows, handles,
/// selectors and pointers: Windows' errors where native run r3 shows them
/// (act-setforeground-null 1400, own-classname-zero 122,
/// cb-formatname-predefined 87, caret-destroy-none 5), a bad plan or
/// output pointer refused before any change.
#[test]
fn task_26_operations_check_their_arguments() {
    use nt_types::window::{
        class as cl, clipboard as cb, cursor as cu, focus as f, gdi_text as gt, menu as mn, prop as pr,
        relation as rel, scroll as sc,
    };
    let t = T::new("window-task26-args");
    let desk = 0x1_0010u64;
    let no_window = 0x4d57_0000_0001_0001u64;
    let buf = t.page + 0x3000;
    let plan = t.page + 0x3100;
    let bad = 0x7000_0000u64;
    let name: Vec<u8> = "Zz\0".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    t.mem.write(buf, &name).unwrap();
    // Activation, focus and capture (D367).
    assert_eq!(win(&t, op::FOCUS, &[f::GET_ACTIVE]), (0, 0));
    assert_eq!(win(&t, op::FOCUS, &[f::SET_ACTIVE, no_window, plan]), (0, 1400));
    assert_eq!(win(&t, op::FOCUS, &[f::SET_ACTIVE, no_window, bad]), (0, 998));
    assert_eq!(win(&t, op::FOCUS, &[f::SET_FOCUS, no_window, plan]), (0, 1400));
    assert_eq!(win(&t, op::FOCUS, &[f::SET_FOCUS, 0, plan]), (0, 0));
    assert_eq!(win(&t, op::FOCUS, &[f::SET_FOREGROUND, 0, plan, 0]), (0, 1400));
    assert_eq!(win(&t, op::FOCUS, &[f::SET_FOREGROUND, no_window, plan, 0]), (0, 1400));
    assert_eq!(win(&t, op::FOCUS, &[f::SET_CAPTURE, no_window, plan]), (0, 1400));
    assert_eq!(win(&t, op::FOCUS, &[f::ATTACH, 0, 0, 1]), (0, 87));
    assert_eq!(win(&t, op::FOCUS, &[f::NEXT, 12345, buf, plan]), (0, 0));
    assert_eq!(win(&t, op::FOCUS, &[f::LOCK_UPDATE, 0]), (0, 87));
    assert_eq!(win(&t, op::FOCUS, &[f::LOCK_UPDATE, no_window]), (0, 1400));
    assert_eq!(win(&t, op::FOCUS, &[99]), (0, 87));
    // The window tree (D366).
    assert_eq!(win(&t, op::RELATION, &[no_window, rel::GET_WINDOW, 0]), (0, 1400));
    assert_eq!(win(&t, op::RELATION, &[desk, rel::TOP_LEVEL, 999, buf, 4]), (0, 87));
    assert_eq!(win(&t, op::RELATION, &[no_window, rel::CHILDREN, buf, 4]), (0, 1400));
    assert_eq!(win(&t, op::RELATION, &[no_window, rel::IS_CHILD, desk]), (0, 1400));
    assert_eq!(win(&t, op::RELATION, &[0, rel::FROM_DC, 0x1234]), (0, 0));
    assert_eq!(win(&t, op::RELATION, &[desk, 99]), (0, 87));
    // Properties: the desktop window has its own (D366).
    assert_eq!(win(&t, op::PROP, &[no_window, pr::SET, buf, 5, 0]), (0, 1400));
    assert_eq!(win(&t, op::PROP, &[no_window, pr::SET, bad, 5, 0]), (0, 998));
    assert_eq!(win(&t, op::PROP, &[desk, pr::SET, buf, 5, 0]), (1, 0));
    assert_eq!(win(&t, op::PROP, &[desk, pr::GET, buf, 0, 0]), (5, 0));
    assert_eq!(win(&t, op::PROP, &[desk, 99, buf, 0, 0]), (0, 87));
    // Class names: the desktop's is #32769.
    assert_eq!(win(&t, op::CLASS, &[cl::NAME, no_window, buf, 10]), (0, 1400));
    assert_eq!(win(&t, op::CLASS, &[cl::NAME, desk, buf, 0]), (0, 122));
    assert_eq!(win(&t, op::CLASS, &[cl::NAME, desk, bad, 10]), (0, 998));
    assert_eq!(win(&t, op::CLASS, &[cl::NAME, desk, buf, 10]), (6, 0));
    assert_eq!(win(&t, op::CLASS, &[99]), (0, 87));
    // Cursors, icons and the caret (D369).
    assert_ne!(win(&t, op::CURSOR, &[cu::SYSTEM, 0, 32512]).0, 0);
    assert_eq!(win(&t, op::CURSOR, &[cu::SYSTEM, 0, 1]), (0, 1814));
    assert_eq!(win(&t, op::CURSOR, &[cu::VALID, 0x1234]), (0, 0));
    assert_eq!(win(&t, op::CURSOR, &[cu::DESTROY, 0x1234]), (0, 1402));
    assert_eq!(win(&t, op::CURSOR, &[cu::INFO, 0x1234, bad]), (0, 1402));
    assert_eq!(win(&t, op::CURSOR, &[cu::WINDOW_ICON, no_window, 1, 0, 0]), (0, 1400));
    assert_eq!(win(&t, op::CURSOR, &[cu::CARET_CREATE, no_window, 0, 2, 10]), (0, 1400));
    assert_eq!(win(&t, op::CURSOR, &[cu::CARET_GET_POS, bad]), (0, 998));
    assert_eq!(win(&t, op::CURSOR, &[cu::CARET_DESTROY]), (0, 5));
    assert_eq!(win(&t, op::CURSOR, &[99]), (0, 87));
    // The clipboard (D368): closed, ERROR_CLIPBOARD_NOT_OPEN.
    assert_eq!(win(&t, op::CLIPBOARD, &[cb::CLOSE]), (0, 1418));
    assert_eq!(win(&t, op::CLIPBOARD, &[cb::EMPTY, buf, 4]), (0, 1418));
    assert_eq!(win(&t, op::CLIPBOARD, &[cb::SET, 13, 0x1234, plan]), (0, 1418));
    assert_eq!(win(&t, op::CLIPBOARD, &[cb::ENUM, 0]), (0, 1418));
    assert_eq!(win(&t, op::CLIPBOARD, &[cb::OPEN, no_window]), (0, 1400));
    assert_eq!(win(&t, op::CLIPBOARD, &[cb::REGISTER, bad]), (0, 998));
    assert_eq!(win(&t, op::CLIPBOARD, &[cb::FORMAT_NAME, 1, buf, 10]), (0, 87));
    assert_eq!(win(&t, op::CLIPBOARD, &[99]), (0, 87));
    // Menus (D370): ERROR_INVALID_MENU_HANDLE.
    assert_eq!(win(&t, op::MENU, &[mn::IS, 0x1234]), (0, 1401));
    assert_eq!(win(&t, op::MENU, &[mn::DESTROY, 0x1234]), (0, 1401));
    assert_eq!(win(&t, op::MENU, &[mn::COUNT, 0x1234]), (0, 1401));
    assert_eq!(win(&t, op::MENU, &[mn::GET_MENU, no_window]), (0, 1400));
    assert_eq!(win(&t, op::MENU, &[mn::LOAD, bad, 64]), (0, 998));
    assert_eq!(win(&t, op::MENU, &[99]), (0, 87));
    // Text output (D385).
    assert_eq!(win(&t, op::GDI_TEXT, &[gt::STATE, 0x1234, 0, 0, 0]), (0, 6));
    assert_eq!(win(&t, op::GDI_TEXT, &[gt::METRICS, 0x1234, buf, 0]), (0, 6));
    assert_eq!(win(&t, op::GDI_TEXT, &[gt::CREATE_FONT, bad]), (0, 998));
    assert_eq!(win(&t, op::GDI_TEXT, &[gt::ENUM, bad, buf, 1, 0, 0]), (0, 998));
    // EnumFontFamiliesW's records: counted with no room, then one written.
    let (n, e) = win(&t, op::GDI_TEXT, &[gt::ENUM, 0, 0, 0, 0, 0]);
    assert_eq!(e, 0);
    assert!(n > 0, "the host has no fonts installed");
    assert_eq!(win(&t, op::GDI_TEXT, &[gt::ENUM, 0, buf, 1, 0, 0]), (n, 0));
    let first = t.mem.read_vec(buf, gt::ENUM_RECORD as usize).unwrap();
    assert!(i32::from_le_bytes(first[..4].try_into().unwrap()) > 0, "lfHeight");
    assert_ne!(&first[28..30], &[0, 0], "a face name");
    assert_ne!(&first[284..286], &[0, 0], "elfScript");
    let ntm = gt::ENUM_METRICS as usize;
    assert_eq!(first[..4], first[ntm..ntm + 4], "lfHeight is tmHeight");
    assert_eq!(win(&t, op::GDI_TEXT, &[gt::ENUM, 0, bad, 1, 0, 0]), (0, 998));
    // ExW: DEFAULT_CHARSET (1) lists each charset, so at least as many.
    let (every, e) = win(&t, op::GDI_TEXT, &[gt::ENUM, 0, 0, 0, 1, 1]);
    assert_eq!(e, 0);
    assert!(every >= n);
    let (ansi, _) = win(&t, op::GDI_TEXT, &[gt::ENUM, 0, buf, 1, 1, 0]);
    if ansi > 0 {
        assert_eq!(t.mem.read_vec(buf + 23, 1).unwrap(), [0], "lfCharSet ANSI_CHARSET");
    }
    assert_eq!(win(&t, op::GDI_TEXT, &[99]), (0, 87));
    // Scroll bars (D395) and the keyboard-cue state (D397).
    assert_eq!(win(&t, op::SCROLL, &[sc::INFO, no_window, 0, buf]), (0, 1400));
    assert_eq!(win(&t, op::SCROLL, &[99]), (0, 87));
    assert_eq!(win(&t, op::UI_STATE, &[no_window, 0, 0]), (0, 1400));
}
/// M9 Task 27's operation 104 (D406): key-state selectors with Windows'
/// errors, a bad buffer ERROR_NOACCESS.
#[test]
fn task_27_key_state_operations() {
    use nt_types::window::keyboard as kb;
    let t = T::new("window-task27-keys");
    let buf = t.page + 0x3000;
    let bad = 0x7000_0000u64;
    assert_eq!(win(&t, op::KEYBOARD, &[kb::GET_KEY_STATE, 0x41]), (0, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::GET_KEY_STATE, u64::MAX]), (0, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::GET_KEY_STATE, 256]), (0, 0));
    // SetKeyboardState replaces the caller's array; GetKeyState and
    // GetKeyboardState read it back; the asynchronous state stays.
    let mut keys = [0u8; 256];
    keys[0x41] = 0x81;
    keys[0x14] = 0x01;
    t.mem.write(buf, &keys).unwrap();
    assert_eq!(win(&t, op::KEYBOARD, &[kb::SET_STATE, buf]), (1, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::GET_KEY_STATE, 0x41]), (0x81, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::GET_KEY_STATE, 0x14]), (0x01, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::GET_ASYNC, 0x41]), (0, 0));
    t.mem.write(buf, &[0u8; 256]).unwrap();
    assert_eq!(win(&t, op::KEYBOARD, &[kb::GET_STATE, buf]), (1, 0));
    assert_eq!(t.mem.read_vec(buf, 256).unwrap(), keys.to_vec());
    assert_eq!(win(&t, op::KEYBOARD, &[kb::GET_STATE, bad]), (0, 998));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::SET_STATE, bad]), (0, 998));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::GET_KEY_STATE, 0x41]), (0x81, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[99]), (0, 87));
}
/// Operation 105 (D409, D416): run r2's `acc-*` answers through the
/// bridge; TranslateAccelerator itself is user32's.
#[test]
fn task_27_accelerator_operations() {
    use nt_types::window::accel as ac;
    let t = T::new("window-task27-accel");
    let (buf, out) = (t.page + 0x3000, t.page + 0x3400);
    let bad = 0x7000_0000u64;
    // r2 acc-copy: fVirt, key, cmd as given, 0x41 included.
    let entries: [(u8, u16, u16); 3] = [(0x09, 0x53, 0x64), (0x41, 0x75, 0x6E), (0x11, 0x73, 0xF060)];
    let bytes: Vec<u8> =
        entries.iter().flat_map(|&(v, k, c)| [v, 0, k as u8, (k >> 8) as u8, c as u8, (c >> 8) as u8]).collect();
    t.mem.write(buf, &bytes).unwrap();
    assert_eq!(win(&t, op::ACCEL, &[ac::CREATE, buf, 0]), (0, 87), "r2 acc-create-0");
    assert_eq!(win(&t, op::ACCEL, &[ac::CREATE, buf, u64::from(u32::MAX)]), (0, 87), "r2 acc-create-negative");
    assert_eq!(win(&t, op::ACCEL, &[ac::CREATE, bad, 3]), (0, 998));
    let (h, e) = win(&t, op::ACCEL, &[ac::CREATE, buf, 3]);
    assert!(h != 0 && e == 0);
    assert_eq!(win(&t, op::ACCEL, &[ac::COPY, h, 0, 0]), (3, 0), "r2 acc-count");
    assert_eq!(win(&t, op::ACCEL, &[ac::COPY, h, out, 16]), (3, 0));
    assert_eq!(t.mem.read_vec(out, 18).unwrap(), bytes);
    assert_eq!(win(&t, op::ACCEL, &[ac::COPY, h, out, 0]), (0, 0), "r2 acc-copy-0-buffer");
    assert_eq!(win(&t, op::ACCEL, &[ac::COPY, h, out, 2]), (2, 0));
    assert_eq!(win(&t, op::ACCEL, &[ac::COPY, 0, 0, 0]), (0, 1403), "r2 ta-null-table");
    assert_eq!(win(&t, op::ACCEL, &[ac::COPY, 0x1234_5678, 0, 0]), (0, 1403), "r2 ta-bad-table");
    assert_eq!(win(&t, op::ACCEL, &[ac::DESTROY, h]), (1, 0));
    assert_eq!(win(&t, op::ACCEL, &[ac::DESTROY, h]), (0, 1403), "r2 acc-destroy-again");
    assert_eq!(win(&t, op::ACCEL, &[ac::DESTROY, 0]), (0, 1403), "r2 acc-destroy-null");
    assert_eq!(win(&t, op::ACCEL, &[ac::COPY, h, 0, 0]), (0, 1403), "r2 acc-copy-destroyed");
    // An RT_ACCELERATOR resource: the same table while it lives.
    let res: Vec<u8> =
        [[0x09u16, 0x53, 100, 0], [0x81, 0x74, 101, 0]].iter().flatten().flat_map(|w| w.to_le_bytes()).collect();
    t.mem.write(buf, &res).unwrap();
    let (l, e) = win(&t, op::ACCEL, &[ac::LOAD, buf, 16]);
    assert!(l != 0 && e == 0);
    assert_eq!(win(&t, op::ACCEL, &[ac::LOAD, buf, 16]), (l, 0));
    assert_eq!(win(&t, op::ACCEL, &[ac::COPY, l, 0, 0]), (2, 0));
    assert_eq!(win(&t, op::ACCEL, &[ac::LOAD, buf, 0]), (l, 0), "remembered by address");
    assert_eq!(win(&t, op::ACCEL, &[ac::LOAD, buf + 0x100, 0]), (0, 1812));
    assert_eq!(win(&t, op::ACCEL, &[99]), (0, 87));
}
/// A live window of the test thread, made directly in the table.
fn live_window(t: &T, name: &str) -> u64 {
    let mut ui = lock(&t.rt.windows);
    let class = nt_layer::windows::Class {
        pid: t.rt.ctx.pid,
        instance: 1,
        name: name.into(),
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
    let h = ui.windows.reserve(atom, t.rt.ctx, 0, 0, 0, 10, 10).unwrap();
    ui.windows.get_mut(h).unwrap().phase = nt_layer::windows::Phase::Live;
    h
}

/// Operation 106 (D410, D417): run r2's `imm-*` answers through the bridge;
/// imm32 sends the messages.
#[test]
fn task_27_input_context_operations() {
    use nt_types::window::imm as im;
    let t = T::new("window-task27-imm");
    let (buf, block) = (t.page + 0x3000, t.page + 0x3400);
    let a = live_window(&t, "ima");
    let b = live_window(&t, "imb");
    assert_eq!(win(&t, op::IMM, &[im::GET_CONTEXT, 0]), (0, 0), "r2 imm-getcontext-null");
    assert_eq!(win(&t, op::IMM, &[im::GET_CONTEXT, 0x1234_5678]), (0, 1400), "r2 imm-getcontext-bad");
    let (c, e) = win(&t, op::IMM, &[im::GET_CONTEXT, a]);
    assert!(c != 0 && e == 0);
    assert_eq!(win(&t, op::IMM, &[im::GET_CONTEXT, b]), (c, 0), "r2 imm-getcontext-b same");
    // The initial INPUTCONTEXT (r2 imm-ictx), locked twice into one block.
    assert_eq!(win(&t, op::IMM, &[im::LOCK, c, block]), (block, 0));
    assert_eq!(win(&t, op::IMM, &[im::LOCK, c, buf]), (block, 0), "the first lock's block");
    assert_eq!(win(&t, op::IMM, &[im::LOCK_COUNT, c]), (2, 0));
    let d = || t.mem.read_pod(GuestPtr::<InputContext>::new(block)).unwrap();
    let ic = d();
    let words = (ic.open, ic.conversion, ic.sentence, ic.font.height, ic.cand_form[0].index, ic.init);
    assert_eq!(words, (0, 1, 8, 16, u32::MAX, 0xA));
    // A change while locked is written into the block (D417).
    assert_eq!(win(&t, op::IMM, &[im::SET_CONVERSION, c, 9, 8]), (1 | 1 << 6, 0), "r2 imm-conv-set-trace");
    assert_eq!(d().conversion, 9);
    assert_eq!(win(&t, op::IMM, &[im::UNLOCK, c]), (1, 0));
    assert_eq!(win(&t, op::IMM, &[im::UNLOCK, c]), (block, 0), "the block to free");
    assert_eq!(win(&t, op::IMM, &[im::UNLOCK, c]), (0, 0), "not locked");
    // Forms: unset, then kept as given.
    assert_eq!(win(&t, op::IMM, &[im::GET_COMP_FORM, c, buf]), (0, 0), "r2 imm-compwin-get-initial");
    t.mem.write(buf, &[0x34, 0x12, 0, 0, 10, 0, 0, 0, 20, 0, 0, 0]).unwrap();
    assert_eq!(win(&t, op::IMM, &[im::SET_COMP_FORM, c, buf]), (1 | 1 << 0xB, 0));
    let got = GuestPtr::<CompositionForm>::new(buf + 0x100);
    assert_eq!(win(&t, op::IMM, &[im::GET_COMP_FORM, c, got.addr()]), (1, 0));
    assert_eq!(t.mem.read_pod(field!(got, CompositionForm.style)).unwrap(), 0x1234, "r2 imm-compwin-after-bad-style");
    t.mem.write(buf, &[4, 0, 0, 0]).unwrap();
    assert_eq!(win(&t, op::IMM, &[im::SET_CAND_FORM, c, buf]), (0, 0), "r2 imm-candwin-set-4");
    assert_eq!(win(&t, op::IMM, &[im::GET_CAND_FORM, c, 4, buf]), (1, 0), "r2 imm-candwin-get-4");
    assert_eq!(win(&t, op::IMM, &[im::GET_CAND_FORM, c, 1, buf]), (0, 0), "r2 imm-candwin-get-1-unset");
    assert_eq!(win(&t, op::IMM, &[im::GET_STATUS, c, buf]), (0, 0), "r2 imm-status-get");
    assert_eq!(win(&t, op::IMM, &[im::SET_OPEN, c, 1]), (1 | 1 << 8, 0));
    assert_eq!(win(&t, op::IMM, &[im::SET_OPEN, c, 1]), (1, 0), "unchanged: no notification");
    // Strings with no composition (r2 imm-compstr-*).
    assert_eq!(win(&t, op::IMM, &[im::GET_STRING, c, 0x8, 0, 0]), (0, 0));
    assert_eq!(win(&t, op::IMM, &[im::GET_STRING, c, 0x12345, buf, 64]), ((-2i64) as u64, 0));
    assert_eq!(win(&t, op::IMM, &[im::GET_STRING, 0, 0x8, buf, 64]), (0, 6));
    // Associations (r2 imm-associate-*).
    let (n, _) = win(&t, op::IMM, &[im::CREATE]);
    assert_eq!(win(&t, op::IMM, &[im::ASSOCIATE, a, n, 0]), (c, 0), "r2 imm-associate-old default");
    assert_eq!(win(&t, op::IMM, &[im::GET_CONTEXT, a]), (n, 0));
    assert_eq!(win(&t, op::IMM, &[im::ASSOCIATE, a, 0, 0]), (n, 0));
    assert_eq!(win(&t, op::IMM, &[im::GET_CONTEXT, a]), (0, 0), "r2 imm-associate-null-get zero");
    assert_eq!(win(&t, op::IMM, &[im::ASSOCIATE, a, 0, 1]), (0, 0), "IACE_DEFAULT");
    assert_eq!(win(&t, op::IMM, &[im::GET_CONTEXT, a]), (c, 0));
    assert_eq!(win(&t, op::IMM, &[im::ASSOCIATE, 0x1234_5678, n, 0]), (0, 1400));
    assert_eq!(win(&t, op::IMM, &[im::ASSOCIATE, a, 0x1234_5678, 0]), (0, 6));
    assert_eq!(win(&t, op::IMM, &[im::DESTROY, n]), (1, 0));
    assert_eq!(win(&t, op::IMM, &[im::DESTROY, n]), (0, 6), "r2 imm-destroy-again");
    assert_eq!(win(&t, op::IMM, &[im::DESTROY, c]), (0, 0), "r2 imm-destroy-default");
    // Bad pointers, before any change (the close-out's argument checks).
    let bad = 0x7000_0000u64;
    for (sel, args) in [
        (im::GET_COMP_FORM, vec![c, bad]),
        (im::SET_COMP_FORM, vec![c, bad]),
        (im::SET_CAND_FORM, vec![c, bad]),
        (im::GET_FONT, vec![c, bad]),
        (im::SET_FONT, vec![c, bad]),
        (im::SET_STATUS, vec![c, bad]),
    ] {
        let mut v = vec![sel];
        v.extend(args);
        assert_eq!(win(&t, op::IMM, &v), (0, 998), "selector {sel}");
    }
    assert_eq!(win(&t, op::IMM, &[99]), (0, 87));
}

/// The caret's drawing record and CreateDIBSection's prepare answer write
/// their bytes and nothing else (D706; D688 rules 10 and 13, written before
/// they became structs): CARET_INVERT five slots, the window then the
/// rectangle sign-extended (a zero width as 1), whether or not the caret
/// flips; GDI_DIB_PREPARE two slots on success and only the flags slot on a
/// refusal.
#[test]
fn caret_and_dib_prepare_records_write_their_bytes() {
    use nt_types::window::cursor as cu;
    let t = T::new("window-small-records");
    let rec = t.page + 0x3000;
    let info = t.page + 0x3100;
    let fill = || t.mem.write(rec, &[0xAA; 64]).unwrap();
    let untouched = |from: usize| {
        let b = t.mem.read_vec(rec, 64).unwrap();
        assert!(b[from..].iter().all(|&x| x == 0xAA), "nothing written from byte {from}");
    };
    let h = live_window(&t, "caret-records");
    assert_eq!(win(&t, op::CURSOR, &[cu::CARET_CREATE, h, 0, 0, 10]), (1, 0));
    assert_eq!(win(&t, op::CURSOR, &[cu::CARET_SET_POS, (-3i64) as u64, 7]), (1, 0));
    assert_eq!(win(&t, op::CURSOR, &[cu::CARET_SHOW, h, 1]), (1, 0));
    let caret = [h, (-3i64) as u64, 7, 1, 10];
    // Drawn: it flips.
    fill();
    assert_eq!(win(&t, op::CURSOR, &[cu::CARET_INVERT, 2, 0, rec]), (1, 0));
    assert_eq!(record(&t, rec)[..5], caret);
    untouched(40);
    // Drawn already: no flip, the same record.
    fill();
    assert_eq!(win(&t, op::CURSOR, &[cu::CARET_INVERT, 2, 0, rec]), (0, 0));
    assert_eq!(record(&t, rec)[..5], caret);
    untouched(40);
    // A 4 x 2 32-bpp BITMAPINFOHEADER: 32 bytes of bits, no flags.
    let mut header = [0u8; 40];
    header[0..4].copy_from_slice(&40u32.to_le_bytes());
    header[4..8].copy_from_slice(&4i32.to_le_bytes());
    header[8..12].copy_from_slice(&2i32.to_le_bytes());
    header[12..14].copy_from_slice(&1u16.to_le_bytes());
    header[14..16].copy_from_slice(&32u16.to_le_bytes());
    t.mem.write(info, &header).unwrap();
    fill();
    assert_eq!(win(&t, op::GDI_DIB_PREPARE, &[0, info, 0, rec]), (1, 0));
    assert_eq!(record(&t, rec)[..2], [32, 0]);
    untouched(16);
    // BI_JPEG: refused, *ppvBits left alone (flags bit 0), written alone.
    header[14..16].copy_from_slice(&0u16.to_le_bytes());
    header[16..20].copy_from_slice(&4u32.to_le_bytes());
    t.mem.write(info, &header).unwrap();
    fill();
    assert_eq!(win(&t, op::GDI_DIB_PREPARE, &[0, info, 0, rec]), (0, 87));
    assert_eq!(t.mem.read_vec(rec, 8).unwrap(), [0xAA; 8]);
    assert_eq!(record(&t, rec)[1], 1);
    untouched(16);
}

/// Operation 106's TAKE and END (D418): a composition SDL gave, taken in
/// order with its strings, and ImmNotifyIME's end of a running one.
#[test]
fn task_27_composition_operations() {
    use nt_types::window::imm as im;
    let t = T::new("window-task27-composition");
    let rec = t.page + 0x3000;
    let a = live_window(&t, "ca");
    let tid = t.rt.ctx.tid;
    {
        let mut ui = lock(&t.rt.windows);
        ui.imm.editing(a, tid, "ni", 2, 0);
        ui.imm.batch_end();
    }
    let (c, _) = win(&t, op::IMM, &[im::GET_CONTEXT, a]);
    let mut got = Vec::new();
    while win(&t, op::IMM, &[im::TAKE, rec]) == (1, 0) {
        let e = t.mem.read_pod(GuestPtr::<ImeEvent>::new(rec)).unwrap();
        got.push((e.hwnd, e.message, e.wparam, e.lparam));
        if e.message == 0x10F {
            // The strings are the context's once taken.
            assert_eq!(win(&t, op::IMM, &[im::GET_STRING, c, 0x8, 0, 0]), (4, 0));
            assert_eq!(win(&t, op::IMM, &[im::GET_STRING, c, 0x80, 0, 0]), (2, 0), "GCS_CURSORPOS");
        }
    }
    assert_eq!(got, vec![(a, 0x10D, 0, 0), (a, 0x10F, u64::from(b'i'), 0x1B8)]);
    // ImmNotifyIME(CPS_COMPLETE): the result is the composition string.
    assert_eq!(win(&t, op::IMM, &[im::END, c, 1]), (1 + u64::from(b'n'), 0));
    assert_eq!(win(&t, op::IMM, &[im::GET_STRING, c, 0x800, 0, 0]), (4, 0), "GCS_RESULTSTR");
    assert_eq!(win(&t, op::IMM, &[im::GET_STRING, c, 0x8, 0, 0]), (0, 0));
    assert_eq!(win(&t, op::IMM, &[im::END, c, 1]), (0, 0), "nothing runs");
    assert_eq!(win(&t, op::IMM, &[im::TAKE, rec]), (0, 0));
}

/// Operation 104's layout and character selectors and TranslateMessage's
/// checks (D407, D414): the answers of run r2 under US, US-International
/// and Italian.
#[test]
fn task_27_layout_and_character_operations() {
    use nt_types::window::keyboard as kb;
    let t = T::new("window-task27-layouts");
    let buf = t.page + 0x3000;
    let keys = t.page + 0x3400;
    let name = t.page + 0x3800;
    let bad = 0x7000_0000u64;
    let (us, usx, it) = (0x0409_0409u64, 0xFFFF_FFFF_F001_0409u64, 0x0410_0410u64);
    let utf16 = |s: &str| -> Vec<u8> { s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect() };
    let units = |at: u64, n: usize| -> Vec<u16> {
        t.mem.read_vec(at, 2 * n).unwrap().chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
    };
    // The calling thread's layout; an unknown thread's is 0 (r2
    // kl-of-bad-thread).
    assert_eq!(win(&t, op::KEYBOARD, &[kb::GET_LAYOUT, 0]), (us, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::GET_LAYOUT, 0x7fff_ffff]), (0, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::LAYOUT_LIST, 0, 0]), (1, 0));
    // Loading: the three tables; anything else the default (r1 kl-load-*).
    for (klid, hkl) in [("00020409", usx), ("00000410", it), ("zzzzzzzz", us), ("", us)] {
        t.mem.write(name, &utf16(klid)).unwrap();
        assert_eq!(win(&t, op::KEYBOARD, &[kb::LOAD, name, 0x80]), (hkl, 0), "{klid}");
    }
    assert_eq!(win(&t, op::KEYBOARD, &[kb::LOAD, name, 0xFFFF_0000]), (0, 1004));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::LAYOUT_LIST, 8, buf]), (3, 0));
    assert_eq!(t.mem.read_pod(GuestPtr::<[u64; 3]>::new(buf)).unwrap(), [us, usx, it]);
    // Activating Italian: the previous layout, the new name.
    assert_eq!(win(&t, op::KEYBOARD, &[kb::ACTIVATE, it, 0]), (us, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::ACTIVATE, 0x1234_5678, 0]), (0, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::LAYOUT_NAME, buf]), (1, 0));
    assert_eq!(units(buf, 9), "00000410\0".encode_utf16().collect::<Vec<_>>());
    // GetKeyboardLayoutNameA's bytes (D775).
    assert_eq!(win(&t, op::KEYBOARD, &[kb::LAYOUT_NAME, buf, 1]), (1, 0));
    assert_eq!(t.mem.read_pod(GuestPtr::<[u8; 9]>::new(buf)).unwrap(), *b"00000410\0");
    // Characters: Italian's è, its key name; MapVirtualKey and VkKeyScan.
    t.mem.write(keys, &[0u8; 256]).unwrap();
    assert_eq!(win(&t, op::KEYBOARD, &[kb::TO_UNICODE, 0xBA, 0x1A, keys, buf, 4, 0, 0]), (1, 0));
    assert_eq!(units(buf, 1), [0xE8]);
    assert_eq!(win(&t, op::KEYBOARD, &[kb::MAP_VK, 0x1A, 1, 0]), (0xBA, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::MAP_VK, 0x41, 5, 0]), (0, 87));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::MAP_VK, 0x41, 0, 0x1234_5678]), (0, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::VK_SCAN, 0xE8, 0]), (0xBA, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::VK_SCAN, 0xE8, 0x1234_5678]), (0xFFFF, 0));
    // Dead keys under US-International by HKL, the thread staying Italian:
    // the state carries between the calls (D414; r2 dead-*).
    assert_eq!(win(&t, op::KEYBOARD, &[kb::TO_UNICODE, 0xDE, 0x28, keys, buf, 4, 0, usx]), (u64::MAX, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::TO_UNICODE, 0x45, 0x12, keys, buf, 4, 0, usx]), (1, 0));
    assert_eq!(units(buf, 1), [0xE9]);
    assert_eq!(win(&t, op::KEYBOARD, &[kb::TO_UNICODE, 0x41, 0x1E, keys, buf, 0, 0, usx]), (0, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::TO_UNICODE, 0x41, 0x1E, keys, buf, 4, 0, 0x1234]), (0, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::TO_UNICODE, 0x41, 0x1E, bad, buf, 4, 0, 0]), (0, 998));
    // GetKeyNameText (r2 kn-esc-size-*): size - 1 units and a terminator.
    assert_eq!(win(&t, op::KEYBOARD, &[kb::ACTIVATE, us, 0]), (it, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::KEY_NAME, 0x10000, buf, 4]), (3, 0));
    assert_eq!(units(buf, 4), "Esc\0".encode_utf16().collect::<Vec<_>>());
    assert_eq!(win(&t, op::KEYBOARD, &[kb::KEY_NAME, 0x10000, buf, 1]), (0, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::KEY_NAME, 0, buf, 16]), (0, 0));
    // UnloadKeyboardLayout: once; NULL the last of the list.
    assert_eq!(win(&t, op::KEYBOARD, &[kb::UNLOAD, usx]), (1, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::UNLOAD, usx]), (0, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::UNLOAD, 0]), (1, 0));
    assert_eq!(win(&t, op::KEYBOARD, &[kb::LAYOUT_LIST, 0, 0]), (1, 0));
    // TranslateMessage: FALSE for a non-key message; a key message for no
    // window is ERROR_INVALID_WINDOW_HANDLE (r2 tm-non-key-*, tm-nowindow).
    let msg = t.page + 0x2000;
    let mut m = Msg { message: 0x400, ..Msg::default() };
    t.mem.write_pod(GuestPtr::new(msg), &m).unwrap();
    assert_eq!(win(&t, op::TRANSLATE, &[msg]), (0, 0));
    m.message = 0x100;
    t.mem.write_pod(GuestPtr::new(msg), &m).unwrap();
    assert_eq!(win(&t, op::TRANSLATE, &[msg]), (0, 1400));
    // With a window of this thread: Italian's dead-key-free è, then
    // US-International's dead quote and e (r2 tm-it-oem1, tm-usx-*).
    let hwnd = {
        let mut ui = lock(&t.rt.windows);
        let class = nt_layer::windows::Class {
            pid: t.rt.ctx.pid,
            instance: 1,
            name: "tm".into(),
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
        let h = ui.windows.reserve(atom, t.rt.ctx, 0, 0, 0, 10, 10).unwrap();
        ui.windows.get_mut(h).unwrap().phase = nt_layer::windows::Phase::Live;
        h
    };
    m.hwnd = hwnd;
    let translate = |vk: u64, lp: u64| {
        let m = Msg { w_param: vk, l_param: lp, ..m };
        t.mem.write_pod(GuestPtr::new(msg), &m).unwrap();
        assert_eq!(win(&t, op::TRANSLATE, &[msg]), (1, 0));
        let mut got = Vec::new();
        let rec = t.page + 0x2400;
        while win(&t, op::PEEK, &[msg, 0, 0x102, 0x107, 1, rec]).0 == 1 {
            let m = t.mem.read_pod(GuestPtr::<Msg>::new(msg)).unwrap();
            got.push((m.message, m.w_param, m.l_param));
        }
        got
    };
    assert_eq!(win(&t, op::KEYBOARD, &[kb::ACTIVATE, it, 0]).1, 0);
    assert_eq!(translate(0xBA, 0x001A_0001), [(0x102, 0xE8, 0x001A_0001)]);
    assert_eq!(win(&t, op::KEYBOARD, &[kb::ACTIVATE, usx, 0]).1, 0);
    assert_eq!(translate(0xDE, 0x0028_0001), [(0x103, 0x27, 0x0028_0001)]);
    assert_eq!(translate(0x58, 0x002D_0001), [(0x102, 0x27, 0x022D_0001), (0x102, 0x78, 0x002D_0001)]);
}

/// TranslateMessage under an unknown layout (D419): SDL's text for the key,
/// else US's control characters, and US's WM_SYSCHAR.
#[test]
fn task_27_unknown_layout_characters() {
    let t = T::new("window-task27-unknown");
    let hwnd = live_window(&t, "uk");
    let tid = t.rt.ctx.tid;
    {
        let mut ui = lock(&t.rt.windows);
        let us = &keyboard::tables::LAYOUTS[0];
        ui.keys.keymap_matched(keyboard::keymap::Keymap { layout: us, letters: Some([0; 0x59]), level3: true });
        let nt_layer::windows::Desktop { windows, input, keys, .. } = &mut *ui;
        let (_, p) = input.set_foreground(windows, hwnd, true).unwrap();
        while input.next(p).is_some() {}
        let (_, p) = input.set_focus(windows, tid, hwnd).unwrap();
        while input.next(p).is_some() {}
        // German's ß key (set-1 0x0C) gave "ß".
        let press = nt_layer::keys::Press { raw: 12, mods: Default::default(), down: true, repeat: false };
        assert_eq!(keys.key(input, windows, press, 3).unwrap().len(), 1);
        keys.key_text("ß");
    }
    let msg = t.page + 0x2000;
    let translate = |message: u32, vk: u64, lp: u64| {
        let m = Msg { hwnd, message, w_param: vk, l_param: lp, ..Msg::default() };
        t.mem.write_pod(GuestPtr::new(msg), &m).unwrap();
        assert_eq!(win(&t, op::TRANSLATE, &[msg]), (1, 0));
        let mut got = Vec::new();
        let rec = t.page + 0x2400;
        let out = t.page + 0x2800;
        while win(&t, op::PEEK, &[out, 0, 0x102, 0x107, 1, rec]).0 == 1 {
            let m = t.mem.read_pod(GuestPtr::<Msg>::new(out)).unwrap();
            got.push((m.message, m.w_param, m.l_param));
        }
        got
    };
    assert_eq!(translate(0x100, 0xBD, 0x000C_0001), [(0x102, 0xDF, 0x000C_0001)]);
    // Enter, without text: US's carriage return.
    assert_eq!(translate(0x100, 0x0D, 0x001C_0001), [(0x102, 0x0D, 0x001C_0001)]);
    // A printable key without text (a dead key): nothing.
    assert_eq!(translate(0x100, 0xBA, 0x0027_0001), []);
    // Alt+F: US's WM_SYSCHAR.
    assert_eq!(translate(0x104, 0x46, 0x2021_0001), [(0x106, u64::from(b'f'), 0x2021_0001)]);
}

/// The POINT answers keep their bytes (D688 rule 13, written before they
/// became `Point`s; D719): GetCaretPos, GetPhysicalCursorPos and
/// SetParent's position write `x` at 0 and `y` at 4 and nothing past them.
#[test]
fn point_answers_write_x_then_y_and_nothing_else() {
    use nt_types::window::{cursor as cu, mouse as ms};
    let t = T::new("window-point-answers");
    let out = t.page + 0x3000;
    let fill = || t.mem.write(out, &[0xAA; 16]).unwrap();
    let point = || {
        let b = t.mem.read_vec(out, 16).unwrap();
        assert_eq!(b[8..], [0xAA; 8], "nothing past the POINT");
        let i = |o: usize| i32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        (i(0), i(4))
    };
    // The caret's position.
    let h = live_window(&t, "point-caret");
    assert_eq!(win(&t, op::CURSOR, &[cu::CARET_CREATE, h, 0, 0, 10]), (1, 0));
    assert_eq!(win(&t, op::CURSOR, &[cu::CARET_SET_POS, (-3i64) as u64, 7]), (1, 0));
    fill();
    assert_eq!(win(&t, op::CURSOR, &[cu::CARET_GET_POS, out]), (1, 0));
    assert_eq!(point(), (-3, 7));
    // The cursor's, in the physical view.
    {
        let mut ui = lock(&t.rt.windows);
        (ui.mouse.x, ui.mouse.y) = (12, -5);
    }
    fill();
    assert_eq!(win(&t, op::MOUSE, &[ms::GET_POS, out, 1]), (1, 0));
    assert_eq!(point(), (12, -5));
    // A top-level window made a child: its top-left as it is now.
    let (parent, child) = (live_window(&t, "point-parent"), live_window(&t, "point-child"));
    lock(&t.rt.windows).windows.get_mut(child).unwrap().geo.rect = display::Rect::new(11, -4, 61, 46);
    fill();
    assert_eq!(win(&t, op::SET_PARENT, &[child, parent, out]), (crate::geometry::DESKTOP_HWND, 0));
    assert_eq!(point(), (11, -4));
}

/// M9 Task 28 (D429, D430): operation 107 checks its arguments.
#[test]
fn task_28_mouse_operation_checks_its_arguments() {
    use nt_types::window::mouse as ms;
    let t = T::new("window-task28-mouse");
    let out = t.page + 0x3000;
    // An unknown selector; no pointer record to complete.
    assert_eq!(win(&t, op::MOUSE, &[99]), (0, 87));
    assert_eq!(win(&t, op::MOUSE, &[ms::COMPLETE, 0, 1, 0]), (0, 0));
    assert_eq!(win(&t, op::MOUSE, &[ms::COMPLETE, 0, 0, ms::COMPLETE_DROP]), (0, 0));
    // The double-click time (r1 `dblclk-*`).
    assert_eq!(win(&t, op::MOUSE, &[ms::GET_DOUBLE_TIME]), (500, 0));
    assert_eq!(win(&t, op::MOUSE, &[ms::SET_DOUBLE_TIME, 6000]), (1, 0));
    assert_eq!(win(&t, op::MOUSE, &[ms::GET_DOUBLE_TIME]), (5000, 0));
    assert_eq!(win(&t, op::MOUSE, &[ms::SET_DOUBLE_TIME, 0]), (1, 0));
    assert_eq!(win(&t, op::MOUSE, &[ms::GET_DOUBLE_TIME]), (500, 0));
    // TrackMouseEvent: a bad window; the query, also to a bad buffer.
    assert_eq!(win(&t, op::MOUSE, &[ms::TRACK, 0x1234_5678, 2, 0]), (0, 1400));
    // The desktop window is accepted, and nothing is tracked (r1 to r4
    // `tme-desktop 1 0`, D447).
    assert_eq!(win(&t, op::MOUSE, &[ms::TRACK, crate::geometry::DESKTOP_HWND, 2, 0]), (1, 0));
    assert_eq!(win(&t, op::MOUSE, &[ms::TRACK_QUERY, out]), (1, 0));
    assert_eq!(t.mem.read_vec(out, 24).unwrap(), vec![0u8; 24]);
    assert_eq!(win(&t, op::MOUSE, &[ms::TRACK_QUERY, 0x7000_0000]), (0, 998));
    // The cursor (D432): a bad buffer; no pointer over the process, so no
    // warp; a clip needs the foreground; NULL always ends it.
    assert_eq!(win(&t, op::MOUSE, &[ms::GET_POS, 0, 0]), (0, 998));
    assert_eq!(win(&t, op::MOUSE, &[ms::GET_POS, out, 1]), (1, 0));
    assert_eq!(win(&t, op::MOUSE, &[ms::SET_POS, 10, 10, 0]), (0, 5));
    t.mem.write(out, &display::Rect::new(1, 1, 5, 5).to_bytes()).unwrap();
    assert_eq!(win(&t, op::MOUSE, &[ms::CLIP, out]), (0, 5));
    assert_eq!(win(&t, op::MOUSE, &[ms::CLIP, 0x7000_0000]), (0, 998));
    assert_eq!(win(&t, op::MOUSE, &[ms::CLIP, 0]), (1, 0));
    assert_eq!(win(&t, op::MOUSE, &[ms::GET_CLIP, 0]), (0, 998));
    assert_eq!(win(&t, op::MOUSE, &[ms::GET_CLIP, out]), (1, 0));
}
/// MENUINFO and MENUBARINFO keep their SDK bytes and ranges (D688 rule
/// 13: written before they became structs, at `winuser.h`'s literal
/// offsets): SetMenuInfo reads the fields its mask names, GetMenuInfo
/// writes only those and leaves the rest of the caller's 40 bytes as they
/// were; GetMenuBarInfo writes all 48 bytes (cbSize, rcBar, hMenu, a NULL
/// hwndMenu and no focus) and nothing past them.
#[test]
fn menu_info_and_bar_info_keep_their_sdk_bytes() {
    use nt_layer::menus::mim;
    use nt_types::window::menu as mn;
    let t = T::new("window-menu-bytes");
    let (info, out) = (t.page + 0x3000, t.page + 0x3100);
    let u32_at = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let u64_at = |b: &[u8], i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
    let (menu, _) = win(&t, op::MENU, &[mn::CREATE, 0]);
    assert_ne!(menu, 0);
    // SetMenuInfo: cbSize 40, every field.
    let mut b = [0u8; 40];
    b[..4].copy_from_slice(&40u32.to_le_bytes());
    let all = mim::STYLE | mim::MAXHEIGHT | mim::BACKGROUND | mim::HELPID | mim::MENUDATA;
    b[4..8].copy_from_slice(&all.to_le_bytes());
    b[8..12].copy_from_slice(&0x0400_0000u32.to_le_bytes());
    b[12..16].copy_from_slice(&77u32.to_le_bytes());
    b[16..24].copy_from_slice(&0x1234u64.to_le_bytes());
    b[24..28].copy_from_slice(&9u32.to_le_bytes());
    b[32..40].copy_from_slice(&0xDEAD_BEEFu64.to_le_bytes());
    t.mem.write(info, &b).unwrap();
    assert_eq!(win(&t, op::MENU, &[mn::INFO_SET, menu, info]), (1, 0));
    // GetMenuInfo with two fields asked: those two, the rest untouched.
    let mut g = [0xAAu8; 48];
    g[..4].copy_from_slice(&40u32.to_le_bytes());
    g[4..8].copy_from_slice(&(mim::MAXHEIGHT | mim::MENUDATA).to_le_bytes());
    t.mem.write(out, &g).unwrap();
    assert_eq!(win(&t, op::MENU, &[mn::INFO_GET, menu, out]), (1, 0));
    let r = t.mem.read_vec(out, 48).unwrap();
    assert_eq!(u32_at(&r, 12), 77, "cyMax");
    assert_eq!(u64_at(&r, 32), 0xDEAD_BEEF, "dwMenuData");
    assert!(r[8..12].iter().chain(&r[16..32]).chain(&r[40..]).all(|&x| x == 0xAA), "only the asked fields");
    // Every field.
    g[4..8].copy_from_slice(&all.to_le_bytes());
    t.mem.write(out, &g).unwrap();
    assert_eq!(win(&t, op::MENU, &[mn::INFO_GET, menu, out]), (1, 0));
    let r = t.mem.read_vec(out, 48).unwrap();
    assert_eq!((u32_at(&r, 8), u32_at(&r, 12), u64_at(&r, 16)), (0x0400_0000, 77, 0x1234));
    assert_eq!((u32_at(&r, 24), u64_at(&r, 32)), (9, 0xDEAD_BEEF));
    assert!(r[28..32].iter().chain(&r[40..]).all(|&x| x == 0xAA), "the hole and past cbSize untouched");
    // A cbSize other than 40.
    t.mem.write(out, &39u32.to_le_bytes()).unwrap();
    assert_eq!(win(&t, op::MENU, &[mn::INFO_GET, menu, out]), (0, 87));
    assert_eq!(win(&t, op::MENU, &[mn::INFO_SET, menu, out]), (0, 87));
    // GetMenuBarInfo of a window with a menu bar 20 pixels high.
    let w = live_window(&t, "menu-bytes-w");
    assert_eq!(win(&t, op::MENU, &[mn::SET_MENU, w, menu]), (1, 0));
    {
        let mut ui = lock(&t.rt.windows);
        let g = &mut ui.windows.get_mut(w).unwrap().geo;
        g.bar = 20;
        g.client = display::Rect::new(0, 20, 100, 80);
    }
    let mut g = [0xAAu8; 56];
    g[..4].copy_from_slice(&48u32.to_le_bytes());
    t.mem.write(out, &g).unwrap();
    assert_eq!(win(&t, op::MENU, &[mn::BAR_INFO, w, 0xFFFF_FFFD, 0, out]), (1, 0));
    let r = t.mem.read_vec(out, 56).unwrap();
    assert_eq!(u32_at(&r, 0), 48);
    let bar: Vec<i32> = (0..4).map(|i| u32_at(&r, 4 + 4 * i) as i32).collect();
    assert_eq!(bar[3] - bar[1], 19, "the band less its line");
    assert_eq!(u64_at(&r, 24), menu, "hMenu");
    assert!(r[20..24].iter().chain(&r[32..48]).all(|&x| x == 0), "the hole, hwndMenu and the focus bits");
    assert!(r[48..].iter().all(|&x| x == 0xAA), "nothing past cbSize");
    t.mem.write(out, &47u32.to_le_bytes()).unwrap();
    assert_eq!(win(&t, op::MENU, &[mn::BAR_INFO, w, 0xFFFF_FFFD, 0, out]), (0, 87));
}

/// MENUITEMINFOW keeps its SDK bytes and ranges in both its forms (D688
/// rule 13: written before it became a struct, at `winuser.h`'s literal
/// offsets): cbSize 80, and 72 without hbmpItem (whose MIIM_BITMAP is
/// ignored); any other size is ERROR_INVALID_PARAMETER. InsertMenuItemW
/// and SetMenuItemInfoW read the fields the mask names; GetMenuItemInfoW
/// writes only those, a string into dwTypeData (cch - 1 units and a NUL)
/// with its length in cch, and leaves the rest of the caller's cbSize
/// bytes, and everything past them, as they were.
#[test]
fn menu_item_info_keeps_its_sdk_bytes_in_both_forms() {
    use nt_layer::menus::miim;
    use nt_types::window::menu as mn;
    let t = T::new("window-menu-item-bytes");
    let (mii, text, out, got) = (t.page + 0x3000, t.page + 0x3100, t.page + 0x3200, t.page + 0x3300);
    let u32_at = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let u64_at = |b: &[u8], i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
    let (menu, _) = win(&t, op::MENU, &[mn::CREATE, 1]);
    let (sub, _) = win(&t, op::MENU, &[mn::CREATE, 1]);
    assert!(menu != 0 && sub != 0);
    t.mem.write(text, &[b'A', 0, b'b', 0, 0, 0]).unwrap();
    // The caller's record: cbSize, fMask, then (offset, bytes) pairs; the
    // rest zero, and 16 bytes of 0x77 past cbSize.
    let put = |size: u32, mask: u32, fields: &[(usize, &[u8])]| {
        let mut b = vec![0u8; size as usize];
        b[..4].copy_from_slice(&size.to_le_bytes());
        b[4..8].copy_from_slice(&mask.to_le_bytes());
        for (at, v) in fields {
            b[*at..*at + v.len()].copy_from_slice(v);
        }
        b.extend_from_slice(&[0x77; 16]);
        t.mem.write(mii, &b).unwrap();
    };
    // A GetMenuItemInfoW record of 0xAA but cbSize, fMask, dwTypeData and
    // cch; the bytes after it.
    let get = |size: u32, mask: u32, item: u64, buffer: u64, cch: u32| {
        let mut b = vec![0xAAu8; 96];
        b[..4].copy_from_slice(&size.to_le_bytes());
        b[4..8].copy_from_slice(&mask.to_le_bytes());
        b[56..64].copy_from_slice(&buffer.to_le_bytes());
        b[64..68].copy_from_slice(&cch.to_le_bytes());
        t.mem.write(out, &b).unwrap();
        let r = win(&t, op::MENU, &[mn::GET_ITEM, menu, item, 1, out]);
        (r, t.mem.read_vec(out, 96).unwrap())
    };
    // InsertMenuItemW, 80 bytes, every field: a checked string item with a
    // submenu, checkmark bitmaps, data and hbmpItem.
    let all80 = miim::FTYPE
        | miim::STATE
        | miim::ID
        | miim::SUBMENU
        | miim::CHECKMARKS
        | miim::DATA
        | miim::STRING
        | miim::BITMAP;
    put(
        80,
        all80,
        &[
            (12, &8u32.to_le_bytes()),
            (16, &7u32.to_le_bytes()),
            (24, &sub.to_le_bytes()),
            (32, &0x11u64.to_le_bytes()),
            (40, &0x22u64.to_le_bytes()),
            (48, &0x33u64.to_le_bytes()),
            (56, &text.to_le_bytes()),
            (72, &0x44u64.to_le_bytes()),
        ],
    );
    assert_eq!(win(&t, op::MENU, &[mn::INSERT, menu, 0, 1, mii]), (1, 0));
    let (r, b) = get(80, all80, 0, got, 8);
    assert_eq!(r, (1, 0));
    assert_eq!((u32_at(&b, 0), u32_at(&b, 4)), (80, all80), "cbSize and fMask stay");
    assert_eq!((u32_at(&b, 8), u32_at(&b, 12), u32_at(&b, 16)), (0, 8, 7), "fType, fState, wID");
    assert_eq!(u64_at(&b, 24), sub, "hSubMenu");
    assert_eq!((u64_at(&b, 32), u64_at(&b, 40), u64_at(&b, 48)), (0x11, 0x22, 0x33));
    assert_eq!((u64_at(&b, 56), u32_at(&b, 64)), (got, 2), "dwTypeData stays, cch the length");
    assert_eq!(u64_at(&b, 72), 0x44, "hbmpItem");
    assert!(b[20..24].iter().chain(&b[68..72]).chain(&b[80..]).all(|&x| x == 0xAA), "holes and past cbSize");
    assert_eq!(t.mem.read_vec(got, 6).unwrap(), [b'A', 0, b'b', 0, 0, 0]);
    // A short buffer: cch - 1 units and a NUL, cch what was copied.
    t.mem.write(got, &[0xAA; 6]).unwrap();
    let (_, b) = get(80, miim::STRING, 0, got, 2);
    assert_eq!(u32_at(&b, 64), 1);
    assert_eq!(t.mem.read_vec(got, 6).unwrap(), [b'A', 0, 0, 0, 0xAA, 0xAA]);
    // No buffer: cch the length, nothing else.
    let (_, b) = get(80, miim::STRING, 0, 0, 0);
    assert_eq!((u64_at(&b, 56), u32_at(&b, 64)), (0, 2));
    assert!(b[8..56].iter().chain(&b[68..]).all(|&x| x == 0xAA), "only cch");
    // Only the fields asked.
    let (_, b) = get(80, miim::ID | miim::DATA, 0, got, 8);
    assert_eq!((u32_at(&b, 16), u64_at(&b, 48)), (7, 0x33));
    assert!(b[8..16].iter().chain(&b[20..48]).chain(&b[68..]).all(|&x| x == 0xAA), "only wID and dwItemData");
    assert_eq!((u64_at(&b, 56), u32_at(&b, 64)), (got, 8), "dwTypeData and cch as they were");
    // InsertMenuItemW, 72 bytes: MIIM_BITMAP ignored, the 0x77 past it not
    // read as hbmpItem.
    let some72 = miim::ID | miim::DATA | miim::STRING | miim::BITMAP;
    put(72, some72, &[(16, &9u32.to_le_bytes()), (48, &0x99u64.to_le_bytes()), (56, &text.to_le_bytes())]);
    assert_eq!(win(&t, op::MENU, &[mn::INSERT, menu, 1, 1, mii]), (1, 0));
    let (_, b) = get(80, miim::BITMAP | miim::ID, 1, 0, 0);
    assert_eq!((u32_at(&b, 16), u64_at(&b, 72)), (9, 0), "no hbmpItem from a 72-byte record");
    // GetMenuItemInfoW, 72 bytes: hbmpItem's bytes and past them untouched.
    let (r, b) = get(72, some72, 1, got, 8);
    assert_eq!(r, (1, 0));
    assert_eq!((u32_at(&b, 16), u64_at(&b, 48), u32_at(&b, 64)), (9, 0x99, 2));
    assert!(b[72..].iter().all(|&x| x == 0xAA), "nothing past a 72-byte cbSize");
    // SetMenuItemInfoW in both forms.
    put(72, miim::ID, &[(16, &10u32.to_le_bytes())]);
    assert_eq!(win(&t, op::MENU, &[mn::SET_ITEM, menu, 1, 1, mii, 0]), (1, 0));
    put(80, miim::BITMAP, &[(72, &0x55u64.to_le_bytes())]);
    assert_eq!(win(&t, op::MENU, &[mn::SET_ITEM, menu, 0, 1, mii, 0]), (1, 0));
    assert_eq!(u32_at(&get(80, miim::ID, 1, 0, 0).1, 16), 10);
    assert_eq!(u64_at(&get(80, miim::BITMAP, 0, 0, 0).1, 72), 0x55);
    // Any other cbSize.
    put(76, miim::ID, &[]);
    assert_eq!(win(&t, op::MENU, &[mn::INSERT, menu, 0, 1, mii]), (0, 87));
    assert_eq!(win(&t, op::MENU, &[mn::SET_ITEM, menu, 0, 1, mii, 0]), (0, 87));
    assert_eq!(get(76, miim::ID, 0, 0, 0).0, (0, 87));
}

/// ICONINFO keeps its SDK bytes (D688 rule 13: written before it became a
/// struct, at `winuser.h`'s literal offsets): CreateIconIndirect reads
/// `fIcon` 0, the hot spot at 4 and 8, `hbmMask` 16 and `hbmColor` 24;
/// GetIconInfo writes all 32 bytes (the hole at 12 zero, new bitmaps) and
/// nothing past them. A NULL mask is 0 with no error; a mask that is not
/// monochrome is made so (D1623, inferred).
#[test]
fn icon_info_keeps_its_sdk_bytes() {
    use nt_types::window::cursor as cu;
    let t = T::new("window-icon-info-bytes");
    let (info, out) = (t.page + 0x3000, t.page + 0x3100);
    let u32_at = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let u64_at = |b: &[u8], i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
    let (mask, e) = win(&t, op::GDI_CREATE_BITMAP, &[16, 16, 1, 1, 0]);
    assert!(mask != 0 && e == 0);
    let (color, e) = win(&t, op::GDI_CREATE_BITMAP, &[16, 16, 1, 32, 0]);
    assert!(color != 0 && e == 0);
    let write = |icon: u32, hx: u32, hy: u32, mask: u64, color: u64| {
        let mut b = [0x77u8; 40];
        b[0..4].copy_from_slice(&icon.to_le_bytes());
        b[4..8].copy_from_slice(&hx.to_le_bytes());
        b[8..12].copy_from_slice(&hy.to_le_bytes());
        b[16..24].copy_from_slice(&mask.to_le_bytes());
        b[24..32].copy_from_slice(&color.to_le_bytes());
        t.mem.write(info, &b).unwrap();
    };
    // A cursor (fIcon FALSE) with its hot spot, then an icon.
    for (icon, hx, hy) in [(0u32, 3u32, 5u32), (1, 8, 8)] {
        write(icon, hx, hy, mask, color);
        let (h, e) = win(&t, op::CURSOR, &[cu::INDIRECT, info]);
        assert!(h != 0 && e == 0, "{icon}");
        t.mem.write(out, &[0xAA; 40]).unwrap();
        assert_eq!(win(&t, op::CURSOR, &[cu::INFO, h, out]), (1, 0));
        let b = t.mem.read_vec(out, 40).unwrap();
        assert_eq!((u32_at(&b, 0), u32_at(&b, 4), u32_at(&b, 8)), (icon, hx, hy));
        assert_eq!(u32_at(&b, 12), 0, "the hole");
        assert!(u64_at(&b, 16) != 0 && u64_at(&b, 16) != mask, "a new mask bitmap");
        assert!(u64_at(&b, 24) != 0 && u64_at(&b, 24) != color, "a new colour bitmap");
        assert!(b[32..].iter().all(|&x| x == 0xAA), "nothing past the structure");
    }
    write(1, 0, 0, 0, color);
    assert_eq!(win(&t, op::CURSOR, &[cu::INDIRECT, info]), (0, 0), "no mask");
    write(1, 0, 0, color, 0);
    let (h, e) = win(&t, op::CURSOR, &[cu::INDIRECT, info]);
    assert!(h != 0 && e == 0, "a colour mask");
    write(1, 0, 0, 0x7777, 0);
    assert_eq!(win(&t, op::CURSOR, &[cu::INDIRECT, info]), (0, 87), "no bitmap");
    assert_eq!(win(&t, op::CURSOR, &[cu::INDIRECT, 0x7000_0000]), (0, 998));
}

/// D446's operations: MOUSE REPLAY, and MENU's hit tests POPUP_ITEM_AT,
/// BAR_ITEM_AT and ITEM_RECT, with bad windows, menus, items and buffers.
#[test]
fn task_28_menu_hit_tests_and_replay_check_their_arguments() {
    use nt_types::window::{menu as mn, mouse as ms};
    let t = T::new("window-task28-menus");
    let (mii, text, out) = (t.page + 0x3000, t.page + 0x3100, t.page + 0x3200);
    // REPLAY: the pointer over no surface of the process gives nothing back.
    assert_eq!(win(&t, op::MOUSE, &[ms::REPLAY, 0]), (0, 0));
    // A popup menu with one string item, and a window to lay it out in.
    let (menu, _) = win(&t, op::MENU, &[mn::CREATE, 1]);
    assert_ne!(menu, 0);
    t.mem.write(text, &[b'a', 0, 0, 0]).unwrap();
    let mut b = [0u8; 80];
    b[..4].copy_from_slice(&80u32.to_le_bytes());
    // MIIM_ID | MIIM_STRING, id 7, the text.
    b[4..8].copy_from_slice(&0x42u32.to_le_bytes());
    b[16..20].copy_from_slice(&7u32.to_le_bytes());
    b[56..64].copy_from_slice(&text.to_le_bytes());
    t.mem.write(mii, &b).unwrap();
    assert_eq!(win(&t, op::MENU, &[mn::INSERT, menu, 0, 1, mii]), (1, 0));
    let w = live_window(&t, "menus-w");
    // A bad menu, a bad window.
    assert_eq!(win(&t, op::MENU, &[mn::POPUP_ITEM_AT, w, 0x1234, 0, 0]).1, 1401);
    assert_eq!(win(&t, op::MENU, &[mn::POPUP_ITEM_AT, 0x1234_5678, menu, 0, 0]).1, 1400);
    assert_eq!(win(&t, op::MENU, &[mn::ITEM_RECT, w, 0x1234, 0, out]).1, 1401);
    assert_eq!(win(&t, op::MENU, &[mn::ITEM_RECT, 0x1234_5678, menu, 0, out]).1, 1400);
    // A point on no item; an item past the end; a bad buffer.
    assert_eq!(win(&t, op::MENU, &[mn::POPUP_ITEM_AT, w, menu, -100i64 as u64, -100i64 as u64]), (u64::MAX, 0));
    assert_eq!(win(&t, op::MENU, &[mn::ITEM_RECT, w, menu, 5, out]), (0, 0));
    assert_eq!(win(&t, op::MENU, &[mn::ITEM_RECT, w, menu, 0, 0x7000_0000]), (0, 998));
    // The item's rectangle, and the item at its centre.
    assert_eq!(win(&t, op::MENU, &[mn::ITEM_RECT, w, menu, 0, out]), (1, 0));
    let r = t.mem.read_pod(GuestPtr::<Rect>::new(out)).unwrap();
    let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    assert!(r.right > r.left && r.bottom > r.top);
    assert_eq!(win(&t, op::MENU, &[mn::POPUP_ITEM_AT, w, menu, cx as i64 as u64, cy as i64 as u64]), (0, 0));
    // BAR_ITEM_AT: a bad window; a window with no menu bar.
    assert_eq!(win(&t, op::MENU, &[mn::BAR_ITEM_AT, 0x1234_5678, 0, 0]).1, 1400);
    assert_eq!(win(&t, op::MENU, &[mn::BAR_ITEM_AT, w, 0, 0]), (u64::MAX, 0));
}
/// Operation 107's raw-input selectors (D431) against run r1's `ridl-*`,
/// `ridi-*`, `reg-*`, `rid-*` and `rib-*` answers.
#[test]
fn task_28_raw_input_operations_follow_run_r1() {
    use nt_layer::rawinput::{KEYBOARD_DEVICE, MOUSE_DEVICE, RIDI_DEVICEINFO, RIDI_DEVICENAME, RIDI_PREPARSEDDATA};
    use nt_types::window::mouse as ms;
    let t = T::new("window-task28-raw");
    let (buf, cnt) = (t.page + 0x3000, t.page + 0x3800);
    let a = live_window(&t, "raw-a");
    let n = |t: &T| t.mem.read_u32(cnt).unwrap();
    let set = |t: &T, v: u32| t.mem.write_u32(cnt, v).unwrap();
    // GetRawInputDeviceList: the size query, a bad size, a null count, a
    // short list, the list (the count left as it was).
    set(&t, 0);
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_DEVICES, 0, cnt, 16]), (0, 0));
    assert_eq!(n(&t), 2);
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_DEVICES, 0, cnt, 15]), (0, 87));
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_DEVICES, buf, 0, 16]), (0, 998));
    set(&t, 0);
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_DEVICES, buf, cnt, 16]), (0, 122));
    assert_eq!(n(&t), 2);
    set(&t, 32);
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_DEVICES, buf, cnt, 16]), (2, 0));
    assert_eq!(n(&t), 32);
    let list = |i: usize| t.mem.read_pod(GuestPtr::<RawInputDeviceList>::new(buf).add(i)).unwrap();
    assert_eq!((list(0).device, list(0).ty), (MOUSE_DEVICE, 0));
    assert_eq!((list(1).device, list(1).ty), (KEYBOARD_DEVICE, 1));
    // GetRawInputDeviceInfo: the name in characters (twice that for A).
    let info = |t: &T, dev: u64, cmd: u32, data: u64, ansi: u64| {
        win(t, op::MOUSE, &[ms::RAW_DEVICE_INFO, dev, u64::from(cmd), data, cnt, ansi])
    };
    let chars = nt_layer::rawinput::Kind::Mouse.name().len() as u32 + 1;
    set(&t, 0);
    assert_eq!(info(&t, MOUSE_DEVICE, RIDI_DEVICENAME, 0, 0), (0, 0));
    assert_eq!(n(&t), chars);
    assert_eq!(info(&t, MOUSE_DEVICE, RIDI_DEVICENAME, 0, 1), (0, 0));
    assert_eq!(n(&t), 2 * chars);
    set(&t, 2);
    assert_eq!(info(&t, MOUSE_DEVICE, RIDI_DEVICENAME, buf, 0), (0, 122));
    assert_eq!(n(&t), chars);
    set(&t, 512);
    assert_eq!(info(&t, MOUSE_DEVICE, RIDI_DEVICENAME, buf, 0), (u64::from(chars), 0));
    assert_eq!(t.mem.read_vec(buf, 8).unwrap(), [b'\\', 0, b'\\', 0, b'?', 0, b'\\', 0]);
    set(&t, 32);
    assert_eq!(info(&t, KEYBOARD_DEVICE, RIDI_DEVICEINFO, buf, 0), (32, 0));
    let device = t.mem.read_pod(field!(GuestPtr::<RidDeviceInfo>::new(buf), RidDeviceInfo.device)).unwrap();
    assert_eq!(RidDeviceInfoKeyboard::read_from(&device).unwrap().ty, 81);
    set(&t, 4);
    assert_eq!(info(&t, KEYBOARD_DEVICE, RIDI_DEVICEINFO, buf, 0), (0, 122));
    assert_eq!(n(&t), 32);
    assert_eq!(info(&t, MOUSE_DEVICE, RIDI_PREPARSEDDATA, 0, 0), (0, 0));
    assert_eq!(n(&t), 0);
    assert_eq!(info(&t, MOUSE_DEVICE, 0x12345, 0, 0), (0, 87));
    assert_eq!(info(&t, 0x1234, RIDI_DEVICENAME, 0, 0), (0, 6));
    assert_eq!(info(&t, 0, RIDI_DEVICENAME, 0, 0), (0, 6));
    // RegisterRawInputDevices and GetRegisteredRawInputDevices.
    let entry = |t: &T, i: usize, usage_page: u16, usage: u16, flags: u32, hwnd_target: u64| {
        let d = RawInputDevice { usage_page, usage, flags, hwnd_target };
        t.mem.write_pod(GuestPtr::<RawInputDevice>::new(buf).add(i), &d).unwrap();
    };
    entry(&t, 0, 1, 2, 0, a);
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_REGISTER, buf, 1, 15]), (0, 87));
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_REGISTER, 0, 1, 16]), (0, 87));
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_REGISTER, buf, 0, 16]), (0, 87));
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_REGISTER, buf, 1, 16]), (1, 0));
    entry(&t, 1, 1, 6, 1, a);
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_REGISTER, buf, 2, 16]), (0, 87), "reg-two-one-bad");
    entry(&t, 0, 1, 2, 2, 0);
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_REGISTER, buf, 1, 16]), (0, 1004));
    set(&t, 0);
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_REGISTERED, 0, cnt, 16]), (0, 0));
    assert_eq!(n(&t), 1);
    set(&t, 0);
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_REGISTERED, buf, cnt, 16]), (0, 122));
    assert_eq!(n(&t), 1);
    set(&t, 16);
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_REGISTERED, buf, cnt, 16]), (1, 0));
    let d = t.mem.read_pod(GuestPtr::<RawInputDevice>::new(buf)).unwrap();
    assert_eq!((d.usage_page, d.usage, d.hwnd_target), (1, 2, a));
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_REGISTERED, buf, cnt, 8]), (0, 87));
    // GetRawInputData and GetRawInputBuffer without input.
    let data = |t: &T, h: u64, header: u64| win(t, op::MOUSE, &[ms::RAW_DATA, h, 0x1000_0003, 0, cnt, header]);
    assert_eq!(data(&t, 0, 24), (0, 6));
    assert_eq!(data(&t, 0x1234, 24), (0, 6));
    assert_eq!(data(&t, 0x1234, 16), (0, 87));
    set(&t, 1024);
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_BUFFER, 0, cnt, 24]), (0, 0));
    assert_eq!(n(&t), 0);
    set(&t, 1024);
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_BUFFER, buf, cnt, 24]), (0, 0));
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_BUFFER, buf, cnt, 16]), (0, 87));
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_BUFFER, buf, 0, 24]), (0, 87));
    // With records: three mouse moves and a key in the thread's queue.
    use nt_layer::messages::{Filter, Message, Next};
    use nt_layer::rawinput::{Data, Record};
    let tid = t.rt.ctx.tid;
    let engine = nt_layer::sync::Engine::new();
    let queue = |x: i32| {
        let data = Data::Mouse { flags: 0, buttons: 0, data: 0, x, y: 0 };
        let r = Record { device: MOUSE_DEVICE, wparam: 0, data, extra: 0 };
        lock(&t.rt.windows).queues.raw_input(tid, Message { hwnd: a, ..Message::default() }, r, 0).unwrap()
    };
    lock(&t.rt.windows).queues.create(tid, engine.ready_source());
    for x in 1..=3 {
        queue(x);
    }
    {
        let data = nt_layer::rawinput::key_data(0x1E, true, 0x41, 0x100);
        let r = Record { device: KEYBOARD_DEVICE, wparam: 0, data, extra: 0 };
        lock(&t.rt.windows).queues.raw_input(tid, Message { hwnd: a, ..Message::default() }, r, 0).unwrap();
    }
    // A record in the buffer: its RAWINPUTHEADER, its data after it; the
    // next block at the next 8-byte boundary (NEXTRAWINPUTBLOCK).
    let header = |at: u64| t.mem.read_pod(GuestPtr::<RawInputHeader>::new(at)).unwrap();
    let data_at = |at: u64| GuestPtr::<RawInputHeader>::new(at).add(1);
    let mouse = |at: u64| t.mem.read_pod(data_at(at).cast::<RawMouse>()).unwrap();
    let next = |at: u64| (at + u64::from(header(at).size)).next_multiple_of(8);
    // rib-query, rib-small: the first record's size.
    set(&t, 0);
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_BUFFER, 0, cnt, 24]), (0, 0));
    assert_eq!(n(&t), 48);
    set(&t, 8);
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_BUFFER, buf, cnt, 24]), (0, 122));
    assert_eq!(n(&t), 48);
    // Two fit in 100 bytes; the rest stays queued.
    set(&t, 100);
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_BUFFER, buf, cnt, 24]), (2, 0));
    assert_eq!(n(&t), 100, "rib-read-size: the size stays");
    assert_eq!((header(buf).size, mouse(buf).last_x), (48, 1));
    assert_eq!(next(buf), buf + 48);
    assert_eq!((header(next(buf)).size, mouse(next(buf)).last_x), (48, 2));
    // rib-entry-*: each block at the next 8-byte boundary, the key's 40.
    set(&t, 1024);
    assert_eq!(win(&t, op::MOUSE, &[ms::RAW_BUFFER, buf, cnt, 24]), (2, 0));
    assert_eq!(mouse(buf).last_x, 3);
    let key = next(buf);
    assert_eq!((header(key).ty, header(key).size), (1, 40));
    assert_eq!(t.mem.read_pod(data_at(key).cast::<RawKeyboard>()).unwrap().make_code, 0x1E);
    // rib-left-wm-input 0: their WM_INPUT messages went.
    let mut ui = lock(&t.rt.windows);
    let any = Filter::default();
    assert_eq!(ui.queues.next(tid, any, true, u32::MAX, 0, &(), &|_| true), Next::Empty);
    drop(ui);
    // GetRawInputData: unreadable until removed; then the record, the
    // header alone, the size query and a short buffer (life-*).
    let h = queue(7);
    let read = |t: &T, cmd: u64, data: u64| win(t, op::MOUSE, &[ms::RAW_DATA, h, cmd, data, cnt, 24]);
    set(&t, 1024);
    assert_eq!(read(&t, 0x1000_0003, buf), (0, 6), "life-noremove-read");
    let Next::Input(m) = lock(&t.rt.windows).queues.next(tid, any, true, u32::MAX, 0, &(), &|_| true) else {
        panic!("WM_INPUT")
    };
    assert_eq!((m.message, m.lparam), (0xFF, h));
    assert_eq!(read(&t, 0x1000_0003, buf), (48, 0));
    assert_eq!(mouse(buf).last_x, 7);
    assert_eq!(read(&t, 0x1000_0005, buf), (24, 0));
    assert_eq!(read(&t, 0x12345, buf), (0, 87));
    set(&t, 0);
    assert_eq!(read(&t, 0x1000_0003, 0), (0, 0));
    assert_eq!(n(&t), 48);
    set(&t, 8);
    assert_eq!(read(&t, 0x1000_0003, buf), (0, 122));
    assert_eq!(n(&t), 48);
    lock(&t.rt.windows).queues.end_thread(tid, 0);
    assert_eq!(read(&t, 0x1000_0003, buf), (0, 6));
}
/// Operation 110 (D442): SetWindowsHookExW's errors, the chain records,
/// CallNextHookEx's frames, UnhookWindowsHookEx's value with the type, and
/// a forwarded low-level call as a pending send.
#[test]
fn hook_operations_keep_chains_and_frames() {
    use nt_types::window::hook as sel;
    let t = T::new("window-hooks");
    let rec = t.page + 0x3000;
    let tid = t.rt.ctx.tid;
    assert_eq!(win(&t, op::HOOK, &[sel::INSTALL, 15, 0x1000, 0, 0]), (0, 1426));
    assert_eq!(win(&t, op::HOOK, &[sel::INSTALL, 5, 0, 0, u64::from(tid)]), (0, 1427));
    assert_eq!(win(&t, op::HOOK, &[sel::INSTALL, 0, 0x1000, 1, 0]), (0, 5));
    assert_eq!(win(&t, op::HOOK, &[sel::INSTALL, 13, 0x1000, 1, u64::from(tid)]), (0, 1429));
    assert_eq!(win(&t, op::HOOK, &[sel::INSTALL, 5, 0x1000, 0, 0]), (0, 1428));
    assert_eq!(win(&t, op::HOOK, &[sel::INSTALL, 5, 0x1000, 0, 0x7fff_fff0]), (0, 87));
    let (global, e) = win(&t, op::HOOK, &[sel::INSTALL, 3, 0x2000, 1, 0]);
    assert_eq!(e, 0);
    let (local, e) = win(&t, op::HOOK, &[sel::INSTALL, 3, 0x3000, 0, u64::from(tid)]);
    assert_eq!(e, 0);
    // The thread's hook first, with a frame; then the global one.
    assert_eq!(win(&t, op::HOOK, &[sel::BEGIN, 3, rec]), (1, 0));
    let r: HookStep = t.mem.read_pod(GuestPtr::new(rec)).unwrap();
    assert_eq!((r.proc, r.hook, r.global, r.id, r.pushed), (0x3000, local, 0, 3, 1));
    assert_eq!(win(&t, op::HOOK, &[sel::NEXT, rec]), (1, 0));
    let r: HookStep = t.mem.read_pod(GuestPtr::new(rec)).unwrap();
    assert_eq!((r.proc, r.hook, r.global), (0x2000, global, 1));
    assert_eq!(win(&t, op::HOOK, &[sel::NEXT, rec]), (0, 0));
    assert_eq!(win(&t, op::HOOK, &[sel::END]), (0, 0));
    assert_eq!(win(&t, op::HOOK, &[sel::END]), (0, 0));
    assert_eq!(win(&t, op::HOOK, &[sel::NEXT, rec]), (0, 0), "no frame: nothing");
    assert_eq!(win(&t, op::HOOK, &[sel::BEGIN, 5, rec]), (0, 0));
    assert_eq!(win(&t, op::HOOK, &[sel::REMOVE, local]), ((3 << 32) | 1, 0));
    assert_eq!(win(&t, op::HOOK, &[sel::REMOVE, local]), (0, 1404));
    let (msgfilter, _) = win(&t, op::HOOK, &[sel::INSTALL, u64::MAX, 0x4000, 0, u64::from(tid)]);
    assert_eq!(win(&t, op::HOOK, &[sel::REMOVE, msgfilter]), ((0xFFFF_FFFF << 32) | 1, 0));
    // A forwarded low-level call is a send to that thread, to wait for.
    let block = t.page + 0x3100;
    assert_eq!(win(&t, op::QUEUE, &[]).1, 0);
    assert_eq!(win(&t, op::HOOK, &[sel::FORWARD, u64::from(tid), block, rec]), (1, 0));
    let r = message_record(&t, rec);
    assert_eq!(
        (r.kind, r.message),
        (nt_types::window::record::PENDING, u64::from(nt_types::window::private::HOOK_FORWARD))
    );
    assert_eq!(win(&t, op::HOOK, &[sel::FORWARD, 0x7fff_fff0, block, rec]), (0, 1444));
    assert_eq!(win(&t, op::HOOK, &[99]), (0, 87));
}
/// D426 with the idle check: a peek with no frame marked since the last
/// asks for nothing, and a frame marked after such a peek is still
/// presented at the next one.
#[test]
fn a_frame_marked_after_an_idle_peek_is_presented_at_the_next() {
    #[derive(Default)]
    struct Presents(Arc<Mutex<Vec<u64>>>);
    impl Backend for Presents {
        fn tid(&self) -> u32 {
            123
        }
        fn initialize_video(&mut self) -> Result<String, String> {
            Ok("wayland".into())
        }
        fn pump(&mut self) {}
        fn shutdown(&mut self) {}
        fn present(&mut self, id: u64, _frame: &platform::video::Frame) -> Result<platform::video::Presented, String> {
            self.0.lock().unwrap().push(id);
            Ok(platform::video::Presented::Shown)
        }
    }
    let t = T::new("window-present-idle");
    let _current = threads::enter(Current {
        gw: t.rt.gw.clone(),
        ctx: t.rt.ctx,
        info: ThreadInfo::new(1, 0),
        caller: Arc::new(NoProc),
    });
    let backend = Presents::default();
    let presented = backend.0.clone();
    let (mut owner, client) = Owner::new(backend);
    t.rt.platform.set(client.clone()).unwrap();
    let join = std::thread::spawn(move || owner.run(|| {}));
    let (msg, rec) = (t.page + 0x2000, t.page + 0x3000);
    let peek = || assert_eq!(win(&t, op::PEEK, &[msg, 0, 0, 0, 1, rec]), (0, 0), "an empty queue");
    // The owner presents asynchronously: wait for `n` presents of `id`.
    let wait = |id: u64, n: usize| {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while presented.lock().unwrap().iter().filter(|&&h| h == id).count() < n {
            assert!(std::time::Instant::now() < until, "frame {id:#x} presented {n} times");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    };
    const HWND: u64 = 0x5_0001;
    t.rt.attach_frame(HWND, 8, 8);
    let frame = lock(&t.rt.frames).get(&HWND).cloned().unwrap();
    peek();
    lock(&frame).mark([0, 0, 2, 2]);
    peek();
    wait(HWND, 1);
    // Idle peeks: the frame is clean and stays so.
    peek();
    peek();
    // Drawing after the idle peeks: the next peek presents it.
    lock(&frame).mark([1, 1, 3, 3]);
    peek();
    wait(HWND, 2);
    // Every mark counts, the whole-frame one of a resize too.
    peek();
    crate::paint::resize_frame(&t.rt.frames, HWND, 4, 4);
    peek();
    wait(HWND, 3);
    assert!(lock(&frame).dirty.is_none());
    client.stop();
    join.join().unwrap();
}
