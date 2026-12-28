//! Sending messages: SendMessage and its kin, the answers they wait for, and the sent
//! work that other threads and the host have for this one (M9 Task 23, D330).

use nt_types::window::{self as op, MessageRecord, private, record as rec, send as sf};

use crate::bridge::{Win32, ask, error, fail, set_last};
use crate::handle::Hwnd;
use crate::hooks;
use crate::message::{AsyncFn, Charset, LAST_MESSAGE, LParam, LResult, Message, WParam};
use crate::proc::{Guard, call_back, in_context_of};
use crate::ptr::{FnPtr, GuestPtr, thread_id};
use crate::window::{Window, target_of};

/// How a message is sent.
#[derive(Clone, Copy)]
pub(crate) enum How {
    /// `SendMessage`.
    Sync,
    /// `SendMessageTimeout` with its `SMTO_*` flags.
    Timeout { flags: u32, ms: u32 },
    /// `SendNotifyMessage`.
    Notify,
    /// `SendMessageCallback`.
    Callback { f: FnPtr<AsyncFn>, data: WParam },
}

/// A served sent message's number and answer (D600), which the caller's next retrieval
/// or wait hands in; number 0 is none.
#[derive(Clone, Copy)]
pub(crate) struct Receipt {
    pub id: u64,
    pub answer: LResult,
}

impl Receipt {
    pub(crate) const NONE: Receipt = Receipt { id: 0, answer: LResult::ZERO };
}

/// The message of a record of sent work, and the character set of its text.
fn message_of(r: &MessageRecord) -> (Message, Charset) {
    let m = Message::new(Hwnd::from_wide(r.hwnd), r.message as u32, WParam::number(r.wparam), LParam::number(r.lparam));
    (m, Charset::of(r.flags & rec::FLAG_ANSI_SOURCE != 0))
}

/// The record says that the thread is in the window's DPI context already (D600):
/// entering it would change nothing.
pub(crate) fn same_dpi(r: &MessageRecord) -> bool {
    r.flags & rec::FLAG_SAME_DPI != 0
}

/// Run the sent work (`rec::SENT`) or the callback result (`rec::CALLBACK`) the host
/// handed out. Sent work comes from another thread: Windows calls it back from the
/// kernel ([`Guard::Fatal`]).
pub(crate) fn serve(r: &MessageRecord) -> Receipt {
    match r.kind {
        rec::SENT => {
            let (m, from) = message_of(r);
            Receipt { id: r.extra, answer: answer(r, m, from) }
        }
        rec::CALLBACK => {
            let f = FnPtr::new(r.proc);
            call_back(f, Hwnd::from_wide(r.hwnd), r.message as u32, WParam::number(r.extra), LResult::number(r.lparam));
            Receipt::NONE
        }
        _ => Receipt::NONE,
    }
}

fn answer(r: &MessageRecord, m: Message, from: Charset) -> LResult {
    if m.hwnd.is_null() {
        // A hook call addressed to this thread (M9 Task 46, D442).
        return hooks::serve(m);
    }
    match m.id {
        // From another process (P13, D1316).
        private::DDE => LResult::number(crate::dde::arrived(r.hwnd, r.wparam, r.lparam)),
        private::WIN_EVENT => crate::winevents::arrived(m),
        private::STYLE => crate::longs::restyled(m),
        // The host's own geometry work (M9 Task 25, D341) is user32's, done as the
        // system does, in the window's context (its coordinates are in the window's
        // view).
        private::FIRST.. => {
            let work = || LResult::number(crate::geometry::serve_private(r.hwnd, m.id, r.wparam, r.lparam));
            if same_dpi(r) { work() } else { in_context_of(m.hwnd, work) }
        }
        // Sent by another thread: WH_CALLWNDPROC's wParam is 0.
        _ => hooks::around_sent(m, false, from, |hooked| {
            target_of(r).call_in_context(same_dpi(r) && !hooked, Guard::Fatal, m, from)
        }),
    }
}

