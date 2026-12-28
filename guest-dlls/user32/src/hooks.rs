//! Window hooks (M9 Task 46, D442): SetWindowsHookExW and SetWindowsHookExA (D1085),
//! UnhookWindowsHookEx, CallNextHookEx, and the chain
//! runner the rest of user32 calls at Windows' documented points. The
//! chains live behind the bridge (operation 110); every hook procedure is
//! called here, in guest code, as Windows calls hooks: from the kernel, so
//! an exception leaving one ends the process (D329's kernel-callback
//! policy). A low-level hook runs in the thread that installed it: a
//! chain step that reaches another thread's low-level hook forwards the
//! call there and waits for it (at most LowLevelHooksTimeout).
//!
//! A hook procedure sees text in the character set of the function that
//! installed it (D1085, native run 51442191743; D1093 has the two exceptions).
//! [`run`] converts between it and the set of the event, or of the hook whose
//! procedure calls CallNextHookEx.

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::field;
use nt_types::abi::{CbtCreateWnd, CreateStructW, CwpRetStruct, CwpStruct, MouseHookStruct, Msg, Peb};
use nt_types::window::{self as op, HookStep, MessageRecord, hook as hk, private, record as rec};

use crate::bridge::{ask, fail, set_last};
use crate::handle::{HHook, HModule, Hwnd};
use crate::imports::{self as k, HeapBlock};
use crate::list::List;
use crate::message::{Charset, HookFn, LParam, LResult, Message, WParam, wm};
use crate::proc::{self, call_hook};
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice, Monitor, thread_id};
use crate::strings::{Text, Unit};
use crate::window::Window;

pub const WH_MSGFILTER: i32 = -1;
pub const WH_KEYBOARD: i32 = 2;
pub const WH_GETMESSAGE: i32 = 3;
pub const WH_CALLWNDPROC: i32 = 4;
pub const WH_CBT: i32 = 5;
pub const WH_SYSMSGFILTER: i32 = 6;
pub const WH_MOUSE: i32 = 7;
pub const WH_FOREGROUNDIDLE: i32 = 11;
pub const WH_CALLWNDPROCRET: i32 = 12;

pub const HC_ACTION: i32 = 0;
pub const HC_NOREMOVE: i32 = 3;

pub const HCBT_MINMAX: i32 = 1;
pub const HCBT_CREATEWND: i32 = 3;
pub const HCBT_DESTROYWND: i32 = 4;
pub const HCBT_ACTIVATE: i32 = 5;
pub const HCBT_CLICKSKIPPED: i32 = 6;
pub const HCBT_KEYSKIPPED: i32 = 7;
pub const HCBT_SYSCOMMAND: i32 = 8;
pub const HCBT_SETFOCUS: i32 = 9;

pub const MSGF_DIALOGBOX: i32 = 0;
pub const MSGF_MENU: i32 = 2;
pub const MSGF_SCROLLBAR: i32 = 5;

/// How many hooks of each type (`WH_*` + 1) this process installed and has
/// not removed: the fast path that keeps a message without hooks off the
/// bridge. A hook the host removed by itself (its thread was terminated) leaves
/// its count up: the chain is then asked and found empty, never skipped.
static COUNTS: [AtomicU32; 16] = [const { AtomicU32::new(0) }; 16];

fn slot(id: i32) -> Option<&'static AtomicU32> {
    usize::try_from(id + 1).ok().and_then(|i| COUNTS.get(i))
}

/// Is a hook of type `id` possibly installed?
pub(crate) fn installed(id: i32) -> bool {
    slot(id).is_some_and(|c| c.load(Ordering::Acquire) != 0)
}

/// A hook of type `id` is gone.
pub(crate) fn forget(id: i32) {
    if let Some(c) = slot(id) {
        let _ = c.try_update(Ordering::AcqRel, Ordering::Acquire, |v| v.checked_sub(1));
    }
}

/// What a hook is called with.
#[derive(Clone, Copy)]
struct Call {
    code: i32,
    wp: WParam,
    lp: LParam,
}

