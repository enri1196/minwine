//! M9 Task 30 (D460 to D463): window-bridge operation 113, DINPUT, end to
//! end: the selectors' argument checks, the bridge's errors and the
//! thread's queue.
use super::*;
use guest_mem::GuestPtr;
use nt_layer::dinput::{
    self as model, ACQUIRED, DEVICENOTREG, DISCL_BACKGROUND, DISCL_EXCLUSIVE, DISCL_FOREGROUND, DISCL_NONEXCLUSIVE,
    E_HANDLE, E_INVALIDARG, E_POINTER, GUID_JOYSTICK, GUID_SYS_KEYBOARD, GUID_SYS_MOUSE, Guid, INPUTLOST, NOTACQUIRED,
    NOTBUFFERED, S_FALSE, S_OK, UNSUPPORTED,
};
use nt_types::abi::{
    DiDataFormat, DiDevCaps, DiDeviceInstanceW, DiDeviceObjectInstanceW, DiObjectDataFormat, DiPropDword, DiPropHeader,
};
use nt_types::window::{self as op, WindowCall, WindowResult, dinput as di};

fn win(t: &T, args: &[u64]) -> (u64, u32) {
    let at = t.page + 0x400;
    let out = t.page + 0x500;
    let mut call = WindowCall::default();
    call.args[..args.len()].copy_from_slice(args);
    t.mem.write_pod(GuestPtr::new(at), &call).unwrap();
    assert_eq!(t.status(RawCall::new(Sysno::MinwineWindow, &[u64::from(op::DINPUT), at, out])), NtStatus::SUCCESS);
    let r = t.mem.read_pod(GuestPtr::<WindowResult>::new(out)).unwrap();
    (r.value, r.error)
}

/// The size of structure `T`, as a selector's argument.
fn size<T>() -> u64 {
    size_of::<T>() as u64
}

/// A DIDATAFORMAT at `fmt` of `size` bytes and `flags`, its objects at
/// `objs`: each `(GUID address or 0, dwOfs, dwType)`.
fn put_format(t: &T, fmt: u64, objs: u64, flags: u32, size: u32, list: &[(u64, u32, u32)]) {
    let format = DiDataFormat {
        size: size_of::<DiDataFormat>() as u32,
        obj_size: size_of::<DiObjectDataFormat>() as u32,
        flags,
        data_size: size,
        num_objs: list.len() as u32,
        _pad0: [0; 4],
        objects: objs,
    };
    t.mem.write_pod(GuestPtr::new(fmt), &format).unwrap();
    let array = GuestPtr::<DiObjectDataFormat>::new(objs);
    for (i, &(guid, ofs, ty)) in list.iter().enumerate() {
        t.mem.write_pod(array.add(i), &DiObjectDataFormat { guid, ofs, ty, flags: 0, _pad0: [0; 4] }).unwrap();
    }
}

/// The GUID `g` at `at`.
fn put_guid(t: &T, at: u64, g: &Guid) {
    t.mem.write_pod(GuestPtr::new(at), g).unwrap();
}

/// An HRESULT answer with the bridge's error 0.
fn hr(code: u32) -> (u64, u32) {
    (u64::from(code), 0)
}

const BAD: u64 = 0x10;

