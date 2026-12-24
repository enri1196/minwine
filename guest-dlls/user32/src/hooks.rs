//! Window hooks (M9 Task 46, D442): SetWindowsHookExW and
//! SetWindowsHookExA (D1085),
//! UnhookWindowsHookEx, CallNextHookEx and NotifyWinEvent, and the chain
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
use crate::proc::{self, Guard};
use crate::ptr::GuestPtr;
use crate::{Record, call_e, ptr};
use core::sync::atomic::{AtomicU32, Ordering};
use guest_common::field;
use nt_types::abi::{CbtCreateWnd, CreateStructW, CwpRetStruct, CwpStruct, MouseHookStruct, Msg, Peb};
use nt_types::window::{self as op, HookStep, hook as hk, private, record as rec};
use nt_types::{Ptr, SPtr};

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
/// bridge. A hook the host removed by itself (its thread ended, a
/// low-level timeout) leaves its count up: the chain is then asked and
/// found empty, never skipped.
static COUNTS: [AtomicU32; 16] = [const { AtomicU32::new(0) }; 16];

fn slot(id: i32) -> Option<&'static AtomicU32> {
    usize::try_from(id + 1).ok().and_then(|i| COUNTS.get(i))
}

/// Is a hook of type `id` possibly installed?
pub(crate) fn installed(id: i32) -> bool {
    slot(id).is_some_and(|c| c.load(Ordering::Acquire) != 0)
}

fn forget(id: i32) {
    if let Some(c) = slot(id) {
        let _ = c.try_update(Ordering::AcqRel, Ordering::Acquire, |v| v.checked_sub(1));
    }
}

/// Call hook procedure `r` (a chain step) with parameters whose text is
/// ANSI (`from_ansi`) or Unicode, or forward it to the thread that installed
/// it (a low-level hook, whose parameters have no text).
fn run(r: &HookStep, code: i32, wp: u64, lp: u64, from_ansi: bool) -> u64 {
    if r.pushed == 0 {
        return forward(r, code, wp, lp);
    }
    let call = |lp| proc::call4(Guard::Fatal, r.proc, code as i64 as u64, wp, lp, 0);
    let to_ansi = r.text & hk::TEXT_ANSI != 0;
    let v = if to_ansi == from_ansi || code < 0 || lp == 0 {
        call(lp)
    } else {
        converted(r.id as i32, code, lp, to_ansi, call)
    };
    call_e(op::HOOK, &[hk::END]);
    v
}