/// Call the hook procedure of the chain's step `r` with parameters whose text is of
/// `from`, or let the thread that installed it do that (a low-level hook, whose
/// parameters have no text).
fn run(r: &HookStep, c: Call, from: Charset) -> LResult {
    if r.pushed == 0 {
        return forward(r, c);
    }
    let f = FnPtr::<HookFn>::new(r.proc);
    let call = |lp| call_hook(f, c.code, c.wp, lp);
    let to = Charset::of(r.text & hk::TEXT_ANSI != 0);
    let answer =
        if to == from || c.code < 0 || c.lp.is_zero() { call(c.lp) } else { converted(r.id as i32, c, to, call) };
    let _ = ask(op::HOOK, (hk::END,));
    answer
}

/// `call` with a hook's LPARAM whose text is converted to `to` from the other set, for
/// the hook types whose parameters have text: the names a CREATEWND notification shows,
/// and the text of a sent or retrieved message. What such a hook may change is copied
/// back.
fn converted(id: i32, c: Call, to: Charset, call: impl FnOnce(LParam) -> LResult) -> LResult {
    match id {
        WH_CBT if c.code == HCBT_CREATEWND => {
            let at = c.lp.ptr::<CbtCreateWnd>();
            let mut cbt = at.read();
            let cs = GuestPtr::<CreateStructW>::new(nt_types::wide(cbt.lpcs));
            if cs.is_null() {
                return call(c.lp);
            }
            proc::with_names(cs, to, LResult::ZERO, |copy| {
                cbt.lpcs = copy.arg();
                let shown = GuestPtr::of(&mut cbt);
                let answer = call(LParam::at(shown));
                // The position, the size and the place in the Z order are the hook's to
                // change (Learn, CBTProc); the names stay.
                let was = cs.read();
                cs.write(CreateStructW { name: was.name, class: was.class, ..copy.read() });
                field!(at, CbtCreateWnd.hwnd_insert_after).write(shown.read().hwnd_insert_after);
                answer
            })
        }
        WH_CALLWNDPROC => {
            let mut s = c.lp.ptr::<CwpStruct>().read();
            // Native run 51442191743 shows LB_ADDSTRING's and EM_REPLACESEL's text
            // converted; the other messages are inferred (D1093, D1104).
            let m = message(s.hwnd, s.message, s.w_param, s.l_param);
            proc::with_text(m, to, |m| {
                (s.w_param, s.l_param) = (m.wp.raw(), m.lp.raw());
                call(LParam::at(GuestPtr::of(&mut s)))
            })
        }
        WH_CALLWNDPROCRET => {
            let mut s = c.lp.ptr::<CwpRetStruct>().read();
            if s.message == wm::GETTEXT {
                // The text is in the window's character set for every hook
                // ([`around_sent`]); the size an A hook sees is in the bytes of a Unicode
                // sender's buffer (native run 51442191743).
                if to.is_ansi() {
                    s.w_param = s.w_param.saturating_mul(2);
                }
                return call(LParam::at(GuestPtr::of(&mut s)));
            }
            let m = message(s.hwnd, s.message, s.w_param, s.l_param);
            proc::with_text(m, to, |m| {
                (s.w_param, s.l_param) = (m.wp.raw(), m.lp.raw());
                call(LParam::at(GuestPtr::of(&mut s)))
            })
        }
        // The next hook after an A hook sees the MSG as that one did: no conversion back
        // between them (native run 51442191743, D1093).
        WH_GETMESSAGE if !to.is_ansi() => call(c.lp),
        WH_GETMESSAGE | WH_MSGFILTER | WH_SYSMSGFILTER => {
            // The MSG itself, which a WH_GETMESSAGE hook may change (Learn, GetMsgProc),
            // with a character's WPARAM converted meanwhile.
            let at = c.lp.ptr::<Msg>();
            let wp = field!(at, Msg.w_param);
            let was = at.read();
            let shown = char_of(was, to);
            if shown != was.w_param {
                wp.write(shown);
            }
            let answer = call(c.lp);
            let now = at.read();
            let back =
                if (now.message, now.w_param) == (was.message, shown) { was.w_param } else { char_of(now, to.other()) };
            if back != now.w_param {
                wp.write(back);
            }
            answer
        }
        _ => call(c.lp),
    }
}

