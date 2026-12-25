//! `DoDragDrop` (M9 Task 26, D373, D378, D399): the drag loop on the
//! calling thread.
//!
//! The source decides on each turn of the loop (QueryContinueDrag): the
//! first input starts the turns, then they come every 50 ms and at each
//! button or key message (D449); the target under the pointer is the
//! window there, or its nearest ancestor, with an `OleDropTargetInterface`
//! property (RegisterDragDrop's); it is told DragEnter, DragOver and
//! DragLeave, and the source GiveFeedback with its answer. Nothing leaves
//! the process: SDL offers no drag source (D373).

use core::mem::size_of;
use core::sync::atomic::{AtomicBool, AtomicU16, Ordering};

use com::hr;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, vtbl};
use nt_types::abi::{FormatEtc, IDataObjectVtbl, IDropSourceVtbl, IDropTargetVtbl, Msg, WndClassExW};
use nt_types::{RawCall, Sysno};

use crate::imports as k;
use crate::{add_ref, ole_count, prop_name, release};
use nt_types::Ptr;
use nt_types::SPtr;

const WM_KEYFIRST: u32 = 0x100;
const WM_KEYLAST: u32 = 0x109;
const WM_KEYDOWN: u32 = 0x100;
const WM_KEYUP: u32 = 0x101;
const WM_SYSKEYDOWN: u32 = 0x104;
const WM_SYSKEYUP: u32 = 0x105;
const WM_MOUSEFIRST: u32 = 0x200;
const WM_MOUSELAST: u32 = 0x20E;
const VK_SHIFT: u64 = 0x10;
const VK_CONTROL: u64 = 0x11;
const VK_MENU: u64 = 0x12;
const VK_ESCAPE: u64 = 0x1B;
const MK_BUTTONS: u32 = 0x1 | 0x2 | 0x10 | 0x20 | 0x40;
const MK_SHIFT: u32 = 0x4;
const MK_CONTROL: u32 = 0x8;
const MK_ALT: u32 = 0x20;
const DROPEFFECT_NONE: u32 = 0;
const DATADIR_GET: u64 = 1;
const GA_PARENT: u32 = 1;
const WS_POPUP: u32 = 0x8000_0000;

pub(crate) fn log(line: &[u8]) {
    let _ = ptr::gate_call(&RawCall::new(Sysno::MinwineLog, &[line.as_ptr() as u64, line.len() as u64]));
}

/// The drag tracker's window class (registered once).
static CLASS: AtomicU16 = AtomicU16::new(0);
static CLASS_NAME: [u16; 21] = {
    let s = b"minwine OLE drag loop";
    let mut o = [0u16; 21];
    let mut i = 0;
    while i < 21 {
        o[i] = s[i] as u16;
        i += 1;
    }
    o
};

extern "system" fn tracker_proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    k::DefWindowProcW(h, m, wp, lp)
}

/// A hidden window of the thread holding the capture during the drag
/// (D373).
fn tracker() -> u64 {
    let mut name = [0u16; 22];
    name[..21].copy_from_slice(&CLASS_NAME);
    if CLASS.load(Ordering::Acquire) == 0 {
        let p = tracker_proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
        let mut wc = WndClassExW {
            cb_size: size_of::<WndClassExW>() as u32,
            wnd_proc: nt_types::narrow(p as usize as u64),
            class_name: nt_types::narrow(name.as_ptr() as u64),
            ..WndClassExW::default()
        };
        let atom = k::RegisterClassExW(addr_of(&mut wc));
        if atom != 0 {
            CLASS.store(atom, Ordering::Release);
        }
    }
    k::CreateWindowExW(0, name.as_ptr() as u64, 0, WS_POPUP, 0, 0, 0, 0, 0, 0, 0, 0)
}

static OTHER_THREAD_NOTED: AtomicBool = AtomicBool::new(false);