/// `call` with a hook's `lp` whose text is converted to ANSI (`to_ansi`) or
/// Unicode from the other, for the hook types whose parameters have text:
/// the names a CREATEWND notification shows, and the text of a sent or
/// retrieved message ([`sent_text`]). What such a hook may change is copied
/// back.
fn converted(id: i32, code: i32, lp: u64, to_ansi: bool, call: impl FnOnce(u64) -> u64) -> u64 {
    match id {
        WH_CBT if code == HCBT_CREATEWND => {
            let at = GuestPtr::<CbtCreateWnd>::new(lp);
            let mut cbt = at.read();
            if cbt.lpcs == 0 {
                return call(lp);
            }
            let cs = GuestPtr::<CreateStructW>::new(nt_types::wide(cbt.lpcs));
            proc::with_names(nt_types::wide(cbt.lpcs), to_ansi, |copy| {
                cbt.lpcs = nt_types::narrow(copy);
                let v = call(ptr::addr_of(&mut cbt));
                // The position, the size and the place in the Z order are
                // the hook's to change (Learn, CBTProc); the names stay.
                let was = cs.read();
                cs.write(CreateStructW {
                    name: was.name,
                    class: was.class,
                    ..GuestPtr::<CreateStructW>::new(copy).read()
                });
                field!(at, CbtCreateWnd.hwnd_insert_after).write(cbt.hwnd_insert_after);
                v
            })
        }
        WH_CALLWNDPROC => {
            let mut s = GuestPtr::<CwpStruct>::new(lp).read();
            sent_text(
                nt_types::wide_s(s.hwnd),
                s.message,
                nt_types::wide(s.w_param),
                nt_types::wide(s.l_param),
                to_ansi,
                |wp, lp| {
                    (s.w_param, s.l_param) = (nt_types::narrow(wp), nt_types::narrow(lp));
                    call(ptr::addr_of(&mut s))
                },
            )
        }
        WH_CALLWNDPROCRET => {
            let mut s = GuestPtr::<CwpRetStruct>::new(lp).read();
            if s.message == proc::WM_GETTEXT {
                // The text is in the window's character set for every hook
                // ([`around_sent`]); the size an A hook sees is in the bytes
                // of a Unicode sender's buffer (native run 51442191743).
                if to_ansi {
                    s.w_param = s.w_param.saturating_mul(2);
                }
                return call(ptr::addr_of(&mut s));
            }
            sent_text(
                nt_types::wide_s(s.hwnd),
                s.message,
                nt_types::wide(s.w_param),
                nt_types::wide(s.l_param),
                to_ansi,
                |wp, lp| {
                    (s.w_param, s.l_param) = (nt_types::narrow(wp), nt_types::narrow(lp));
                    call(ptr::addr_of(&mut s))
                },
            )
        }
        // The next hook after an A hook sees the MSG as that one did: no
        // conversion back between them (native run 51442191743, D1093).
        WH_GETMESSAGE if !to_ansi => call(lp),
        WH_GETMESSAGE | WH_MSGFILTER | WH_SYSMSGFILTER => {
            // The MSG itself, which a WH_GETMESSAGE hook may change (Learn,
            // GetMsgProc), with a character's WPARAM converted meanwhile.
            let at = GuestPtr::<Msg>::new(lp);
            let was = at.read();
            let shown = nt_types::narrow(proc::convert_char(was.message, nt_types::wide(was.w_param), to_ansi));
            if shown != was.w_param {
                field!(at, Msg.w_param).write(shown);
            }
            let v = call(lp);
            let now = at.read();
            let back = if (now.message, now.w_param) == (was.message, shown) {
                was.w_param
            } else {
                nt_types::narrow(proc::convert_char(now.message, nt_types::wide(now.w_param), !to_ansi))
            };
            if back != now.w_param {
                field!(at, Msg.w_param).write(back);
            }
            v
        }
        _ => call(lp),
    }
}

/// `f` with a sent message's parameters, its text converted to ANSI
/// (`to_ansi`) or Unicode from the other. Native run 51442191743 shows
/// LB_ADDSTRING's and EM_REPLACESEL's converted; the other messages are
/// inferred (D1093, D1104).
fn sent_text(hwnd: u64, msg: u32, wp: u64, lp: u64, to_ansi: bool, f: impl FnOnce(u64, u64) -> u64) -> u64 {
    proc::with_text(hwnd, msg, wp, lp, to_ansi, f)
}

nt_types::abi_struct! {
    // Before: `[u64; 6]`, read at `wp + 8 * i`.
    #[layout(size = 48, no_padding)]
    /// A hook call forwarded to the thread that installed the hook: a local
    /// of the calling thread, whose address the host carries as
    /// `private::HOOK_FORWARD`'s wParam (crates/runtime hooks.rs, FORWARD);
    /// the hook's thread reads it while the caller waits for the reply.
    /// Only user32 reads it. The first three are the chain record's hook
    /// type, sequence and global flag (`hk::BEGIN_AT`'s arguments).
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct HookForward {
        id: u64 = 0,
        seq: u64 = 8,
        global: u64 = 16,
        code: i64 = 24,
        w_param: u64 = 32,
        l_param: u64 = 40,
    }
}

