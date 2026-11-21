//! `DoDragDrop` (M9 Task 26, D373, D378, D399): the drag loop on the
//! calling thread.
//!
//! The source decides from each input the thread retrieves
//! (QueryContinueDrag); the target under the message's cursor point is the
//! window there, or its nearest ancestor, with an `OleDropTargetInterface`
//! property (RegisterDragDrop's); it is told DragEnter, DragOver and
//! DragLeave, and the source GiveFeedback with its answer. Nothing leaves
//! the process: SDL offers no drag source (D373).

use core::sync::atomic::{AtomicBool, AtomicU16, Ordering};

use com::hr;
use guest_common::ptr::{self, addr_of, read_u32, read_u64};
use nt_types::{RawCall, Sysno};

use crate::imports as k;
use crate::{method, ole_count, prop_name, release};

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

// IDropSource, IDropTarget and IDataObject methods (vtable slots).
const QUERY_CONTINUE_DRAG: u64 = 3;
const GIVE_FEEDBACK: u64 = 4;
const DRAG_ENTER: u64 = 3;
const DRAG_OVER: u64 = 4;
const DRAG_LEAVE: u64 = 5;
const DROP: u64 = 6;
const QUERY_GET_DATA: u64 = 5;
const ENUM_FORMAT_ETC: u64 = 8;

fn log(line: &[u8]) {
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

extern "system" fn tracker_proc(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    k::DefWindowProcW(h, m, wp, lp)
}

/// A hidden window of the thread holding the capture during the drag
/// (D373).
fn tracker() -> u64 {
    let mut name = [0u16; 22];
    name[..21].copy_from_slice(&CLASS_NAME);
    if CLASS.load(Ordering::Acquire) == 0 {
        let mut wc = [0u8; 80];
        wc[..4].copy_from_slice(&80u32.to_le_bytes());
        let p = tracker_proc as extern "system" fn(u64, u32, u64, u64) -> u64;
        wc[8..16].copy_from_slice(&(p as usize as u64).to_le_bytes());
        wc[64..72].copy_from_slice(&(name.as_ptr() as u64).to_le_bytes());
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

/// The start: the data object's formats are asked for, as r3 shows
/// (`dd-dodragdrop-trace-*`: do.enumformatetc, do.querygetdata): its
/// enumerator, then the drag image format Windows' shell looks for.
fn ask_formats(data: u64) {
    let mut e = 0u64;
    let r = ptr::call3(method(data, ENUM_FORMAT_ETC), data, DATADIR_GET, addr_of(&mut e)) as u32;
    if r & 0x8000_0000 == 0 && e != 0 {
        release(e);
    }
    let name: [u16; 14] = [68, 114, 97, 103, 73, 109, 97, 103, 101, 66, 105, 116, 115, 0];
    let cf = k::RegisterClipboardFormatW(name.as_ptr() as u64);
    // FORMATETC: cfFormat, ptd, dwAspect DVASPECT_CONTENT, lindex -1,
    // tymed TYMED_HGLOBAL.
    let mut fe = [0u8; 32];
    fe[..2].copy_from_slice(&(cf as u16).to_le_bytes());
    fe[16..20].copy_from_slice(&1u32.to_le_bytes());
    fe[20..24].copy_from_slice(&(-1i32).to_le_bytes());
    fe[24..28].copy_from_slice(&1u32.to_le_bytes());
    ptr::call2(method(data, QUERY_GET_DATA), data, addr_of(&mut fe));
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

/// The target being dragged over, with a reference.
struct Over {
    hwnd: u64,
    target: u64,
    effect: u32,
}

fn leave(over: &mut Option<Over>) {
    if let Some(o) = over.take() {
        ptr::call1(method(o.target, DRAG_LEAVE), o.target);
        release(o.target);
    }
}

/// `HRESULT DoDragDrop(LPDATAOBJECT, LPDROPSOURCE, DWORD dwOKEffects,
/// LPDWORD pdwEffect)` (D373, run r3 `dd-*`):
/// - a NULL data object or source is E_INVALIDARG, and a thread without
///   OleInitialize CO_E_NOTINITIALIZED; the effect is left as it was;
/// - each input the loop retrieves is one QueryContinueDrag; S_OK moves
///   over the target at the message's cursor point and gives feedback;
///   DRAGDROP_S_DROP drops on a target that accepted an effect, and is
///   DRAGDROP_S_CANCEL otherwise (no drop no target received);
/// - the effect returned is the drop's, else DROPEFFECT_NONE.
#[unsafe(no_mangle)]
pub extern "system" fn DoDragDrop(data: u64, source: u64, ok: u32, effect: u64) -> u32 {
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
    let mut keys = 0u32;
    let mut msg = [0u8; 48];
    let (result, final_effect) = loop {
        let got = k::GetMessageW(addr_of(&mut msg), 0, 0, 0);
        if got <= 0 {
            // WM_QUIT (or a failure) ends the drag; the quit goes on to the
            // caller's loop.
            leave(&mut over);
            if got == 0 {
                k::PostQuitMessage(read_u64(addr_of(&mut msg) + 16) as i32);
            }
            break (hr::DRAGDROP_S_CANCEL, DROPEFFECT_NONE);
        }
        let m = read_u32(addr_of(&mut msg) + 8);
        let wp = read_u64(addr_of(&mut msg) + 16);
        let input = (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&m) || (WM_KEYFIRST..=WM_KEYLAST).contains(&m);
        if !input {
            k::TranslateMessage(addr_of(&mut msg));
            k::DispatchMessageW(addr_of(&mut msg));
            continue;
        }
        let escape = (m == WM_KEYDOWN || m == WM_SYSKEYDOWN) && wp == VK_ESCAPE;
        keys = keys_after(keys, m, wp);
        let pt = read_u64(addr_of(&mut msg) + 36);
        let r = ptr::call3(method(source, QUERY_CONTINUE_DRAG), source, u64::from(escape), u64::from(keys)) as u32;
        if r == hr::S_OK {
            let (hwnd, target) = target_at(pt);
            let mut eff = ok;
            if over.as_ref().is_some_and(|o| o.hwnd == hwnd && o.target == target) {
                let t = over.as_ref().expect("over").target;
                ptr::call4(method(t, DRAG_OVER), t, u64::from(keys), pt, addr_of(&mut eff));
            } else {
                leave(&mut over);
                if target != 0 {
                    ptr::call1(method(target, 1), target);
                    let h =
                        ptr::call5(method(target, DRAG_ENTER), target, data, u64::from(keys), pt, addr_of(&mut eff));
                    if h as u32 & 0x8000_0000 != 0 {
                        eff = DROPEFFECT_NONE;
                    }
                    over = Some(Over { hwnd, target, effect: DROPEFFECT_NONE });
                }
            }
            let eff = if over.is_some() { eff & ok } else { DROPEFFECT_NONE };
            if let Some(o) = over.as_mut() {
                o.effect = eff;
            }
            ptr::call2(method(source, GIVE_FEEDBACK), source, u64::from(eff));
            continue;
        }
        if r == hr::DRAGDROP_S_DROP && over.as_ref().is_some_and(|o| o.effect != DROPEFFECT_NONE) {
            let o = over.take().expect("over");
            let mut eff = o.effect;
            ptr::call5(method(o.target, DROP), o.target, data, u64::from(keys), pt, addr_of(&mut eff));
            release(o.target);
            break (hr::DRAGDROP_S_DROP, eff & ok);
        }
        leave(&mut over);
        break (if r == hr::DRAGDROP_S_DROP { hr::DRAGDROP_S_CANCEL } else { r }, DROPEFFECT_NONE);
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