/// The message of a hook's structure.
fn message(hwnd: nt_types::SPtr, id: u32, wp: nt_types::Ptr, lp: nt_types::SPtr) -> Message {
    Message::new(Hwnd::new(hwnd), id, WParam::number(nt_types::wide(wp)), LParam::new(lp))
}

/// The WPARAM of `msg` with its character, if it has one, in the set `to`.
fn char_of(msg: Msg, to: Charset) -> nt_types::Ptr {
    proc::convert_char(msg.message, WParam::number(nt_types::wide(msg.w_param)), to).raw()
}

// ------------------------------------------------------------ low-level hooks

/// The structure of a low-level event, KBDLLHOOKSTRUCT or MSLLHOOKSTRUCT, as the host
/// wrote it.
type Event = [u64; 4];

/// A hook call on its way to the thread that installed the hook.
struct Sent {
    /// Its number, which the message carries.
    number: u32,
    /// The chain record's hook type, sequence and global flag (`hk::BEGIN_AT`'s
    /// arguments).
    id: u64,
    sequence: u64,
    global: u64,
    code: i32,
    wp: WParam,
    event: Event,
}

/// The low-level hook calls of this process.
struct LowLevel {
    next: u32,
    /// The event each thread's hook is working on, the newest last.
    working: List<(u32, Event)>,
    /// The calls that no thread has taken yet. One that comes late, when the caller waits
    /// no more, finds nothing of the caller's memory.
    sent: List<Sent>,
}

static LOW_LEVEL: Monitor<LowLevel> = Monitor::new(LowLevel { next: 1, working: List::new(), sent: List::new() });

/// Call the low-level hook of the step `r` about `event`, which its procedure gets a copy
/// of.
fn low_level(r: &HookStep, code: i32, wp: WParam, event: Event) -> LResult {
    let me = thread_id();
    let kept = LOW_LEVEL.with(|l| l.working.push((me, event)));
    let mut shown = event;
    let answer = run(r, Call { code, wp, lp: LParam::at(GuestPtr::of(&mut shown)) }, Charset::Unicode);
    if kept == Some(true) {
        LOW_LEVEL.with(|l| l.working.take_last(|w| w.0 == me));
    }
    answer
}

/// A low-level hook of another thread: a sync send to it, served while this thread waits.
/// It gets the system's structure of the event, not the one that the hook before passed on
/// (native run D36). For a hook that does not answer in time the call answers 0, and the
/// next event calls it again (native runs D35 and D36).
fn forward(r: &HookStep, c: Call) -> LResult {
    let me = thread_id();
    let number = LOW_LEVEL.with(|l| {
        let event = l.working.iter().rfind(|w| w.0 == me)?.1;
        let number = l.next;
        l.next = l.next.wrapping_add(1).max(1);
        let Call { code, wp, .. } = c;
        let sent = Sent { number, id: r.id, sequence: r.sequence, global: r.global, code, wp, event };
        l.sent.push(sent).then_some(number)
    });
    let Some(number) = number.flatten() else { return LResult::ZERO };
    let mut s = MessageRecord::default();
    let taken: bool = ask(op::HOOK, (hk::FORWARD, r.thread, number, GuestPtr::of(&mut s))).quiet();
    let answer = if taken { crate::send::wait_reply(&MessageRecord { flags: 0, ..s }) } else { None };
    // Nobody took it.
    let _ = take(number);
    answer.unwrap_or(LResult::ZERO)
}

fn take(number: u32) -> Option<Sent> {
    LOW_LEVEL.with(|l| l.sent.take(|s| s.number == number)).flatten()
}