/// A low-level hook of another thread: a sync send to it, served while
/// this thread waits; a hook that does not answer within the timeout is
/// removed and the call answers 0 (Learn, LowLevelKeyboardProc).
fn forward(r: &HookStep, code: i32, wp: u64, lp: u64) -> u64 {
    let mut block =
        HookForward { id: r.id, seq: r.sequence, global: r.global, code: i64::from(code), w_param: wp, l_param: lp };
    let mut s = Record::default();
    let block = GuestPtr::of(&mut block).addr();
    let (ok, _) = call_e(op::HOOK, &[hk::FORWARD, r.thread, block, ptr::addr_of(&mut s)]);
    if ok == 0 {
        return 0;
    }
    match crate::wait_reply(s.extra, s.lparam, 0) {
        Some(v) => v,
        None => {
            let gone = call_e(op::HOOK, &[hk::REMOVE, r.hook]).0;
            if gone != 0 {
                forget((gone >> 32) as u32 as i32);
            }
            0
        }
    }
}

/// Call the chain of type `id` for this thread with (`code`, `wp`, `lp`),
/// whose text, if any, is Unicode: the first procedure's result, 0 when
/// there is none.
pub(crate) fn call(id: i32, code: i32, wp: u64, lp: u64) -> u64 {
    call_text(id, code, wp, lp, false)
}

/// [`call`] with text that is ANSI (`ansi`) or Unicode.
fn call_text(id: i32, code: i32, wp: u64, lp: u64, ansi: bool) -> u64 {
    if !installed(id) {
        return 0;
    }
    let mut r = HookStep::default();
    if call_e(op::HOOK, &[hk::BEGIN, id as i64 as u64, ptr::addr_of(&mut r)]).0 == 0 {
        return 0;
    }
    run(&r, code, wp, lp, ansi)
}

/// WH_SYSMSGFILTER, then WH_MSGFILTER, for a modal loop's message (Learn,
/// CallMsgFilter: the second is not called when the first answers
/// nonzero): true when a hook processed it.
pub(crate) fn msg_filter(msg: u64, code: i32) -> bool {
    call(WH_SYSMSGFILTER, code, 0, msg) != 0 || call(WH_MSGFILTER, code, 0, msg) != 0
}

/// A CBT notification: true when a hook vetoes the operation.
pub(crate) fn cbt(code: i32, wp: u64, lp: u64) -> bool {
    call(WH_CBT, code, wp, lp) != 0
}

/// Sent work for a hook (`private::HOOK_LL` from the host, or
/// `private::HOOK_FORWARD` from another thread): the chain from that
/// hook, its result the reply.
pub(crate) fn serve(message: u32, wp: u64) -> u64 {
    match message {
        private::HOOK_LL => {
            let mut data = [0u8; 32];
            let v = call_e(op::HOOK, &[hk::LL_EVENT, wp, ptr::addr_of(&mut data)]).0;
            if v == 0 {
                return 0;
            }
            let (id, msg) = ((v >> 32) as u32 as i32, v as u32);
            let mut r = HookStep::default();
            if call_e(op::HOOK, &[hk::BEGIN, id as i64 as u64, ptr::addr_of(&mut r)]).0 == 0 {
                return 0;
            }
            run(&r, HC_ACTION, u64::from(msg), ptr::addr_of(&mut data), false)
        }
        private::HOOK_FORWARD => {
            let f = GuestPtr::<HookForward>::new(wp).read();
            let mut r = HookStep::default();
            if call_e(op::HOOK, &[hk::BEGIN_AT, f.id, f.seq, f.global, ptr::addr_of(&mut r)]).0 == 0 {
                return 0;
            }
            run(&r, f.code as i32, f.w_param, f.l_param, false)
        }
        _ => 0,
    }
}