/// The drop target at screen point `pt` (packed x, y): the window there or
/// its nearest ancestor with a registered target, and the target. A target
/// of another thread is not called: its apartment would need IDropTarget
/// and IDataObject marshaling, which D320's subset lacks (D399).
fn target_at(pt: u64) -> (u64, u64) {
    let desktop = k::GetDesktopWindow();
    let mut h = k::WindowFromPoint(pt);
    let e = k::GetLastError();
    while h != 0 && h != desktop {
        let t = k::GetPropW(h, prop_name());
        if t != 0 {
            k::SetLastError(e);
            if k::GetWindowThreadProcessId(h, 0) != k::GetCurrentThreadId() {
                if !OTHER_THREAD_NOTED.swap(true, Ordering::Relaxed) {
                    log(b"ole32: DoDragDrop: a drop target of another thread is not called yet (D399)");
                }
                return (0, 0);
            }
            return (h, t);
        }
        h = k::GetAncestor(h, GA_PARENT);
    }
    k::SetLastError(e);
    (0, 0)
}

/// CF_HDROP, the format of DoDragDrop's one QueryGetData at the start:
/// controls run r4 (run 47625263939, `dd-qgd.1 cf=0x000f name=none`,
/// `dd-qgd-count 1`), D725.
const CF_HDROP: u16 = 15;

/// The start: the data object's formats are asked for, as r3 shows
/// (`dd-dodragdrop-trace-*`: do.enumformatetc, do.querygetdata): its
/// enumerator, then one QueryGetData for CF_HDROP with no target device,
/// DVASPECT_CONTENT, every page (-1) and TYMED_HGLOBAL, as controls run r4
/// shows it (D725). Controls run r5 (run 47626929981) shows that order:
/// `dd-calls` ends `E1,Q`. Not observed, so left as it was (minwine's
/// choice): what Windows asks next when the QueryGetData succeeds or the
/// enumerator works: r4's and r5's data object answers DV_E_FORMATETC and
/// E_NOTIMPL. Windows' 36 QueryInterface calls on the data object before
/// them (r5 `dd-calls`) are not made.
fn ask_formats(data: u64) {
    let mut e = 0u64;
    let r = ptr::call3(
        nt_types::wide(field!(vtbl::<IDataObjectVtbl>(data), IDataObjectVtbl.enum_format_etc).read()),
        data,
        DATADIR_GET,
        addr_of(&mut e),
    ) as u32;
    if r & 0x8000_0000 == 0 && e != 0 {
        release(e);
    }
    // The holes zero.
    let mut fe = FormatEtc { cf_format: CF_HDROP, aspect: 1, lindex: -1, tymed: 1, ..FormatEtc::default() };
    ptr::call2(
        nt_types::wide(field!(vtbl::<IDataObjectVtbl>(data), IDataObjectVtbl.query_get_data).read()),
        data,
        addr_of(&mut fe),
    );
}

/// The keys an input leaves (MK_* as QueryContinueDrag takes them).
fn keys_after(keys: u32, m: u32, wp: u64) -> u32 {
    if (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&m) {
        return (keys & MK_ALT) | (wp as u32 & (MK_BUTTONS | MK_SHIFT | MK_CONTROL) & !MK_ALT);
    }
    let bit = match wp {
        VK_SHIFT => MK_SHIFT,
        VK_CONTROL => MK_CONTROL,
        VK_MENU => MK_ALT,
        _ => 0,
    };
    match m {
        WM_KEYDOWN | WM_SYSKEYDOWN => keys | bit,
        WM_KEYUP | WM_SYSKEYUP => keys & !bit,
        _ => keys,
    }
}

/// The keys held when the drag starts, from the thread's key state (run r5
/// `t-dd-*`: the first QueryContinueDrag has MK_LBUTTON, D449).
fn keys_now() -> u32 {
    let down = |vk: i32| k::GetKeyState(vk) as u16 & 0x8000 != 0;
    let mut keys = 0;
    for (vk, bit) in [(1, 0x1), (2, 0x2), (4, 0x10), (0x10, MK_SHIFT), (0x11, MK_CONTROL), (0x12, MK_ALT)] {
        if down(vk) {
            keys |= bit;
        }
    }
    // MK_XBUTTON1 is MK_ALT's bit in OLE's key state: only X2 is told.
    if down(6) {
        keys |= 0x40;
    }
    keys
}

/// The target being dragged over, with a reference.
struct Over {
    hwnd: u64,
    target: u64,
    effect: u32,
}