/// Sent work for a hook (`private::HOOK_LL` from the host, or `private::HOOK_FORWARD` from
/// another thread): the chain from that hook, its result the reply.
pub(crate) fn serve(m: Message) -> LResult {
    let mut r = HookStep::default();
    match m.id {
        private::HOOK_LL => {
            let mut event = Event::default();
            let at = GuestPtr::of(&mut event);
            // The hook's type and the event's message.
            let v: u64 = ask(op::HOOK, (hk::LL_EVENT, m.wp, at)).quiet();
            let (id, message) = ((v >> 32) as i32, WParam::number(v & 0xFFFF_FFFF));
            if v == 0 || !ask(op::HOOK, (hk::BEGIN, id, GuestPtr::of(&mut r))).quiet::<bool>() {
                return LResult::ZERO;
            }
            low_level(&r, HC_ACTION, message, at.read())
        }
        private::HOOK_FORWARD => {
            let Some(s) = take(m.wp.uint()) else { return LResult::ZERO };
            let begun = ask(op::HOOK, (hk::BEGIN_AT, s.id, s.sequence, s.global, GuestPtr::of(&mut r)));
            if !begun.quiet::<bool>() {
                return LResult::ZERO;
            }
            low_level(&r, s.code, s.wp, s.event)
        }
        _ => LResult::ZERO,
    }
}

/// The thread ends, and its hooks with it.
pub(crate) fn thread_gone() {
    let me = thread_id();
    LOW_LEVEL.with(|l| l.working.retain(|w| w.0 != me));
}

// ------------------------------------------------------------ the chains

/// Call the chain of type `id` for this thread, with text, if any, in UTF-16: the first
/// procedure's result, 0 when there is none.
pub(crate) fn call(id: i32, code: i32, wp: WParam, lp: LParam) -> LResult {
    call_text(id, Call { code, wp, lp }, Charset::Unicode)
}

fn call_text(id: i32, c: Call, from: Charset) -> LResult {
    let mut r = HookStep::default();
    if !installed(id) || !ask(op::HOOK, (hk::BEGIN, id, GuestPtr::of(&mut r))).quiet::<bool>() {
        return LResult::ZERO;
    }
    run(&r, c, from)
}

/// WH_SYSMSGFILTER, then WH_MSGFILTER, for a modal loop's message, whose text is of `from`
/// (Learn, CallMsgFilter: the second is not called when the first answers nonzero): true
/// when a hook processed it.
pub(crate) fn msg_filter(msg: GuestPtr<Msg>, code: i32, from: Charset) -> bool {
    let c = Call { code, wp: WParam::ZERO, lp: LParam::at(msg) };
    call_text(WH_SYSMSGFILTER, c, from).is_true() || call_text(WH_MSGFILTER, c, from).is_true()
}

/// A CBT notification: true when a hook vetoes the operation.
pub(crate) fn cbt(code: i32, wp: WParam, lp: LParam) -> bool {
    call(WH_CBT, code, wp, lp).is_true()
}

/// A procedure call for a sent message (a send of any kind, sent work from another
/// thread, the messages the system sends): WH_CALLWNDPROC before it, with wParam nonzero
/// when this thread sent it, and WH_CALLWNDPROCRET after it, with wParam nonzero (the
/// process sent it). Neither may change the message (Learn, CallWndProc, CallWndRetProc).
/// `f` is told whether WH_CALLWNDPROC ran, which may have changed the thread's state
/// (D600). `from`: the character set of the message's text.
pub(crate) fn around_sent(m: Message, same_thread: bool, from: Charset, f: impl FnOnce(bool) -> LResult) -> LResult {
    let hooked = installed(WH_CALLWNDPROC);
    if hooked {
        let mut shown = CwpStruct {
            l_param: m.lp.raw(),
            w_param: m.wp.raw(),
            message: m.id,
            hwnd: m.hwnd.raw(),
            ..CwpStruct::default()
        };
        let (wp, lp) = (WParam::number(u64::from(same_thread)), LParam::at(GuestPtr::of(&mut shown)));
        call_text(WH_CALLWNDPROC, Call { code: HC_ACTION, wp, lp }, from);
    }
    let answer = f(hooked);
    if installed(WH_CALLWNDPROCRET) {
        answered(m, answer, from);
    }
    answer
}