/// Every selector's argument checks and the bridge's own errors: an
/// unknown selector, a stale id, a guest buffer it cannot use.
#[test]
fn task_30_dinput_operation_checks_its_arguments() {
    let t = T::new("window-task30-dinput");
    let (guid, out, fmt, objs) = (t.page + 0x2000, t.page + 0x3000, t.page + 0x2100, t.page + 0x2200);
    assert_eq!(win(&t, &[99]), (0, 87));
    // The list and the status (digest 4).
    assert_eq!(win(&t, &[di::ENUM, 0, 0, 0, 1, out, 0, 4]), (2 << 32, 0));
    assert_eq!(win(&t, &[di::ENUM, 0xFF, 0, 0, 1, out, 0, 4]), hr(E_INVALIDARG));
    assert_eq!(win(&t, &[di::ENUM, 0, 2, 0, 1, out, 0, 4]), hr(E_INVALIDARG));
    assert_eq!(win(&t, &[di::ENUM, 0, 0, 0, 1, BAD, 0, 4]), (0, 998));
    put_guid(&t, guid, &GUID_SYS_KEYBOARD);
    assert_eq!(win(&t, &[di::STATUS, guid]), hr(S_OK));
    assert_eq!(win(&t, &[di::STATUS, 0]), hr(E_POINTER));
    assert_eq!(win(&t, &[di::STATUS, BAD]), (0, 998));
    assert_eq!(win(&t, &[di::FIND, guid, out, out]), hr(DEVICENOTREG));
    assert_eq!(win(&t, &[di::FIND, guid, 0, out]), hr(E_INVALIDARG));
    // CreateDevice.
    assert_eq!(win(&t, &[di::CREATE, 0, 0, 0]), hr(E_POINTER));
    assert_eq!(win(&t, &[di::CREATE, BAD, 0, 0]), (0, 998));
    put_guid(&t, guid, &GUID_JOYSTICK);
    assert_eq!(win(&t, &[di::CREATE, guid, 0, 0]), hr(DEVICENOTREG));
    put_guid(&t, guid, &GUID_SYS_KEYBOARD);
    let (v, e) = win(&t, &[di::CREATE, guid, 0, 0]);
    assert_eq!((v as u32, e), (S_OK, 0));
    let k = v >> 32;
    assert_ne!(k, 0);
    // A stale or unknown id is the bridge's ERROR_INVALID_HANDLE.
    for bad in [0, k + 1, k | 0x7FFF_0000, u64::MAX] {
        for s in [di::CLOSE, di::ACQUIRE, di::UNACQUIRE, di::POLL, di::SEND] {
            assert_eq!(win(&t, &[s, bad]), (0, 6), "selector {s} id {bad:#x}");
        }
        assert_eq!(win(&t, &[di::CAPS, bad, size::<DiDevCaps>(), out]), (0, 6));
        assert_eq!(win(&t, &[di::DATA, bad, 24, out, 1, 0]), (0, 6));
        assert_eq!(win(&t, &[di::CREATE, guid, 0, bad.max(1)]), (0, 6));
    }
    // Sizes and buffers.
    assert_eq!(win(&t, &[di::CAPS, k, 45, out]), hr(E_INVALIDARG));
    assert_eq!(win(&t, &[di::CAPS, k, size::<DiDevCaps>(), out]), hr(S_OK));
    assert_eq!(win(&t, &[di::CAPS, k, size::<DiDevCaps>(), BAD]), (0, 998));
    assert_eq!(win(&t, &[di::INFO, k, 1, size::<DiDeviceInstanceW>(), out]), hr(S_OK));
    assert_eq!(win(&t, &[di::INFO, k, 0, size::<DiDeviceInstanceW>(), out]), hr(E_INVALIDARG));
    assert_eq!(win(&t, &[di::OBJECTS, k, 0, 1, out, 0, 2]), (127 << 32, 0));
    assert_eq!(win(&t, &[di::OBJECTS, k, 0x20, 1, out, 0, 2]), hr(E_INVALIDARG));
    assert_eq!(win(&t, &[di::OBJECT_INFO, k, 0x1E04, 2, 1, size::<DiDeviceObjectInstanceW>(), out]), hr(S_OK));
    assert_eq!(
        win(&t, &[di::OBJECT_INFO, k, 0x1E, 1, 1, size::<DiDeviceObjectInstanceW>(), out]),
        hr(model::OBJECTNOTFOUND)
    );
    // The format: NULL, a bad pointer, then a keyboard format of one key.
    assert_eq!(win(&t, &[di::SET_FORMAT, k, 0]), hr(E_POINTER));
    assert_eq!(win(&t, &[di::SET_FORMAT, k, BAD]), (0, 998));
    put_format(&t, fmt, objs, 2, 4, &[(0, 0, 0x8000_1E0C)]);
    assert_eq!(win(&t, &[di::SET_FORMAT, k, fmt]), hr(S_OK));
    // Levels: no window of the process is a valid one here.
    let (fg, bg, ex, ne) = (
        u64::from(DISCL_FOREGROUND),
        u64::from(DISCL_BACKGROUND),
        u64::from(DISCL_EXCLUSIVE),
        u64::from(DISCL_NONEXCLUSIVE),
    );
    assert_eq!(win(&t, &[di::SET_COOP, k, 0, fg | ne]), hr(E_HANDLE));
    assert_eq!(win(&t, &[di::SET_COOP, k, 0x7777, bg | ne]), hr(E_HANDLE));
    assert_eq!(win(&t, &[di::SET_COOP, k, 0, fg | bg | ne]), hr(E_INVALIDARG));
    let desktop = crate::geometry::DESKTOP_HWND;
    assert_eq!(win(&t, &[di::SET_COOP, k, desktop, bg | ex]), hr(UNSUPPORTED));
    // Properties: a NULL header, a bad one, a bad output.
    let prop = t.page + 0x2800;
    assert_eq!(win(&t, &[di::GET_PROP, k, 1, 0, out]), hr(E_INVALIDARG));
    assert_eq!(win(&t, &[di::GET_PROP, k, 1, BAD, out]), (0, 998));
    let header =
        DiPropHeader { size: size::<DiPropDword>() as u32, header_size: size::<DiPropHeader>() as u32, obj: 0, how: 0 };
    t.mem.write_pod(GuestPtr::new(prop), &DiPropDword { header, data: 8 }).unwrap();
    assert_eq!(win(&t, &[di::GET_PROP, k, 1, prop, BAD]), (0, 998));
    assert_eq!(win(&t, &[di::GET_PROP, k, 1, prop, out]), hr(S_OK));
    assert_eq!(win(&t, &[di::SET_PROP, k, 1, prop]), hr(S_OK));
    // Acquisition with the default level (background, non-exclusive).
    assert_eq!(win(&t, &[di::POLL, k]), hr(NOTACQUIRED));
    assert_eq!(win(&t, &[di::ACQUIRE, k]), hr(S_OK));
    assert_eq!(win(&t, &[di::ACQUIRE, k]), hr(S_FALSE));
    assert_eq!(win(&t, &[di::SET_FORMAT, k, fmt]), hr(ACQUIRED));
    assert_eq!(win(&t, &[di::STATE, k, 4, out]), hr(S_OK));
    assert_eq!(win(&t, &[di::STATE, k, 256, out]), hr(E_INVALIDARG));
    assert_eq!(win(&t, &[di::STATE, k, 4, BAD]), (0, 998));
    assert_eq!(win(&t, &[di::DATA, k, 24, out, 4, 0]), hr(S_OK));
    assert_eq!(win(&t, &[di::DATA, k, 16, out, 4, 0]), hr(E_INVALIDARG));
    assert_eq!(win(&t, &[di::SEND, k]), hr(model::E_NOTIMPL));
    assert_eq!(win(&t, &[di::NOTIFY, k, 0]), hr(ACQUIRED));
    assert_eq!(win(&t, &[di::UNACQUIRE, k]), hr(S_OK));
    // No in-process NT layer here: every handle is unknown.
    assert_eq!(win(&t, &[di::NOTIFY, k, 0x1234]), hr(E_HANDLE));
    assert_eq!(win(&t, &[di::NOTIFY, k, 0]), hr(S_OK));
    assert_eq!(win(&t, &[di::SET_PROP, k, 1, prop]), hr(S_OK));
    // A legacy mouse: legacy types, 16-byte records.
    put_guid(&t, guid, &GUID_SYS_MOUSE);
    let m = win(&t, &[di::CREATE, guid, 1, 0]).0 >> 32;
    assert_eq!(win(&t, &[di::ENUM, 2, 0, 1, 0, out, 0, 4]), (1 << 32, 0));
    assert_eq!(t.mem.read_pod(GuestPtr::<DiDeviceInstanceW>::new(out)).unwrap().dev_type, 0x102);
    assert_eq!(win(&t, &[di::DATA, m, 24, out, 4, 0]), (4 << 32, 0), "S_OK, the count left");
    assert_eq!(win(&t, &[di::DATA, m, 16, out, 4, 0]), hr(NOTBUFFERED));
    assert_eq!(win(&t, &[di::CLOSE, m]), hr(S_OK));
    assert_eq!(win(&t, &[di::CLOSE, m]), (0, 6));
    assert_eq!(win(&t, &[di::CLOSE, k]), hr(S_OK));
    // The operation gives the calling thread no message queue (D463).
    assert!(!lock(&t.rt.windows).queues.has(t.rt.tid()));
    assert!(!t.rt.dinput_watch.load(std::sync::atomic::Ordering::Relaxed));
}

