//! M9 Task 30 (D460 to D463): window-bridge operation 113, DINPUT, end to
//! end: the selectors' argument checks, the bridge's errors and the
//! thread's queue.
use super::*;
use nt_layer::dinput::{
    self as model, ACQUIRED, CAPS, DEVICENOTREG, DISCL_BACKGROUND, DISCL_EXCLUSIVE, DISCL_FOREGROUND,
    DISCL_NONEXCLUSIVE, E_HANDLE, E_INVALIDARG, E_POINTER, GUID_JOYSTICK, GUID_SYS_KEYBOARD, GUID_SYS_MOUSE,
    INSTANCE_W, NOTACQUIRED, NOTBUFFERED, S_FALSE, S_OK, UNSUPPORTED,
};
use nt_types::window::{self as op, dinput as di};

fn win(t: &T, args: &[u64]) -> (u64, u32) {
    let at = t.page + 0x400;
    let out = t.page + 0x500;
    let mut b = [0; 96];
    for (i, v) in args.iter().enumerate() {
        b[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
    }
    t.mem.write(at, &b).unwrap();
    assert_eq!(t.status(RawCall::new(Sysno::MinwineWindow, &[u64::from(op::DINPUT), at, out])), NtStatus::SUCCESS);
    (t.mem.read_u64(out).unwrap(), t.mem.read_u32(out + 8).unwrap())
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
    t.mem.write(guid, &GUID_SYS_KEYBOARD).unwrap();
    assert_eq!(win(&t, &[di::STATUS, guid]), hr(S_OK));
    assert_eq!(win(&t, &[di::STATUS, 0]), hr(E_POINTER));
    assert_eq!(win(&t, &[di::STATUS, BAD]), (0, 998));
    assert_eq!(win(&t, &[di::FIND, guid, out, out]), hr(DEVICENOTREG));
    assert_eq!(win(&t, &[di::FIND, guid, 0, out]), hr(E_INVALIDARG));
    // CreateDevice.
    assert_eq!(win(&t, &[di::CREATE, 0, 0, 0]), hr(E_POINTER));
    assert_eq!(win(&t, &[di::CREATE, BAD, 0, 0]), (0, 998));
    t.mem.write(guid, &GUID_JOYSTICK).unwrap();
    assert_eq!(win(&t, &[di::CREATE, guid, 0, 0]), hr(DEVICENOTREG));
    t.mem.write(guid, &GUID_SYS_KEYBOARD).unwrap();
    let (v, e) = win(&t, &[di::CREATE, guid, 0, 0]);
    assert_eq!((v as u32, e), (S_OK, 0));
    let k = v >> 32;
    assert_ne!(k, 0);
    // A stale or unknown id is the bridge's ERROR_INVALID_HANDLE.
    for bad in [0, k + 1, k | 0x7FFF_0000, u64::MAX] {
        for s in [di::CLOSE, di::ACQUIRE, di::UNACQUIRE, di::POLL, di::SEND] {
            assert_eq!(win(&t, &[s, bad]), (0, 6), "selector {s} id {bad:#x}");
        }
        assert_eq!(win(&t, &[di::CAPS, bad, u64::from(CAPS), out]), (0, 6));
        assert_eq!(win(&t, &[di::DATA, bad, 24, out, 1, 0]), (0, 6));
        assert_eq!(win(&t, &[di::CREATE, guid, 0, bad.max(1)]), (0, 6));
    }
    // Sizes and buffers.
    assert_eq!(win(&t, &[di::CAPS, k, 45, out]), hr(E_INVALIDARG));
    assert_eq!(win(&t, &[di::CAPS, k, u64::from(CAPS), out]), hr(S_OK));
    assert_eq!(win(&t, &[di::CAPS, k, u64::from(CAPS), BAD]), (0, 998));
    assert_eq!(win(&t, &[di::INFO, k, 1, u64::from(INSTANCE_W), out]), hr(S_OK));
    assert_eq!(win(&t, &[di::INFO, k, 0, u64::from(INSTANCE_W), out]), hr(E_INVALIDARG));
    assert_eq!(win(&t, &[di::OBJECTS, k, 0, 1, out, 0, 2]), (127 << 32, 0));
    assert_eq!(win(&t, &[di::OBJECTS, k, 0x20, 1, out, 0, 2]), hr(E_INVALIDARG));
    assert_eq!(win(&t, &[di::OBJECT_INFO, k, 0x1E04, 2, 1, 576, out]), hr(S_OK));
    assert_eq!(win(&t, &[di::OBJECT_INFO, k, 0x1E, 1, 1, 576, out]), hr(model::OBJECTNOTFOUND));
    // The format: NULL, a bad pointer, then a keyboard format of one key.
    assert_eq!(win(&t, &[di::SET_FORMAT, k, 0]), hr(E_POINTER));
    assert_eq!(win(&t, &[di::SET_FORMAT, k, BAD]), (0, 998));
    let mut h = Vec::new();
    for v in [32u32, 24, 2, 4, 1, 0] {
        h.extend_from_slice(&v.to_le_bytes());
    }
    h.extend_from_slice(&objs.to_le_bytes());
    t.mem.write(fmt, &h).unwrap();
    let mut o = 0u64.to_le_bytes().to_vec();
    for v in [0u32, 0x8000_1E0C, 0, 0] {
        o.extend_from_slice(&v.to_le_bytes());
    }
    t.mem.write(objs, &o).unwrap();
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
    for (at, v) in [(0, 20u32), (4, 16), (8, 0), (12, 0), (16, 8)] {
        t.mem.write_u32(prop + at, v).unwrap();
    }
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
    t.mem.write(guid, &GUID_SYS_MOUSE).unwrap();
    let m = win(&t, &[di::CREATE, guid, 1, 0]).0 >> 32;
    assert_eq!(win(&t, &[di::ENUM, 2, 0, 1, 0, out, 0, 4]), (1 << 32, 0));
    assert_eq!(t.mem.read_u32(out + 36).unwrap(), 0x102);
    assert_eq!(win(&t, &[di::DATA, m, 24, out, 4, 0]), (4 << 32, 0), "S_OK, the count left");
    assert_eq!(win(&t, &[di::DATA, m, 16, out, 4, 0]), hr(NOTBUFFERED));
    assert_eq!(win(&t, &[di::CLOSE, m]), hr(S_OK));
    assert_eq!(win(&t, &[di::CLOSE, m]), (0, 6));
    assert_eq!(win(&t, &[di::CLOSE, k]), hr(S_OK));
    // The operation gives the calling thread no message queue (D463).
    assert!(!lock(&t.rt.windows).queues.has(t.rt.tid()));
    assert!(!t.rt.dinput_watch.load(std::sync::atomic::Ordering::Relaxed));
}