/// A procedure call for a sent message (a send of any kind, sent work from
/// another thread, the messages the system sends): WH_CALLWNDPROC before
/// it, with wParam nonzero when this thread sent it, and WH_CALLWNDPROCRET
/// after it, with wParam nonzero (the process sent it). Neither may change
/// the message (Learn, CallWndProc, CallWndRetProc). `f` is told whether
/// WH_CALLWNDPROC ran, which may have changed the thread's state (D600).
/// `ansi`: an A function sent it, so its text is ANSI.
pub(crate) fn around_sent(
    hwnd: u64,
    msg: u32,
    wp: u64,
    lp: u64,
    same_thread: bool,
    ansi: bool,
    f: impl FnOnce(bool) -> u64,
) -> u64 {
    let hooked = installed(WH_CALLWNDPROC);
    if hooked {
        let mut cwp = CwpStruct {
            l_param: nt_types::narrow(lp),
            w_param: nt_types::narrow(wp),
            message: msg,
            hwnd: nt_types::narrow(hwnd),
            ..CwpStruct::default()
        };
        call_text(WH_CALLWNDPROC, HC_ACTION, u64::from(same_thread), ptr::addr_of(&mut cwp), ansi);
    }
    let result = f(hooked);
    if installed(WH_CALLWNDPROCRET) {
        // WM_GETTEXT's answer is shown as the window's procedure gave it, in
        // the window's character set, whatever the sender's and the hook's
        // (native run 51442191743, D1093): back from the sender's buffer, as
        // much of it as the procedure says it filled.
        let window_ansi = msg == proc::WM_GETTEXT && lp != 0 && crate::IsWindowUnicode(nt_types::narrow(hwnd)) == 0;
        let text = if msg == proc::WM_GETTEXT && lp != 0 && window_ansi != ansi {
            proc::text_of(lp, result.min(wp), window_ansi)
        } else {
            None
        };
        let lp = text.as_ref().map_or(lp, |b| b.addr());
        let mut ret = CwpRetStruct {
            l_result: nt_types::narrow(result),
            l_param: nt_types::narrow(lp),
            w_param: nt_types::narrow(wp),
            message: msg,
            hwnd: nt_types::narrow(hwnd),
            ..CwpRetStruct::default()
        };
        call_text(WH_CALLWNDPROCRET, HC_ACTION, 1, ptr::addr_of(&mut ret), ansi);
    }
    result
}

/// WH_KEYBOARD or WH_MOUSE for hardware input GetMessage or PeekMessage
/// found (MSG at `msg`, record `r`): true when a hook blocked it, which
/// is then gone from the queue (removed already, or skipped here) and told
/// to WH_CBT as HCBT_KEYSKIPPED or HCBT_CLICKSKIPPED.
pub(crate) fn input_blocked(msg: u64, r: &Record, remove: bool) -> bool {
    if r.flags & rec::FLAG_INPUT == 0 {
        return false;
    }
    let code = if remove { HC_ACTION } else { HC_NOREMOVE };
    let p = GuestPtr::<Msg>::new(msg);
    let (hwnd, m, wp, lp) = (
        field!(p, Msg.hwnd).read(),
        field!(p, Msg.message).read(),
        field!(p, Msg.w_param).read(),
        field!(p, Msg.l_param).read(),
    );
    let blocked = if (0x100..=0x105).contains(&m) && m != 0x102 && m != 0x103 {
        installed(WH_KEYBOARD) && {
            let b = call(WH_KEYBOARD, code, nt_types::wide(wp & 0xFF), nt_types::wide(lp)) != 0;
            if b {
                call(WH_CBT, HCBT_KEYSKIPPED, nt_types::wide(wp & 0xFF), nt_types::wide(lp));
            }
            b
        }
    } else if (0x200..=0x20E).contains(&m) || (0xA0..=0xAD).contains(&m) {
        installed(WH_MOUSE) && {
            // MOUSEHOOKSTRUCT: the screen point, the window, the hit test
            // (a non-client message's wParam, else HTCLIENT), the extra
            // information.
            let hit = if m < 0x200 { (nt_types::wide(wp) & 0xFFFF) as u32 } else { 1 };
            let pt = field!(p, Msg.pt).read();
            let mut mhs = MouseHookStruct {
                pt,
                hwnd,
                hit_test_code: hit,
                extra_info: nt_types::narrow(r.extra),
                ..MouseHookStruct::default()
            };
            let b = call(WH_MOUSE, code, u64::from(m), ptr::addr_of(&mut mhs)) != 0;
            if b {
                call(WH_CBT, HCBT_CLICKSKIPPED, u64::from(m), ptr::addr_of(&mut mhs));
            }
            b
        }
    } else {
        false
    };
    if blocked && !remove {
        call_e(op::HOOK, &[hk::SKIP, msg]);
    }
    blocked
}