fn leave(over: &mut Option<Over>) {
    if let Some(o) = over.take() {
        ptr::call1(
            nt_types::wide(field!(vtbl::<IDropTargetVtbl>(o.target), IDropTargetVtbl.drag_leave).read()),
            o.target,
        );
        release(o.target);
    }
}

/// The drag loop's beat once input has started it: QueryContinueDrag,
/// DragOver and GiveFeedback while the pointer rests (run r5
/// `dd-counts-still-over-b`: 20 QueryContinueDrag calls in about a second
/// with four moves, D449).
const TICK_MS: u32 = 50;
const PM_REMOVE: u32 = 1;
const QS_ALLINPUT: u32 = 0x4FF;
const INFINITE: u32 = u32::MAX;
const WM_QUIT: u32 = 0x12;
const WM_MOUSEMOVE: u32 = 0x200;

/// One turn of the drag (run r5 `t-dd-*`, D449): the source asked with
/// Escape and the keys; on S_OK the target at `pt` is entered (DragEnter)
/// or told again (DragOver, every turn), and the source gets GiveFeedback
/// after each target call, or once when the pointer comes off every target
/// (`dd-counts-drop-on-source gf=1`). `Some` ends the drag with the result
/// and the effect.
#[allow(clippy::too_many_arguments)]
fn turn(
    data: u64,
    source: u64,
    ok: u32,
    escape: bool,
    keys: u32,
    pt: u64,
    over: &mut Option<Over>,
    told_none: &mut bool,
) -> Option<(u32, u32)> {
    let r = ptr::call3(
        nt_types::wide(field!(vtbl::<IDropSourceVtbl>(source), IDropSourceVtbl.query_continue_drag).read()),
        source,
        u64::from(escape),
        u64::from(keys),
    ) as u32;
    if r == hr::S_OK {
        let (hwnd, target) = target_at(pt);
        let mut eff = ok;
        if over.as_ref().is_some_and(|o| o.hwnd == hwnd && o.target == target) {
            let t = over.as_ref().expect("over").target;
            ptr::call4(
                nt_types::wide(field!(vtbl::<IDropTargetVtbl>(t), IDropTargetVtbl.drag_over).read()),
                t,
                u64::from(keys),
                pt,
                addr_of(&mut eff),
            );
        } else {
            let had = over.is_some();
            leave(over);
            if had {
                *told_none = false;
            }
            if target != 0 {
                add_ref(target);
                let h = ptr::call5(
                    nt_types::wide(field!(vtbl::<IDropTargetVtbl>(target), IDropTargetVtbl.drag_enter).read()),
                    target,
                    data,
                    u64::from(keys),
                    pt,
                    addr_of(&mut eff),
                );
                if h as u32 & 0x8000_0000 != 0 {
                    eff = DROPEFFECT_NONE;
                }
                *over = Some(Over { hwnd, target, effect: DROPEFFECT_NONE });
            }
        }
        let eff = if over.is_some() { eff & ok } else { DROPEFFECT_NONE };
        if let Some(o) = over.as_mut() {
            o.effect = eff;
        }
        if over.is_some() || !*told_none {
            *told_none = over.is_none();
            ptr::call2(
                nt_types::wide(field!(vtbl::<IDropSourceVtbl>(source), IDropSourceVtbl.give_feedback).read()),
                source,
                u64::from(eff),
            );
        }
        return None;
    }
    if r == hr::DRAGDROP_S_DROP {
        // Drop gets the allowed effects (r5 `dt.drop:0x0,60,59,0x3`) and
        // answers the effect; with no target that took an effect the drag
        // still ends DRAGDROP_S_DROP, with DROPEFFECT_NONE (r5
        // `dd-drop-on-source hr=0x40100 effect=0x0`).
        if over.as_ref().is_some_and(|o| o.effect != DROPEFFECT_NONE) {
            let o = over.take().expect("over");
            let mut eff = ok;
            ptr::call5(
                nt_types::wide(field!(vtbl::<IDropTargetVtbl>(o.target), IDropTargetVtbl.drop).read()),
                o.target,
                data,
                u64::from(keys),
                pt,
                addr_of(&mut eff),
            );
            release(o.target);
            return Some((hr::DRAGDROP_S_DROP, eff & ok));
        }
        leave(over);
        return Some((hr::DRAGDROP_S_DROP, DROPEFFECT_NONE));
    }
    leave(over);
    Some((r, DROPEFFECT_NONE))
}

