//! End-to-end private bridge with deterministic SDL and guest callback doubles.
use super::*;
use nt_types::window as op;
use platform::{
    service::{Backend, Owner},
    video::Command as Video,
};
use std::sync::atomic::AtomicU32;
#[derive(Default)]
struct Native {
    fail: Arc<AtomicBool>,
    trace: Arc<Mutex<Vec<Video>>>,
    events: Arc<Mutex<Vec<platform::video::WindowEvent>>>,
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
        Ok(if matches!(c, Video::Create { .. }) { b"wayland".to_vec() } else { Vec::new() })
    }
}
struct Proc {
    state: Arc<Mutex<nt_layer::windows::Desktop>>,
    fail_on: Arc<AtomicU32>,
    trace: Arc<Mutex<Vec<u32>>>,
}
impl GuestCaller for Proc {
    fn call(&self, _entry: u64, f: &Win64CallFrame) -> Result<GuestReturn, RunError> {
        let a = f.arguments();
        let hwnd = a[0];
        let msg = a[1] as u32;
        // Also validates that no state mutex spans a guest invocation.
        let state = self.state.try_lock().expect("window lock held across callback");
        assert!(state.windows.get(hwnd).is_ok());
        drop(state);
        self.trace.lock().unwrap().push(msg);
        let result = if self.fail_on.load(Ordering::Relaxed) == msg {
            if msg == 0x81 { 0 } else { u64::MAX }
        } else if msg == 0x81 {
            1
        } else {
            0
        };
        Ok(GuestReturn::Returned(result))
    }
}
fn win(t: &T, operation: u32, args: &[u64]) -> (u64, u32) {
    let at = t.page + 0x400;
    let out = t.page + 0x500;
    let mut b = [0; 96];
    for (i, v) in args.iter().enumerate() {
        b[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
    }
    t.mem.write(at, &b).unwrap();
    assert_eq!(t.status(RawCall::new(Sysno::MinwineWindow, &[u64::from(operation), at, out])), NtStatus::SUCCESS);
    (t.mem.read_u64(out).unwrap(), t.mem.read_u32(out + 8).unwrap())
}
#[test]
fn native_failure_and_callback_rejections_rollback_without_locks() {
    let t = T::new("window-rollback");
    t.mock();
    let base_out = t.page + 0x600;
    assert_eq!(
        t.status(RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode("fixdll.dll"), base_out])),
        NtStatus::SUCCESS
    );
    let base = t.mem.read_u64(base_out).unwrap();
    let fail_on = Arc::new(AtomicU32::new(0));
    let callbacks = Arc::new(Mutex::new(Vec::new()));
    let _current = threads::enter(Current {
        gw: t.rt.gw.clone(),
        ctx: t.rt.ctx,
        info: ThreadInfo::new(1, 0),
        caller: Arc::new(Proc { state: t.rt.windows.clone(), fail_on: fail_on.clone(), trace: callbacks.clone() }),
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
    let (atom, error) = win(&t, op::REGISTER, &[class]);
    assert_eq!(error, 0);
    assert_ne!(atom, 0);
    let mut cs = [0; 80];
    cs[8..16].copy_from_slice(&base.to_le_bytes());
    cs[64..72].copy_from_slice(&atom.to_le_bytes());
    cs[32..36].copy_from_slice(&200u32.to_le_bytes());
    cs[36..40].copy_from_slice(&300u32.to_le_bytes());
    let create = t.page + 0x1000;
    t.mem.write(create, &cs).unwrap();
    fail.store(true, Ordering::Relaxed);
    assert_eq!(win(&t, op::CREATE, &[create]), (0, 50));
    assert!(callbacks.lock().unwrap().is_empty());
    assert_eq!(lock(&t.rt.windows).windows.class(atom as u16).unwrap().live, 0);
    fail.store(false, Ordering::Relaxed);
    fail_on.store(0x81, Ordering::Relaxed);
    assert_eq!(win(&t, op::CREATE, &[create]).0, 0);
    assert_eq!(&*callbacks.lock().unwrap(), &[0x81, 0x82]);
    callbacks.lock().unwrap().clear();
    fail_on.store(1, Ordering::Relaxed);
    assert_eq!(win(&t, op::CREATE, &[create]).0, 0);
    assert_eq!(&*callbacks.lock().unwrap(), &[0x81, 1, 2, 0x82]);
    callbacks.lock().unwrap().clear();
    fail_on.store(0, Ordering::Relaxed);
    let (hwnd, e) = win(&t, op::CREATE, &[create]);
    assert_eq!(e, 0);
    assert_ne!(hwnd, 0);
    events
        .lock()
        .unwrap()
        .extend([platform::video::WindowEvent::Size(hwnd, 300, 200), platform::video::WindowEvent::Close(hwnd)]);
    // A platform round trip pumps the injected native events before acknowledgement.
    assert_eq!(win(&t, op::SHOW, &[hwnd, 0]), (0, 0));
    let msg = t.page + 0x2000;
    assert_eq!(win(&t, op::PEEK, &[msg, hwnd, 5, 5, 1]), (1, 0));
    assert_eq!(t.mem.read_u64(msg + 24).unwrap(), 300 | (200 << 16));
    assert_eq!(win(&t, op::PEEK, &[msg, hwnd, 0x10, 0x10, 1]), (1, 0));
    assert_eq!(win(&t, op::DISPATCH, &[msg]), (0, 0));
    assert!(lock(&t.rt.windows).windows.get(hwnd).is_ok(), "native close is application policy");
    assert_eq!(win(&t, op::UNREGISTER, &[atom, base]), (0, 1412));
    assert_eq!(win(&t, op::DEFAULT, &[hwnd, 0x10]), (0, 0));
    assert_eq!(win(&t, op::GET, &[t.page + 0x2000, hwnd]), (u64::MAX, 1400));
    assert_eq!(win(&t, op::UNREGISTER, &[atom, base]), (1, 0));
    assert!(trace.lock().unwrap().iter().filter(|c| matches!(c, Video::Destroy { .. })).count() >= 4);
    client.stop();
    join.join().unwrap();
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
    assert_eq!(win(&t, op::PEEK, &[msg, 0, 0, 0, 1]), (0, 0));
    assert_eq!(win(&t, op::REGISTER, &[0]), (0, 998));
    assert_eq!(win(&t, op::CREATE, &[u64::MAX]), (0, 998));
    assert_eq!(win(&t, op::GET, &[0]), (u64::MAX, 998));
    assert_eq!(win(&t, op::QUIT, &[99]), (0, 0));
    assert_eq!(win(&t, op::PEEK, &[msg, 0, 0xffff, 0xffff, 0]), (1, 0));
    assert_eq!(win(&t, op::GET, &[msg, 0, 0xffff, 0xffff]), (0, 0));
    assert_eq!(t.mem.read_u64(msg + 16).unwrap(), 99);
    assert_eq!(win(&t, op::DISPATCH, &[msg]), (0, 0));
}