/// SetWindowsHookExW (D442): thread hooks of this process's threads and
/// global hooks, which reach every thread of this process (not other
/// processes, not even minwine's own children).
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowsHookExW(id: i32, proc: Ptr, module: Ptr, thread: u32) -> u64 {
    let proc = nt_types::wide(proc);
    let module = nt_types::wide(module);
    install(id, proc, module, thread, false)
}

/// SetWindowsHookExA (D1085): SetWindowsHookExW's hook, whose procedure
/// takes ANSI text.
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowsHookExA(id: i32, proc: Ptr, module: Ptr, thread: u32) -> u64 {
    let proc = nt_types::wide(proc);
    let module = nt_types::wide(module);
    install(id, proc, module, thread, true)
}

fn install(id: i32, proc: u64, module: u64, thread: u32, ansi: bool) -> u64 {
    // The program's exe is no module for a global hook (native run
    // 51456555842, D1094): the host refuses it as it does NULL, which only
    // the low-level hooks may have.
    let exe = nt_types::wide(field!(ptr::peb(), Peb.image_base_address).read());
    let module = if thread == 0 && module == exe { 0 } else { module };
    // Another module has to be loaded, for a low-level hook too: 126 (native
    // run 51538894530, D1097).
    let named = thread == 0 && module != 0;
    let mut name = [0u16; 260];
    if named && crate::imports::GetModuleFileNameW(module, ptr::addr_of(&mut name), 260) == 0 {
        return 0;
    }
    let (h, e) = call_e(op::HOOK, &[hk::INSTALL, id as i64 as u64, proc, module, u64::from(thread), u64::from(ansi)]);
    if h == 0 {
        ptr::set_last_error(e);
        return 0;
    }
    if let Some(c) = slot(id) {
        c.fetch_add(1, Ordering::AcqRel);
    }
    if named {
        ptr::set_last_error(0);
    }
    h
}

/// UnhookWindowsHookEx: FALSE with ERROR_INVALID_HOOK_HANDLE for a handle
/// that is no hook.
#[unsafe(no_mangle)]
pub extern "system" fn UnhookWindowsHookEx(hhook: SPtr) -> u32 {
    let hhook = nt_types::wide_s(hhook);
    // The value carries the hook's type, for the fast path's count.
    let (ok, e) = call_e(op::HOOK, &[hk::REMOVE, hhook]);
    if ok == 0 {
        ptr::set_last_error(e);
        return 0;
    }
    forget(((ok >> 32) as u32) as i32);
    1
}

/// CallNextHookEx: `hhk` is ignored (Learn); the next hook after the one
/// this thread is calling, or 0 when there is none (or no hook is being
/// called).
#[unsafe(no_mangle)]
pub extern "system" fn CallNextHookEx(_hhk: SPtr, code: i32, wp: Ptr, lp: SPtr) -> u64 {
    let _hhk = nt_types::wide_s(_hhk);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    let mut r = HookStep::default();
    if call_e(op::HOOK, &[hk::NEXT, ptr::addr_of(&mut r)]).0 == 0 {
        return 0;
    }
    run(&r, code, wp, lp, r.text & hk::TEXT_FROM_ANSI != 0)
}

/// NotifyWinEvent: minwine has no SetWinEventHook, so no event has a
/// listener, and Windows then does nothing (the function returns nothing).
#[unsafe(no_mangle)]
pub extern "system" fn NotifyWinEvent(_event: u32, _hwnd: SPtr, _object: i32, _child: i32) {
    let _hwnd = nt_types::wide_s(_hwnd);
}
