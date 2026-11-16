//! End-to-end private bridge with deterministic SDL and guest callback doubles.
use super::*;
use nt_types::window as op;
use platform::{
    service::{Backend, Owner},
    video::Command as Video,
};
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
    let mut b = [0; 96];
    for (i, v) in args.iter().enumerate() {
        b[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
    }
    t.mem.write(at, &b).unwrap();
    assert_eq!(t.status(RawCall::new(Sysno::MinwineWindow, &[u64::from(operation), at, out])), NtStatus::SUCCESS);
    (t.mem.read_u64(out).unwrap(), t.mem.read_u32(out + 8).unwrap())
}
fn record(t: &T, at: u64) -> [u64; 8] {
    let mut r = [0; 8];
    for (i, slot) in r.iter_mut().enumerate() {
        *slot = t.mem.read_u64(at + 8 * i as u64).unwrap();
    }
    r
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
    assert_eq!(record(&t, rec)[5], base + 0x1000, "the class procedure, for user32 to call");
    assert_eq!(win(&t, op::CREATE_DONE, &[hwnd, 0]), (0, 0));
    assert!(lock(&t.rt.windows).windows.get(hwnd).is_err());
    assert_eq!(lock(&t.rt.windows).windows.class(atom as u16).unwrap().live, 0);
    let (hwnd, e) = win(&t, op::CREATE, &[create]);
    assert_eq!(e, 0);
    assert_eq!(win(&t, op::CREATE_DONE, &[hwnd, 1]), (hwnd, 0));
    events
        .lock()
        .unwrap()
        .extend([platform::video::WindowEvent::Size(hwnd, 300, 200), platform::video::WindowEvent::Close(hwnd)]);
    // A platform round trip pumps the injected native events before acknowledgement.
    assert_eq!(win(&t, op::SHOW, &[hwnd, 0]), (0, 0));
    let msg = t.page + 0x2000;
    assert_eq!(win(&t, op::PEEK, &[msg, hwnd, 5, 5, 1, rec]), (1, 0));
    assert_eq!(t.mem.read_u64(msg + 24).unwrap(), 300 | (200 << 16));
    assert_eq!(win(&t, op::PEEK, &[msg, hwnd, 0x10, 0x10, 1, rec]), (1, 0));
    // DispatchMessage names the procedure; user32 calls it.
    assert_eq!(win(&t, op::DISPATCH, &[hwnd, 0x10, 0, 0, rec]), (1, 0));
    assert_eq!(record(&t, rec)[0], nt_types::window::record::LOCAL);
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
    assert_eq!(t.mem.read_u64(msg + 16).unwrap(), 99);
    assert_eq!(win(&t, op::DISPATCH, &[0, 0x12, 99, 0, rec]), (0, 0));
    // A message whose parameters are pointers is never posted (run r1).
    assert_eq!(win(&t, op::POST, &[0, 0x0C, 0, 0x1000]), (0, 1159));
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