/// `HRESULT DoDragDrop(LPDATAOBJECT, LPDROPSOURCE, DWORD dwOKEffects,
/// LPDWORD pdwEffect)` (D373, D399, D449):
/// - a NULL data object or source is E_INVALIDARG, and a thread without
///   OleInitialize CO_E_NOTINITIALIZED; the effect is left as it was;
/// - nothing is asked until the first mouse or key message (Task 26 run r1:
///   none for 60 s without input); from then on one turn (see [`turn`])
///   every 50 ms, and at once for each button or key message; moves only
///   carry the point and the keys;
/// - the keys start from the thread's key state and follow the messages;
/// - DRAGDROP_S_DROP drops on a target that accepted an effect, and ends
///   the drag DRAGDROP_S_DROP either way; the effect returned is the drop's,
///   else DROPEFFECT_NONE.
#[unsafe(no_mangle)]
pub extern "system" fn DoDragDrop(data: Ptr, source: Ptr, ok: u32, effect: Ptr) -> u32 {
    let data = nt_types::wide(data);
    let source = nt_types::wide(source);
    let effect = nt_types::wide(effect);
    if data == 0 || source == 0 {
        return hr::E_INVALIDARG;
    }
    if ole_count() == 0 {
        return hr::CO_E_NOTINITIALIZED;
    }
    ask_formats(data);
    let w = tracker();
    if w != 0 {
        k::SetCapture(w);
    }
    let mut over: Option<Over> = None;
    let mut told_none = false;
    let mut keys = keys_now();
    let mut at = [0i32; 2];
    k::GetCursorPos(addr_of(&mut at));
    let mut pt = u64::from(at[0] as u32) | (u64::from(at[1] as u32) << 32);
    let mut started = false;
    let mut due = 0u32;
    let mut msg = Msg::default();
    let msg = GuestPtr::of(&mut msg);
    let (result, final_effect) = 'drag: loop {
        let mut now_turn = false;
        let mut escape = false;
        while k::PeekMessageW(msg.addr(), 0, 0, 0, PM_REMOVE) != 0 {
            let m = field!(msg, Msg.message).read();
            let wp = field!(msg, Msg.w_param).read();
            if m == WM_QUIT {
                // WM_QUIT ends the drag; the quit goes on to the caller's
                // loop.
                leave(&mut over);
                k::PostQuitMessage(wp as i32);
                break 'drag (hr::DRAGDROP_S_CANCEL, DROPEFFECT_NONE);
            }
            let mouse = (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&m);
            if mouse || (WM_KEYFIRST..=WM_KEYLAST).contains(&m) {
                keys = keys_after(keys, m, nt_types::wide(wp));
                if mouse {
                    let p = field!(msg, Msg.pt).read();
                    pt = u64::from(p.x as u32) | (u64::from(p.y as u32) << 32);
                }
                escape |= (m == WM_KEYDOWN || m == WM_SYSKEYDOWN) && wp == nt_types::narrow(VK_ESCAPE);
                now_turn |= !started || m != WM_MOUSEMOVE;
                started = true;
                continue;
            }
            k::TranslateMessage(msg.addr());
            k::DispatchMessageW(msg.addr());
        }
        let now = k::GetTickCount();
        if started && (now_turn || now.wrapping_sub(due) as i32 >= 0) {
            due = now.wrapping_add(TICK_MS);
            if let Some(end) = turn(data, source, ok, escape, keys, pt, &mut over, &mut told_none) {
                break end;
            }
        }
        let wait = if started {
            (due.wrapping_sub(k::GetTickCount()) as i32).clamp(0, TICK_MS as i32) as u32
        } else {
            INFINITE
        };
        k::MsgWaitForMultipleObjects(0, 0, 0, wait, QS_ALLINPUT);
    };
    if w != 0 {
        k::ReleaseCapture();
        k::DestroyWindow(w);
    }
    if effect != 0 {
        ptr::write_u32(effect, final_effect);
    }
    result
}