/// WH_CALLWNDPROCRET for `m`, which got `answer`.
fn answered(m: Message, answer: LResult, from: Charset) {
    // WM_GETTEXT's answer is shown as the window's procedure gave it, in the window's
    // character set, whatever the sender's and the hook's (native run 51442191743, D1093):
    // back from the sender's buffer, as much of it as the procedure says it filled.
    let text = (m.id == wm::GETTEXT && !m.lp.is_zero() && Charset::of(!m.hwnd.is_unicode()) != from)
        .then(|| {
            let n = answer.wide().min(m.wp.wide()) as usize;
            if from.is_ansi() { given_text::<u8>(m.lp, n) } else { given_text::<u16>(m.lp, n) }
        })
        .flatten();
    let mut shown = CwpRetStruct {
        l_result: nt_types::narrow(answer.wide()),
        l_param: text.as_ref().map_or(m.lp, |t| LParam::at(t.start::<u8>())).raw(),
        w_param: m.wp.raw(),
        message: m.id,
        hwnd: m.hwnd.raw(),
        ..CwpRetStruct::default()
    };
    let c = Call { code: HC_ACTION, wp: WParam::number(1), lp: LParam::at(GuestPtr::of(&mut shown)) };
    call_text(WH_CALLWNDPROCRET, c, from);
}

/// The first `n` units at `lp`, in the other character set.
fn given_text<U: Unit>(lp: LParam, n: usize) -> Option<HeapBlock> {
    Some(Text::<U::Other>::converted(GuestSlice::<U>::new(lp.ptr(), n))?.into_block())
}

/// The mouse messages, by where the mouse is.
fn is_mouse(m: u32) -> Option<bool> {
    match m {
        // WM_NCMOUSEMOVE to WM_NCXBUTTONDBLCLK: outside the client.
        0xA0..=0xAD => Some(false),
        wm::MOUSEMOVE..=wm::MOUSEHWHEEL => Some(true),
        _ => None,
    }
}

/// WH_KEYBOARD or WH_MOUSE for hardware input GetMessage or PeekMessage found (the MSG
/// `at`, the record `r`): true when a hook blocked it, which is then gone from the queue
/// (removed already, or skipped here) and told to WH_CBT as HCBT_KEYSKIPPED or
/// HCBT_CLICKSKIPPED.
pub(crate) fn input_blocked(at: GuestPtr<Msg>, r: &MessageRecord, remove: bool) -> bool {
    /// HTCLIENT.
    const IN_CLIENT: u32 = 1;
    if r.flags & rec::FLAG_INPUT == 0 {
        return false;
    }
    let code = if remove { HC_ACTION } else { HC_NOREMOVE };
    let msg = at.read();
    let blocked = match msg.message {
        wm::KEYDOWN | wm::KEYUP | wm::SYSKEYDOWN | wm::SYSKEYUP if installed(WH_KEYBOARD) => {
            let (key, lp) = (WParam::number(nt_types::wide(msg.w_param & 0xFF)), LParam::new(msg.l_param));
            let blocked = call(WH_KEYBOARD, code, key, lp).is_true();
            if blocked {
                call(WH_CBT, HCBT_KEYSKIPPED, key, lp);
            }
            blocked
        }
        m if installed(WH_MOUSE)
            && let Some(client) = is_mouse(m) =>
        {
            // MOUSEHOOKSTRUCT: the screen point, the window, the hit test (a non-client
            // message's wParam), the extra information.
            let mut shown = MouseHookStruct {
                pt: msg.pt,
                hwnd: msg.hwnd,
                hit_test_code: if client {
                    IN_CLIENT
                } else {
                    u32::from(WParam::number(nt_types::wide(msg.w_param)).low())
                },
                extra_info: nt_types::narrow(r.extra),
                ..MouseHookStruct::default()
            };
            let (wp, lp) = (WParam::number(u64::from(m)), LParam::at(GuestPtr::of(&mut shown)));
            let blocked = call(WH_MOUSE, code, wp, lp).is_true();
            if blocked {
                call(WH_CBT, HCBT_CLICKSKIPPED, wp, lp);
            }
            blocked
        }
        _ => false,
    };
    if blocked && !remove {
        let _ = ask(op::HOOK, (hk::SKIP, at));
    }
    blocked
}

