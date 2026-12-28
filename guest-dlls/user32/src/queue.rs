//! The thread's message queue: posting, retrieval and dispatch, the waits that also
//! watch the queue, and the timers (M9 Task 23).

use guest_common::field;
use nt_types::abi::Msg;
use nt_types::window::{self as op, MessageRecord, record as rec};

use crate::bridge::{Win32, ask, error, fail, set_last};
use crate::handle::{Handle, Hwnd};
use crate::imports as k;
use crate::message::{Charset, LParam, LResult, Message, TimerFn, WParam, wm};
use crate::proc::{Guard, convert_char};
use crate::ptr::{FnPtr, GuestPtr, thread_id};
use crate::send::{Receipt, is_message, same_dpi, serve};
use crate::window::{Window, target_of};
use crate::{cursor, hooks, idle, mouse, station};

// ------------------------------------------------------------ posting

/// Queues hold characters in UTF-16; GetMessageA converts back.
fn queued(m: Message, from: Charset) -> Message {
    if from.is_ansi() { m.with_wp(convert_char(m.id, m.wp, Charset::Unicode)) } else { m }
}

/// `PostMessage`: `m` into the queue of its window's thread.
pub(crate) fn post(m: Message, from: Charset) -> u32 {
    if !is_message(m.id) {
        return 0;
    }
    let m = queued(m, from);
    // P13 (D1316): atoms and global memory do not go to another process.
    if ::dde::is_dde(m.id)
        && let Some(sent) = crate::dde::posted_elsewhere(m.hwnd.wide(), m.id, m.wp.wide(), m.lp.wide())
    {
        return u32::from(sent);
    }
    ask(op::POST, (m.hwnd, m.id, m.wp, m.lp)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn PostMessageW(hwnd: Hwnd, message: u32, wp: WParam, lp: LParam) -> u32 {
    post(Message::new(hwnd, message, wp, lp), Charset::Unicode)
}

#[unsafe(no_mangle)]
pub extern "system" fn PostMessageA(hwnd: Hwnd, message: u32, wp: WParam, lp: LParam) -> u32 {
    post(Message::new(hwnd, message, wp, lp), Charset::Ansi)
}

fn post_thread(thread: u32, m: Message, from: Charset) -> u32 {
    if !is_message(m.id) {
        return 0;
    }
    let m = queued(m, from);
    ask(op::POST_THREAD, (thread, m.id, m.wp, m.lp)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn PostThreadMessageW(thread: u32, message: u32, wp: WParam, lp: LParam) -> u32 {
    post_thread(thread, Message::new(Hwnd::NULL, message, wp, lp), Charset::Unicode)
}

#[unsafe(no_mangle)]
pub extern "system" fn PostThreadMessageA(thread: u32, message: u32, wp: WParam, lp: LParam) -> u32 {
    post_thread(thread, Message::new(Hwnd::NULL, message, wp, lp), Charset::Ansi)
}

#[unsafe(no_mangle)]
pub extern "system" fn PostQuitMessage(code: i32) {
    let _: u64 = ask(op::QUIT, (code as u32,)).told();
}

// ------------------------------------------------------------ retrieval

/// `GetMessage` or `PeekMessage` with its `PM_*` flags.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Retrieval {
    Get,
    Peek(u32),
}

/// What is looked for: a window's messages, or every one of the thread, between two
/// numbers.
#[derive(Clone, Copy)]
struct Wanted {
    hwnd: Hwnd,
    min: u32,
    max: u32,
}

/// Serve sent work and callback results until a message (or, for PeekMessage, nothing)
/// is found.
fn retrieve(msg: GuestPtr<Msg>, wanted: Wanted, how: Retrieval, to: Charset) -> i32 {
    /// PM_REMOVE.
    const REMOVE: u32 = 1;
    let get = how == Retrieval::Get;
    let (operation, flags) = match how {
        Retrieval::Get => (op::GET, REMOVE),
        Retrieval::Peek(flags) => (op::PEEK, flags),
    };
    let remove = flags & REMOVE != 0;
    // GetMessage tells WH_FOREGROUNDIDLE before it waits (D442). The first wait also ends
    // WaitForInputIdle (D1201).
    let idle_hook = || get && (hooks::installed(hooks::WH_FOREGROUNDIDLE) || idle::untold());
    let mut idle = idle_hook();
    let mut receipt = Receipt::NONE;
    loop {
        let mut r = MessageRecord::default();
        let record = GuestPtr::of(&mut r);
        let Wanted { hwnd, min, max } = wanted;
        let reply = ask(operation, (msg, hwnd, min, max, flags, record, idle, receipt.id, receipt.answer));
        receipt = Receipt::NONE;
        if !reply.error().is_success() {
            return reply.told();
        }
        let found: i32 = reply.quiet();
        match r.kind {
            rec::SENT | rec::CALLBACK => {
                receipt = serve(&r);
                idle = idle_hook();
            }
            rec::IDLE => {
                idle = false;
                idle::tell();
                foreground_idle();
            }
            // The caret's blink: user32's own timer (M9 Task 26, D369).
            rec::CARET => cursor::caret_blink(),
            // A pointer record: hit test, activation, WM_SETCURSOR (M9 Task 28, D430),
            // then retrieve again.
            rec::POINTER => mouse::complete(&r),
            rec::MESSAGE_KIND => {
                // WH_KEYBOARD or WH_MOUSE for hardware input, then WH_GETMESSAGE, which
                // may change the MSG (D442).
                if hooks::input_blocked(msg, &r, remove) {
                    continue;
                }
                let hooked = hooks::installed(hooks::WH_GETMESSAGE);
                if hooked {
                    let removed = WParam::number(u64::from(remove));
                    hooks::call(hooks::WH_GETMESSAGE, hooks::HC_ACTION, removed, LParam::at(msg));
                }
                if to.is_ansi() {
                    let wp = field!(msg, Msg.w_param);
                    let shown =
                        convert_char(field!(msg, Msg.message).read(), WParam::number(nt_types::wide(wp.read())), to);
                    wp.write(shown.raw());
                }
                // The answer is about the message the hook left (native run D35).
                if hooked && get {
                    return i32::from(field!(msg, Msg.message).read() != wm::QUIT);
                }
                return found;
            }
            _ => {
                if found == 0 && !get {
                    idle::tell();
                }
                return found;
            }
        }
    }
}

/// WH_FOREGROUNDIDLE when this thread is the foreground thread (Learn,
/// ForegroundIdleProc: "the foreground thread is about to become idle").
fn foreground_idle() {
    if !hooks::installed(hooks::WH_FOREGROUNDIDLE) {
        return;
    }
    let foreground = Hwnd::from_wide(crate::focus::GetForegroundWindow());
    if !foreground.is_null() && foreground.thread() == thread_id() {
        hooks::call(hooks::WH_FOREGROUNDIDLE, hooks::HC_ACTION, WParam::ZERO, LParam::ZERO);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn PeekMessageW(msg: GuestPtr<Msg>, hwnd: Hwnd, min: u32, max: u32, flags: u32) -> u32 {
    retrieve(msg, Wanted { hwnd, min, max }, Retrieval::Peek(flags), Charset::Unicode) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn PeekMessageA(msg: GuestPtr<Msg>, hwnd: Hwnd, min: u32, max: u32, flags: u32) -> u32 {
    retrieve(msg, Wanted { hwnd, min, max }, Retrieval::Peek(flags), Charset::Ansi) as u32
}

/// -1 for a failure.
#[unsafe(no_mangle)]
pub extern "system" fn GetMessageW(msg: GuestPtr<Msg>, hwnd: Hwnd, min: u32, max: u32) -> i32 {
    retrieve(msg, Wanted { hwnd, min, max }, Retrieval::Get, Charset::Unicode)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMessageA(msg: GuestPtr<Msg>, hwnd: Hwnd, min: u32, max: u32) -> i32 {
    retrieve(msg, Wanted { hwnd, min, max }, Retrieval::Get, Charset::Ansi)
}

#[unsafe(no_mangle)]
pub extern "system" fn TranslateMessage(msg: GuestPtr<Msg>) -> u32 {
    // A NULL or bad MSG faults in the caller, as on Windows (r2 `tm-null-exception`).
    field!(msg, Msg.message).read_once();
    ask(op::TRANSLATE, (msg,)).told()
}

fn dispatch(msg: GuestPtr<Msg>, from: Charset) -> LResult {
    if msg.is_null() {
        return fail(error::NOACCESS);
    }
    let msg = msg.read();
    let m = Message::new(
        Hwnd::new(msg.hwnd),
        msg.message,
        WParam::number(nt_types::wide(msg.w_param)),
        LParam::new(msg.l_param),
    );
    if !is_message(m.id) {
        return LResult::ZERO;
    }
    let mut r = MessageRecord::default();
    let reply = ask(op::DISPATCH, (m.hwnd, m.id, m.wp, m.lp, GuestPtr::of(&mut r)));
    if !reply.error().is_success() {
        return fail(reply.error());
    }
    match r.kind {
        // TIMERPROC(hwnd, WM_TIMER, id, time); an exception is swallowed.
        rec::TIMER => station::timer_guard().timer(FnPtr::new(r.proc), m.hwnd, m.id, m.wp, msg.time),
        rec::LOCAL => target_of(&r).call_in_context(same_dpi(&r), Guard::None, m, from),
        _ => LResult::ZERO,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DispatchMessageW(msg: GuestPtr<Msg>) -> LResult {
    dispatch(msg, Charset::Unicode)
}

#[unsafe(no_mangle)]
pub extern "system" fn DispatchMessageA(msg: GuestPtr<Msg>) -> LResult {
    dispatch(msg, Charset::Ansi)
}

// ------------------------------------------------------------ waits

const WAIT_FAILED: u32 = u32::MAX;
const WAIT_ABANDONED_0: u32 = 0x80;
const WAIT_IO_COMPLETION: u32 = 0xC0;
const WAIT_TIMEOUT: u32 = 258;
const STATUS_USER_APC: u32 = 0xC0;
const STATUS_ALERTED: u32 = 0x101;
const STATUS_TIMEOUT: u32 = 0x102;

#[unsafe(no_mangle)]
pub extern "system" fn MsgWaitForMultipleObjectsEx(
    count: u32,
    handles: GuestPtr<Handle>,
    ms: u32,
    mask: u32,
    flags: u32,
) -> u32 {
    let status: u32 = match ask(op::MSGWAIT, (count, handles, ms, mask, flags)).ok() {
        Ok(status) => status,
        Err(e) => {
            set_last(e);
            return WAIT_FAILED;
        }
    };
    match status {
        // WAIT_OBJECT_0 + i (the queue at i == count) and WAIT_ABANDONED_0 + i.
        s if s <= count || (WAIT_ABANDONED_0..=WAIT_ABANDONED_0.saturating_add(count)).contains(&s) => s,
        STATUS_USER_APC => {
            // Queued user APCs run before the call returns (D245, D249).
            k::NtTestAlert();
            WAIT_IO_COMPLETION
        }
        STATUS_ALERTED => WAIT_IO_COMPLETION,
        STATUS_TIMEOUT => WAIT_TIMEOUT,
        status => {
            set_last(Win32(k::RtlNtStatusToDosError(status)));
            WAIT_FAILED
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn MsgWaitForMultipleObjects(
    count: u32,
    handles: GuestPtr<Handle>,
    all: u32,
    ms: u32,
    mask: u32,
) -> u32 {
    /// MWMO_WAITALL.
    const WAIT_ALL: u32 = 1;
    MsgWaitForMultipleObjectsEx(count, handles, ms, mask, if all != 0 { WAIT_ALL } else { 0 })
}

/// Wait for new input of any kind.
#[unsafe(no_mangle)]
pub extern "system" fn WaitMessage() -> u32 {
    const QS_ALLINPUT: u32 = 0x1CFF;
    u32::from(MsgWaitForMultipleObjectsEx(0, GuestPtr::null(), u32::MAX, QS_ALLINPUT, 0) != WAIT_FAILED)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetQueueStatus(flags: u32) -> u32 {
    ask(op::QUEUE_STATUS, (flags,)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetInputState() -> u32 {
    ask(op::INPUT_STATE, ()).told()
}

/// What `op::MESSAGE_INFO` tells of the thread's last message.
mod info {
    pub(super) const TIME: u32 = 0;
    pub(super) const POS: u32 = 1;
    pub(super) const EXTRA: u32 = 2;
    pub(super) const SET_EXTRA: u32 = 3;
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMessageTime() -> i32 {
    ask(op::MESSAGE_INFO, (info::TIME,)).told()
}

/// The point in two halves, as `GET_X_LPARAM` takes it.
#[unsafe(no_mangle)]
pub extern "system" fn GetMessagePos() -> u32 {
    ask(op::MESSAGE_INFO, (info::POS,)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMessageExtraInfo() -> LParam {
    ask(op::MESSAGE_INFO, (info::EXTRA,)).told()
}

/// `LPARAM SetMessageExtraInfo(LPARAM lParam)`: the thread's value, which
/// GetMessageExtraInfo answers until the next message; the one before.
#[unsafe(no_mangle)]
pub extern "system" fn SetMessageExtraInfo(value: LParam) -> LParam {
    ask(op::MESSAGE_INFO, (info::SET_EXTRA, value)).told()
}

/// `void SetLastErrorEx(DWORD dwErrCode, DWORD dwType)`: SetLastError; the type is
/// ignored (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SetLastErrorEx(error: u32, _kind: u32) {
    set_last(Win32(error));
}

// ------------------------------------------------------------ timers

/// `UINT_PTR SetTimer(HWND, UINT_PTR id, UINT ms, TIMERPROC)`: the timer's ID, which is
/// WM_TIMER's wParam.
#[unsafe(no_mangle)]
pub extern "system" fn SetTimer(hwnd: Hwnd, id: WParam, ms: u32, f: FnPtr<TimerFn>) -> WParam {
    ask(op::SET_TIMER, (hwnd, id, ms, f)).told()
}

/// `UINT_PTR SetCoalescableTimer(HWND, UINT_PTR id, UINT elapse, TIMERPROC,
/// ULONG tolerance)` (D1314): SetTimer, which may fire up to `tolerance` later
/// to save power. Here it fires on time, which every tolerance allows. Learn:
/// a tolerance past 0x7FFFFFF5 other than TIMERV_NO_COALESCING, or a sum past
/// 0x7FFFFFFF, is ERROR_INVALID_PARAMETER.
#[unsafe(no_mangle)]
pub extern "system" fn SetCoalescableTimer(
    hwnd: Hwnd,
    id: WParam,
    ms: u32,
    f: FnPtr<TimerFn>,
    tolerance: u32,
) -> WParam {
    const NO_COALESCING: u32 = u32::MAX;
    const LONGEST: u32 = 0x7FFF_FFFF;
    let most = LONGEST - 10;
    if tolerance != NO_COALESCING
        && (tolerance > most || ms.checked_add(tolerance).is_none_or(|t| tolerance != 0 && t > LONGEST))
    {
        return fail(Win32::INVALID_PARAMETER);
    }
    SetTimer(hwnd, id, ms, f)
}

#[unsafe(no_mangle)]
pub extern "system" fn KillTimer(hwnd: Hwnd, id: WParam) -> u32 {
    ask(op::KILL_TIMER, (hwnd, id)).told()
}