/// A platform double for game controllers: the gamepad part starts with a
/// pad and a joystick connected; the test injects records.
struct Controllers {
    events: std::sync::Arc<std::sync::Mutex<Vec<platform::gamepad::PadEvent>>>,
    starts: std::sync::Arc<std::sync::atomic::AtomicU32>,
}
impl platform::service::Backend for Controllers {
    fn tid(&self) -> u32 {
        123
    }
    fn initialize_video(&mut self) -> Result<String, String> {
        Err("no video in this test".into())
    }
    fn pump(&mut self) {}
    fn shutdown(&mut self) {}
    fn gamepad(&mut self, c: platform::gamepad::Command) -> Result<Vec<u8>, String> {
        use platform::gamepad::{Command as G, JoystickInfo, JoystickState, PadEvent, PadInfo, PadPower, PadState};
        match c {
            G::Start { .. } => {
                self.starts.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let pad = PadInfo {
                    instance: 7,
                    name: "pad".into(),
                    vendor: 0x045e,
                    product: 0x028e,
                    version: 1,
                    wireless: false,
                    rumble: true,
                    power: PadPower::Wired,
                    path: None,
                    serial: None,
                };
                let stick = JoystickInfo {
                    instance: 9,
                    name: "stick".into(),
                    vendor: 0x044f,
                    product: 0xb10a,
                    version: 1,
                    axes: 3,
                    buttons: 12,
                    hats: 1,
                };
                let at_rest = JoystickState { axes: vec![0; 3], buttons: 0, hats: vec![0] };
                let mut e = self.events.lock().unwrap();
                e.push(PadEvent::Added(pad, PadState::default()));
                e.push(PadEvent::JoystickAdded(stick, at_rest));
                Ok(Vec::new())
            }
            G::Rumble { .. } => Ok(Vec::new()),
            G::TestStep => Err("no script".into()),
        }
    }
    fn pad_events(&mut self) -> Vec<platform::gamepad::PadEvent> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }
    fn pads_open(&self) -> bool {
        true
    }
}