/// Send `m`, whose text is in the character set `from`: the answer, or `None` with the
/// last error set (or, for SendMessageTimeout's unknown flags, unset).
pub(crate) fn send(m: Message, how: How, from: Charset) -> Option<LResult> {
    let (kind, smto, ms, f, data) = match how {
        How::Sync => (sf::SYNC, 0, 0, FnPtr::null(), WParam::ZERO),
        How::Timeout { flags, ms } => (sf::TIMEOUT, flags, ms, FnPtr::null(), WParam::ZERO),
        How::Notify => (sf::NOTIFY, 0, 0, FnPtr::null(), WParam::ZERO),
        How::Callback { f, data } => (sf::CALLBACK, 0, 0, f, data),
    };
    // P13 (D1316): WM_DDE_INITIATE and its answer to another process.
    if ::dde::is_dde(m.id)
        && let Some(sent) = crate::dde::sent(m.hwnd.wide(), m.id, m.wp.wide(), m.lp.wide(), kind, smto, ms)
    {
        return sent.map(LResult::number);
    }
    let flags = u64::from(from.is_ansi()) | (kind << sf::KIND_SHIFT) | (u64::from(smto) << sf::SMTO_SHIFT);
    let mut r = MessageRecord::default();
    let sent = ask(op::SEND, (m.hwnd, m.id, m.wp, m.lp, flags, ms, f, data, GuestPtr::of(&mut r)));
    let taken: bool = sent.ok().map_err(set_last).ok()?;
    match r.kind {
        rec::LOCAL => {
            let answer = hooks::around_sent(m, true, from, |hooked| {
                target_of(&r).call_in_context(same_dpi(&r) && !hooked, Guard::None, m, from)
            });
            // A callback send to this thread calls back at once (run r1,
            // send-callback-same-order).
            call_back(f, m.hwnd, m.id, data, answer);
            Some(answer)
        }
        rec::QUEUED => Some(LResult::ZERO),
        rec::PENDING => wait_reply(&r),
        _ => taken.then_some(LResult::ZERO),
    }
}

/// Wait for the reply to the send of the record `sent`, serving sent work and callback
/// results meanwhile (not under SMTO_BLOCK, which the host applies).
pub(crate) fn wait_reply(sent: &MessageRecord) -> Option<LResult> {
    let mut receipt = Receipt::NONE;
    loop {
        let mut r = MessageRecord::default();
        let args = (sent.extra, sent.lparam, sent.flags, GuestPtr::of(&mut r), receipt.id, receipt.answer);
        ask(op::SEND_WAIT, args).ok::<u64>().map_err(set_last).ok()?;
        match r.kind {
            rec::DONE => return Some(LResult::number(r.extra)),
            rec::SENT | rec::CALLBACK => receipt = serve(&r),
            _ => return None,
        }
    }
}

/// `SendMessage`: the answer, 0 for a failure.
pub(crate) fn sent(m: Message, from: Charset) -> LResult {
    send(m, How::Sync, from).unwrap_or(LResult::ZERO)
}

/// Send `m` to a window of this thread as Windows' kernel does during creation and
/// destruction; `None` when it is not there.
pub(crate) fn notify(m: Message) -> Option<LResult> {
    let target = m.hwnd.target()?;
    let call = |_| target.call_in_context(false, Guard::Fatal, m, Charset::Unicode);
    Some(hooks::around_sent(m, true, Charset::Unicode, call))
}

/// A message the system sends (creation, destruction, an owner's minimize): called
/// directly for a window of this thread, sent to another thread's (D366: children of
/// other threads go with their parent).
pub(crate) fn kernel_send(m: Message) {
    match m.hwnd.thread() {
        // Gone meanwhile.
        0 => {}
        t if t == thread_id() => {
            let _ = notify(m);
        }
        _ => {
            sent(m, Charset::Unicode);
        }
    }
}

/// Is `m` a number a program may use for a message? The others are none: nothing is
/// sent or posted, and the error is ERROR_INVALID_PARAMETER (native run D35). The host's
/// own are among them (`nt_types::window::private`).
pub(crate) fn is_message(m: u32) -> bool {
    let is = m <= LAST_MESSAGE;
    if !is {
        set_last(Win32::INVALID_PARAMETER);
    }
    is
}

// ------------------------------------------------------------ the exports

fn send_message(m: Message, from: Charset) -> LResult {
    if is_message(m.id) { sent(m, from) } else { LResult::ZERO }
}

#[unsafe(no_mangle)]
pub extern "system" fn SendMessageW(hwnd: Hwnd, message: u32, wp: WParam, lp: LParam) -> LResult {
    send_message(Message::new(hwnd, message, wp, lp), Charset::Unicode)
}

#[unsafe(no_mangle)]
pub extern "system" fn SendMessageA(hwnd: Hwnd, message: u32, wp: WParam, lp: LParam) -> LResult {
    send_message(Message::new(hwnd, message, wp, lp), Charset::Ansi)
}

fn send_timeout(m: Message, flags: u32, ms: u32, result: GuestPtr<LResult>, from: Charset) -> LResult {
    /// SMTO_BLOCK, SMTO_ABORTIFHUNG, SMTO_NOTIMEOUTIFNOTHUNG, SMTO_ERRORONEXIT.
    const KNOWN: u32 = 0x1 | 0x2 | 0x8 | 0x20;
    // Neither the last error nor the result changes (native run D36).
    if m.id > LAST_MESSAGE {
        return LResult::ZERO;
    }
    let answer = send(m, How::Timeout { flags, ms }, from);
    if !result.is_null() && (answer.is_some() || flags & !KNOWN == 0) {
        result.cast::<nt_types::Ptr>().write(nt_types::narrow(answer.unwrap_or(LResult::ZERO).wide()));
    }
    LResult::from(answer.is_some())
}

