//! Injected input (D1208): SendInput and the older keybd_event and
//! mouse_event, which Microsoft documents as superseded by it and which
//! take its path. The host delivers each event as it does the user's, to
//! the windows of this process only; an event that a low-level hook has to
//! see first goes on when that hook has answered, so the caller serves
//! sent messages until then, as Windows' SendInput does for a hook of the
//! calling thread.
use crate::old::ptr::{self, GuestPtr};
use crate::old::{MsgWaitForMultipleObjects, PeekMessageW, call_e};
use nt_types::Ptr;
use nt_types::abi::{InputKeyboard, InputMouse, Msg};
use nt_types::window::{self as op, InjectedInput, mouse as sel};

const INPUT_MOUSE: u32 = 0;
const INPUT_KEYBOARD: u32 = 1;
const INPUT_HARDWARE: u32 = 2;

const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;
const ERROR_NOACCESS: u32 = 998;

const QS_SENDMESSAGE: u32 = 0x40;
/// How long one wait for a low-level hook's answer sleeps, in milliseconds:
/// the answer of another thread's hook wakes nobody here.
const HOOK_POLL: u32 = 2;

/// The INPUT at `at` as the host takes it, or the error its type makes. A
/// type that is none does nothing, and counts as inserted (D1263).
fn read(at: u64) -> Result<Option<InjectedInput>, u32> {
    let m = GuestPtr::<InputMouse>::new(at).read();
    match m.ty {
        INPUT_MOUSE => Ok(Some(InjectedInput {
            extra: nt_types::wide(m.mi.extra_info),
            kind: INPUT_MOUSE,
            flags: m.mi.flags,
            time: m.mi.time,
            data: m.mi.mouse_data,
            x: m.mi.dx,
            y: m.mi.dy,
        })),
        INPUT_KEYBOARD => {
            let k = GuestPtr::<InputKeyboard>::new(at).read().ki;
            Ok(Some(InjectedInput {
                extra: nt_types::wide(k.extra_info),
                kind: INPUT_KEYBOARD,
                flags: k.flags,
                time: k.time,
                data: u32::from(k.vk),
                x: i32::from(k.scan),
                y: 0,
            }))
        }
        INPUT_HARDWARE => Err(ERROR_CALL_NOT_IMPLEMENTED),
        _ => Ok(None),
    }
}

/// Serve sent messages, a low-level hook's calls among them, until no input
/// waits for one.
fn pass_hooks() {
    loop {
        let mut m = Msg::default();
        PeekMessageW(nt_types::narrow(ptr::addr_of(&mut m)), 0, 0, 0, QS_SENDMESSAGE << 16);
        if call_e(op::MOUSE, &[sel::HELD]).0 == 0 {
            return;
        }
        MsgWaitForMultipleObjects(0, 0, 0, HOOK_POLL, QS_SENDMESSAGE);
    }
}

/// Inject `events`: how many went in, and the error that stopped the rest.
fn inject(events: &mut [InjectedInput]) -> (usize, u32) {
    let mut done = 0;
    while done < events.len() {
        let rest = &mut events[done..];
        let n = rest.len() as u64;
        let (v, e) = call_e(op::MOUSE, &[sel::SEND_INPUT, ptr::addr_of(&mut rest[0]), n]);
        if e != 0 {
            return (done, e);
        }
        done += (v & 0xFFFF) as usize;
        if v & sel::SEND_HELD != 0 {
            pass_hooks();
        }
        let stopped = (v >> 32) as u32;
        if stopped != 0 {
            return (done, stopped);
        }
    }
    (done, 0)
}

/// `UINT SendInput(UINT cInputs, LPINPUT pInputs, int cbSize)`: the number
/// of events inserted, in order (Learn). A `cbSize` that is not
/// `sizeof(INPUT)` and no inputs are ERROR_INVALID_PARAMETER; no array is
/// ERROR_NOACCESS in 64-bit code and ERROR_INVALID_PARAMETER in 32-bit; a
/// hardware input stops it with ERROR_CALL_NOT_IMPLEMENTED, the events before
/// it inserted (native run 51756426351, D1263). The last error stays as it
/// was when all went in (Task 27 r4 `si-*`).
#[unsafe(no_mangle)]
pub extern "system" fn SendInput(count: u32, inputs: Ptr, size: i32) -> u32 {
    let inputs = nt_types::wide(inputs);
    if size != size_of::<InputMouse>() as i32 || count == 0 {
        ptr::set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    }
    if inputs == 0 {
        ptr::set_last_error(if cfg!(target_pointer_width = "32") { ERROR_INVALID_PARAMETER } else { ERROR_NOACCESS });
        return 0;
    }
    let mut sent = 0;
    while sent < count {
        let mut part = [InjectedInput::default(); sel::SEND_MAX];
        let mut n = 0;
        let (mut bad, mut idle) = (0, false);
        while n < part.len() && sent + (n as u32) < count {
            match read(inputs + u64::from(sent + n as u32) * size_of::<InputMouse>() as u64) {
                Ok(Some(i)) => part[n] = i,
                Ok(None) => {
                    idle = true;
                    break;
                }
                Err(e) => {
                    bad = e;
                    break;
                }
            }
            n += 1;
        }
        let (done, e) = inject(&mut part[..n]);
        sent += done as u32;
        let e = if e != 0 { e } else { bad };
        if e != 0 {
            ptr::set_last_error(e);
            break;
        }
        sent += u32::from(idle);
    }
    sent
}

/// One event of the older functions; they return nothing, so a refusal
/// shows in the last error alone.
fn one(i: InjectedInput) {
    let e = inject(&mut [i]).1;
    if e != 0 {
        ptr::set_last_error(e);
    }
}

/// `void keybd_event(BYTE, BYTE, DWORD, ULONG_PTR)`
#[unsafe(no_mangle)]
pub extern "system" fn keybd_event(vk: u8, scan: u8, flags: u32, extra: Ptr) {
    one(InjectedInput {
        extra: nt_types::wide(extra),
        kind: INPUT_KEYBOARD,
        flags,
        time: 0,
        data: u32::from(vk),
        x: i32::from(scan),
        y: 0,
    });
}

/// `void mouse_event(DWORD, DWORD, DWORD, DWORD, ULONG_PTR)`
#[unsafe(no_mangle)]
pub extern "system" fn mouse_event(flags: u32, dx: u32, dy: u32, data: u32, extra: Ptr) {
    one(InjectedInput {
        extra: nt_types::wide(extra),
        kind: INPUT_MOUSE,
        flags,
        time: 0,
        data,
        x: dx as i32,
        y: dy as i32,
    });
}