/// D463: the gamepad part starts at the first DirectInput call that may
/// involve a game controller, once, and the pad waker feeds the devices
/// after every pump, without any call; removal is DIERR_INPUTLOST.
#[test]
fn task_30_game_controllers_start_on_demand_and_follow_the_pumps() {
    use platform::gamepad::{JoystickState, PadEvent};
    let t = T::new("window-task30-controllers");
    let events: std::sync::Arc<std::sync::Mutex<Vec<PadEvent>>> = Default::default();
    let starts: std::sync::Arc<std::sync::atomic::AtomicU32> = Default::default();
    let (mut owner, client) =
        platform::service::Owner::new(Controllers { events: events.clone(), starts: starts.clone() });
    t.rt.platform.set(client.clone()).unwrap();
    let join = std::thread::spawn(move || owner.run(|| {}));
    let (guid, out, fmt, objs, xguid) =
        (t.page + 0x2000, t.page + 0x3000, t.page + 0x2100, t.page + 0x2200, t.page + 0x2300);
    // The keyboard's and mouse's calls start nothing.
    assert_eq!(win(&t, &[di::ENUM, 3, 0, 0, 1, out, 0, 4]), (1 << 32, 0));
    assert_eq!(win(&t, &[di::ENUM, 2, 0, 1, 1, out, 0, 4]), (1 << 32, 0));
    put_guid(&t, guid, &GUID_SYS_KEYBOARD);
    assert_eq!(win(&t, &[di::STATUS, guid]), hr(S_OK));
    assert_eq!(win(&t, &[di::CREATE, guid, 0, 0]).0 as u32, S_OK);
    put_guid(&t, guid, &model::GUID_SYS_MOUSE_EM);
    assert_eq!(win(&t, &[di::STATUS, guid]), hr(S_FALSE));
    assert_eq!(t.rt.gamepad_start.get(), None);
    // EnumDevices of every device starts it: the pad and the joystick of
    // the first pump are listed by its answer.
    assert_eq!(win(&t, &[di::ENUM, 0, 0, 0, 1, out, 0, 8]), (4 << 32, 0));
    assert_eq!(t.rt.gamepad_start.get(), Some(&true));
    let listed = GuestPtr::<DiDeviceInstanceW>::new(out);
    assert_eq!(t.mem.read_pod(listed.add(2)).unwrap().dev_type, 0x1_0215, "the pad");
    let stick = t.mem.read_pod(listed.add(3)).unwrap().instance;
    assert_eq!(stick, model::instance_guid(0x044f, 0xb10a, 0));
    assert_eq!(win(&t, &[di::ENUM, 4, 0, 0, 1, out, 0, 8]), (2 << 32, 0));
    assert_eq!(starts.load(std::sync::atomic::Ordering::Relaxed), 1, "once");
    // The joystick: X and button 0, background non-exclusive, acquired.
    put_guid(&t, guid, &stick);
    let (v, e) = win(&t, &[di::CREATE, guid, 0, 0]);
    assert_eq!((v as u32, e), (S_OK, 0));
    let j = v >> 32;
    put_guid(&t, xguid, &model::GUID_X_AXIS);
    let list = [
        (xguid, 0u32, model::DIDFT_AXIS | model::DIDFT_ANYINSTANCE),
        (0, 4, model::DIDFT_BUTTON | model::DIDFT_ANYINSTANCE),
    ];
    put_format(&t, fmt, objs, model::DIDF_ABSAXIS, 8, &list);
    assert_eq!(win(&t, &[di::SET_FORMAT, j, fmt]), hr(S_OK));
    let (bg, ex) = (u64::from(DISCL_BACKGROUND), u64::from(DISCL_EXCLUSIVE));
    let desktop = crate::geometry::DESKTOP_HWND;
    assert_eq!(win(&t, &[di::SET_COOP, j, desktop, bg | ex]), hr(S_OK), "background exclusive (D462)");
    assert_eq!(win(&t, &[di::ACQUIRE, j]), hr(S_OK));
    assert_eq!(win(&t, &[di::POLL, j]), hr(S_FALSE));
    let read = |t: &T| {
        assert_eq!(win(t, &[di::STATE, j, 8, out]), hr(S_OK));
        (t.mem.read_u32(out).unwrap(), t.mem.read_vec(out + 4, 1).unwrap()[0])
    };
    assert_eq!(read(&t), (32768, 0));
    // A pump's state reaches the device with no call in between.
    events
        .lock()
        .unwrap()
        .push(PadEvent::JoystickState(9, JoystickState { axes: vec![32767, 0, 0], buttons: 1, hats: vec![0] }));
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while read(&t) != (65535, 0x80) {
        assert!(std::time::Instant::now() < deadline, "timed out waiting for the joystick's state");
        std::thread::sleep(Duration::from_millis(2));
    }
    // The joystick goes: its acquired device is lost.
    events.lock().unwrap().push(PadEvent::JoystickRemoved(9));
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while win(&t, &[di::STATE, j, 8, out]) != hr(INPUTLOST) {
        assert!(std::time::Instant::now() < deadline, "timed out waiting for the removal");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(win(&t, &[di::ACQUIRE, j]), hr(model::UNPLUGGED));
    put_guid(&t, guid, &stick);
    assert_eq!(win(&t, &[di::STATUS, guid]), hr(S_FALSE), "known and gone");
    assert!(!lock(&t.rt.windows).queues.has(t.rt.tid()));
    client.stop();
    join.join().unwrap();
}