#[unsafe(no_mangle)]
pub extern "system" fn SendMessageTimeoutW(
    hwnd: Hwnd,
    message: u32,
    wp: WParam,
    lp: LParam,
    flags: u32,
    ms: u32,
    result: GuestPtr<LResult>,
) -> LResult {
    send_timeout(Message::new(hwnd, message, wp, lp), flags, ms, result, Charset::Unicode)
}

#[unsafe(no_mangle)]
pub extern "system" fn SendMessageTimeoutA(
    hwnd: Hwnd,
    message: u32,
    wp: WParam,
    lp: LParam,
    flags: u32,
    ms: u32,
    result: GuestPtr<LResult>,
) -> LResult {
    send_timeout(Message::new(hwnd, message, wp, lp), flags, ms, result, Charset::Ansi)
}

/// The BOOL of a send that waits for no answer.
fn send_off(m: Message, how: How, from: Charset) -> u32 {
    u32::from(is_message(m.id) && send(m, how, from).is_some())
}

#[unsafe(no_mangle)]
pub extern "system" fn SendNotifyMessageW(hwnd: Hwnd, message: u32, wp: WParam, lp: LParam) -> u32 {
    send_off(Message::new(hwnd, message, wp, lp), How::Notify, Charset::Unicode)
}

#[unsafe(no_mangle)]
pub extern "system" fn SendNotifyMessageA(hwnd: Hwnd, message: u32, wp: WParam, lp: LParam) -> u32 {
    send_off(Message::new(hwnd, message, wp, lp), How::Notify, Charset::Ansi)
}

#[unsafe(no_mangle)]
pub extern "system" fn SendMessageCallbackW(
    hwnd: Hwnd,
    message: u32,
    wp: WParam,
    lp: LParam,
    f: FnPtr<AsyncFn>,
    data: WParam,
) -> u32 {
    send_off(Message::new(hwnd, message, wp, lp), How::Callback { f, data }, Charset::Unicode)
}

#[unsafe(no_mangle)]
pub extern "system" fn SendMessageCallbackA(
    hwnd: Hwnd,
    message: u32,
    wp: WParam,
    lp: LParam,
    f: FnPtr<AsyncFn>,
    data: WParam,
) -> u32 {
    send_off(Message::new(hwnd, message, wp, lp), How::Callback { f, data }, Charset::Ansi)
}

#[unsafe(no_mangle)]
pub extern "system" fn ReplyMessage(result: LResult) -> u32 {
    ask(op::REPLY, (result,)).quiet()
}

/// `ISMEX_SEND`: a message another thread sent with SendMessage or SendMessageTimeout.
const ISMEX_SEND: u32 = 1;

#[unsafe(no_mangle)]
pub extern "system" fn InSendMessageEx(_reserved: GuestPtr<u8>) -> u32 {
    ask(op::IN_SEND, ()).quiet()
}

/// TRUE while the thread works on a message another one waits for.
#[unsafe(no_mangle)]
pub extern "system" fn InSendMessage() -> u32 {
    u32::from(InSendMessageEx(GuestPtr::null()) & ISMEX_SEND != 0)
}

/// The window procedure `prev`, or the one a procedure handle stands for, gets `m`.
fn call_window_proc(prev: crate::message::WndProc, m: Message, from: Charset) -> LResult {
    if !m.hwnd.exists() {
        // Whatever procedure it is (native run D36).
        return fail(error::INVALID_WINDOW_HANDLE);
    }
    if prev.is_null() {
        return LResult::ZERO;
    }
    let mut r = MessageRecord::default();
    let handle: bool = ask(op::CALL_PROC, (prev, GuestPtr::of(&mut r))).quiet();
    // A procedure, not a handle, is called as it is (run r1, aw-callproc-w-direct-a).
    let target = if handle { target_of(&r) } else { crate::proc::Target { procedure: prev, charset: from } };
    // In the window's DPI context, a procedure handle or not (M9 Task 25, run r5
    // proc-ctx-*-callwindowproc).
    target.call_in_context(false, Guard::None, m, from)
}

#[unsafe(no_mangle)]
pub extern "system" fn CallWindowProcW(
    prev: crate::message::WndProc,
    hwnd: Hwnd,
    message: u32,
    wp: WParam,
    lp: LParam,
) -> LResult {
    call_window_proc(prev, Message::new(hwnd, message, wp, lp), Charset::Unicode)
}

#[unsafe(no_mangle)]
pub extern "system" fn CallWindowProcA(
    prev: crate::message::WndProc,
    hwnd: Hwnd,
    message: u32,
    wp: WParam,
    lp: LParam,
) -> LResult {
    call_window_proc(prev, Message::new(hwnd, message, wp, lp), Charset::Ansi)
}