// ------------------------------------------------------------ the functions

/// SetWindowsHookExW (D442): thread hooks of this process's threads and
/// global hooks, which reach every thread of this process (not other
/// processes, not even minwine's own children).
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowsHookExW(id: i32, f: FnPtr<HookFn>, module: HModule, thread: u32) -> HHook {
    install(id, f, module, thread, Charset::Unicode)
}

/// SetWindowsHookExA (D1085): SetWindowsHookExW's hook, whose procedure takes ANSI text.
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowsHookExA(id: i32, f: FnPtr<HookFn>, module: HModule, thread: u32) -> HHook {
    install(id, f, module, thread, Charset::Ansi)
}

/// Is `module` a loaded one? Else the error is the last one.
pub(crate) fn is_loaded(module: HModule) -> bool {
    let mut name = [0u16; 260];
    k::GetModuleFileNameW(module, GuestPtr::of(&mut name).cast(), name.len() as u32) != 0
}

fn install(id: i32, f: FnPtr<HookFn>, module: HModule, thread: u32, set: Charset) -> HHook {
    // The program's exe is no module for a global hook (native run
    // 51456555842, D1094): the host refuses it as it does NULL, which only
    // the low-level hooks may have.
    let exe = HModule::from_wide(nt_types::wide(field!(ptr::peb(), Peb.image_base_address).read()));
    let module = if thread == 0 && module == exe { HModule::NULL } else { module };
    // Another module has to be loaded, for a low-level hook too: 126 (native
    // run 51538894530, D1097).
    let named = thread == 0 && !module.is_null();
    if named && !is_loaded(module) {
        return HHook::NULL;
    }
    // Counted first: from the moment it is in the chain, every message finds it.
    if let Some(c) = slot(id) {
        c.fetch_add(1, Ordering::AcqRel);
    }
    let hook: HHook = match ask(op::HOOK, (hk::INSTALL, id, f, module, thread, set)).ok() {
        Ok(hook) => hook,
        Err(e) => {
            forget(id);
            return fail(e);
        }
    };
    crate::winevents::hook_set(id, f, thread, hook);
    if named {
        set_last(crate::bridge::Win32::SUCCESS);
    }
    hook
}

/// UnhookWindowsHookEx: FALSE with ERROR_INVALID_HOOK_HANDLE for a handle that is no hook.
#[unsafe(no_mangle)]
pub extern "system" fn UnhookWindowsHookEx(hook: HHook) -> u32 {
    // The value carries the hook's type, for the fast path's count.
    let gone: u64 = match ask(op::HOOK, (hk::REMOVE, hook)).ok() {
        Ok(gone) => gone,
        Err(e) => return fail(e),
    };
    forget((gone >> 32) as i32);
    crate::winevents::hook_gone(hook);
    1
}

/// CallNextHookEx: `hook` is ignored (Learn); the next hook after the one this thread is
/// calling, or 0 when there is none (or no hook is being called).
#[unsafe(no_mangle)]
pub extern "system" fn CallNextHookEx(_hook: HHook, code: i32, wp: WParam, lp: LParam) -> LResult {
    let mut r = HookStep::default();
    if !ask(op::HOOK, (hk::NEXT, GuestPtr::of(&mut r))).quiet::<bool>() {
        return LResult::ZERO;
    }
    run(&r, Call { code, wp, lp }, Charset::of(r.text & hk::TEXT_FROM_ANSI != 0))
}

/// `BOOL CallMsgFilterW(LPMSG, int code)`: WH_SYSMSGFILTER, then WH_MSGFILTER.
#[unsafe(no_mangle)]
pub extern "system" fn CallMsgFilterW(msg: GuestPtr<Msg>, code: i32) -> u32 {
    u32::from(msg_filter(msg, code, Charset::Unicode))
}

/// `BOOL CallMsgFilterA(LPMSG, int code)`: the MSG's text is ANSI.
#[unsafe(no_mangle)]
pub extern "system" fn CallMsgFilterA(msg: GuestPtr<Msg>, code: i32) -> u32 {
    u32::from(msg_filter(msg, code, Charset::Ansi))
}
