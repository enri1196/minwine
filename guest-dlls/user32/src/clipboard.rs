//! The clipboard (M9 Task 26, D368). The host keeps the clipboard and
//! decides every rule; the handles are the program's GlobalAlloc handles,
//! freed and converted here, and the owner's messages are sent from here.

use crate::old::imports::{self as k, GlobalBlock, HeapBlock};
use crate::old::meta::{self, CF_ENHMETAFILE, CF_METAFILEPICT};
use crate::old::proc;
use crate::old::ptr::GuestPtr;
use crate::old::{SendMessageW, call, call_e, ptr};
use nt_types::window::{self as op, ClipboardPeek, ClipboardStep, clipboard as cb};
use nt_types::{Ptr, SPtr};

const WM_RENDERFORMAT: u32 = 0x305;
const WM_RENDERALLFORMATS: u32 = 0x306;
const WM_DESTROYCLIPBOARD: u32 = 0x307;
const WM_DRAWCLIPBOARD: u32 = 0x308;
const WM_CHANGECBCHAIN: u32 = 0x30D;
const GMEM_MOVEABLE: u32 = 2;
const GMEM_INVALID_HANDLE: u32 = 0x8000;
const CF_BITMAP: u32 = 2;
const CF_OEMTEXT: u32 = 7;
const CF_PALETTE: u32 = 9;
const CF_UNICODETEXT: u32 = 13;
const CF_LOCALE: u32 = 16;
const CP_ACP: u32 = 0;
const CP_OEMCP: u32 = 1;

fn clip(selector: u64, args: &[u64]) -> u64 {
    let mut v = [0u64; 6];
    v[0] = selector;
    v[1..1 + args.len()].copy_from_slice(args);
    call(op::CLIPBOARD, &v[..1 + args.len()])
}

/// OpenClipboard; handles another client's selection released are freed
/// here first (only a guest thread may, D368).
#[unsafe(no_mangle)]
pub extern "system" fn OpenClipboard(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let mut buf = [0u64; 32];
    loop {
        let n = call_e(op::CLIPBOARD, &[cb::ORPHANS, ptr::addr_of(&mut buf), 32]).0 as usize;
        for &h in &buf[..n.min(32)] {
            free_global(h);
        }
        if n < 32 {
            break;
        }
    }
    clip(cb::OPEN, &[hwnd]) as u32
}

/// Pass one format of the offer to the runtime (D368): its bytes, or a
/// delayed mark.
fn snapshot_add(format: u32, h: u64, delayed: bool) {
    if delayed {
        call_e(op::CLIPBOARD, &[cb::SNAPSHOT_ADD, u64::from(format), 0, 0, 1]);
        return;
    }
    let Some((p, size)) = global_bytes(h) else { return };
    call_e(op::CLIPBOARD, &[cb::SNAPSHOT_ADD, u64::from(format), p, size, 0]);
    k::GlobalUnlock(h);
}

/// Before a CloseClipboard that changed the clipboard, the offer for other
/// clients: every format's bytes or delayed mark; text from CF_TEXT or
/// CF_OEMTEXT alone is offered as CF_UNICODETEXT (D368).
fn publish() {
    if call_e(op::CLIPBOARD, &[cb::CHANGED]).0 == 0 {
        return;
    }
    call_e(op::CLIPBOARD, &[cb::SNAPSHOT_RESET]);
    let mut text = false;
    let mut f = 0u32;
    loop {
        f = call_e(op::CLIPBOARD, &[cb::ENUM, u64::from(f)]).0 as u32;
        if f == 0 {
            break;
        }
        // A METAFILEPICT has a handle in it, which no other process knows.
        if gdi_format(f) || f == CF_METAFILEPICT {
            continue;
        }
        let mut r = ClipboardPeek::default();
        call_e(op::CLIPBOARD, &[cb::PEEK, u64::from(f), ptr::addr_of(&mut r)]);
        match r.kind {
            1 if f == CF_UNICODETEXT => {
                snapshot_add(f, r.handle, false);
                text = true;
            }
            1 if (f == CF_OEMTEXT || f == 1) && !text => {
                if let Some(u) = convert(CF_UNICODETEXT, f, r.handle) {
                    snapshot_add(CF_UNICODETEXT, u.addr(), false);
                    text = true;
                }
            }
            1 => snapshot_add(f, r.handle, false),
            2 => snapshot_add(f, 0, true),
            _ => {}
        }
    }
}

/// CloseClipboard: after a change the viewer chain's head gets
/// WM_DRAWCLIPBOARD (r3 cb-viewer-change-trace W.drawcb), and other
/// clients are offered the clipboard (D368).
#[unsafe(no_mangle)]
pub extern "system" fn CloseClipboard() -> u32 {
    // Publishing keeps the caller's error (run r3 cb-close 1 12345, D401).
    let kept = ptr::last_error();
    publish();
    ptr::set_last_error(kept);
    let (viewer, e) = call_e(op::CLIPBOARD, &[cb::CLOSE]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    if viewer != 0 {
        SendMessageW(nt_types::narrow(viewer), WM_DRAWCLIPBOARD, 0, 0);
    }
    1
}

/// EmptyClipboard: the previous owner gets WM_DESTROYCLIPBOARD (even the
/// same window, r3 cb-delayed-setup-trace W.destroycb) and the handles are
/// freed (cb-h1-after-empty freed).
#[unsafe(no_mangle)]
pub extern "system" fn EmptyClipboard() -> u32 {
    let prev = call_e(op::CLIPBOARD, &[cb::OWNER]).0;
    // Which of the handles are metafiles.
    let metafiles = [CF_METAFILEPICT, CF_ENHMETAFILE].map(|f| {
        let mut r = ClipboardPeek::default();
        call_e(op::CLIPBOARD, &[cb::PEEK, u64::from(f), ptr::addr_of(&mut r)]);
        (f, r.handle)
    });
    let mut buf = [0u64; 64];
    let (n, e) = call_e(op::CLIPBOARD, &[cb::EMPTY, ptr::addr_of(&mut buf), 64]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    if prev != 0 {
        SendMessageW(nt_types::narrow(prev), WM_DESTROYCLIPBOARD, 0, 0);
    }
    for &h in &buf[..(n as usize).min(64)] {
        match metafiles.iter().find(|(_, m)| *m == h) {
            Some((f, _)) => meta::free(*f, h),
            None => free_global(h),
        }
    }
    1
}

/// The formats whose data is a GDI object, not an HGLOBAL.
fn gdi_format(format: u32) -> bool {
    matches!(format, CF_BITMAP | CF_PALETTE | CF_ENHMETAFILE | 0x82 | 0x8E)
}

/// SetClipboardData: the handle, with the last error 0 (r3 cb-set-unicode
/// 1 0); NULL marks the format delayed (0, the error untouched); a handle
/// that is no global memory is ERROR_INVALID_HANDLE (cb-set-garbage-handle).
#[unsafe(no_mangle)]
pub extern "system" fn SetClipboardData(format: u32, h: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    if h != 0 && !gdi_format(format) && k::GlobalFlags(h) == GMEM_INVALID_HANDLE {
        ptr::set_last_error(6);
        return 0;
    }
    let mut old = 0u64;
    let (v, e) = call_e(op::CLIPBOARD, &[cb::SET, u64::from(format), h, ptr::addr_of(&mut old)]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    match format {
        CF_METAFILEPICT | CF_ENHMETAFILE if old != 0 => meta::free(format, old),
        _ if gdi_format(format) => {}
        _ => free_global(old),
    }
    if h != 0 {
        ptr::set_last_error(0);
    }
    v
}

/// The bytes of global `h` (at most its size), and their count.
fn global_bytes(h: u64) -> Option<(u64, u64)> {
    let size = k::GlobalSize(h);
    let p = k::GlobalLock(h);
    if p == 0 {
        return None;
    }
    Some((p, size))
}

/// Take back and free a handle the clipboard held (its data, replaced,
/// emptied or released by another client).
fn free_global(h: u64) {
    drop(GlobalBlock::from_raw(h));
}

/// A new movable global holding `n` bytes from `src`.
fn global_copy(src: u64, n: u64) -> Option<GlobalBlock> {
    let g = GlobalBlock::with_flags(GMEM_MOVEABLE, n.max(1))?;
    let p = k::GlobalLock(g.addr());
    ptr::copy(p, src, n);
    k::GlobalUnlock(g.addr());
    Some(g)
}

/// A synthesized text format from `from` (D368): the code pages are the
/// process's ANSI and OEM ones, unmappable characters `?`; CF_LOCALE is the
/// thread's locale (the user default until the thread changes it).
fn convert(to: u32, from: u32, source: u64) -> Option<GlobalBlock> {
    if to == CF_LOCALE {
        let mut lcid = k::GetUserDefaultLCID();
        return global_copy(ptr::addr_of(&mut lcid), 4);
    }
    let (p, size) = global_bytes(source)?;
    let cp = |f: u32| if f == CF_OEMTEXT { CP_OEMCP } else { CP_ACP };
    // To UTF-16 first (the source's own units up to its NUL).
    let wide: Option<HeapBlock> = if from == CF_UNICODETEXT {
        let units = GuestPtr::<u16>::new(p);
        let mut n = 0u64;
        while 2 * n + 1 < size && units.add(n as usize).read() != 0 {
            n += 1;
        }
        crate::old::proc::buf(2 * (n + 1)).inspect(|b| {
            ptr::copy(b.addr(), p, 2 * n);
            GuestPtr::<u16>::new(b.addr()).add(n as usize).write(0);
        })
    } else {
        let bytes = GuestPtr::<u8>::new(p);
        let mut n = 0u64;
        while n < size && bytes.add(n as usize).read() != 0 {
            n += 1;
        }
        let units = k::MultiByteToWideChar(cp(from), 0, p, (n + 1) as i32, 0, 0).max(0) as u64;
        crate::old::proc::buf(2 * units.max(1)).inspect(|b| {
            k::MultiByteToWideChar(cp(from), 0, p, (n + 1) as i32, b.addr(), units as i32);
        })
    };
    k::GlobalUnlock(source);
    let w = wide?;
    let wp = GuestPtr::<u16>::new(w.addr());
    let mut units = 0u64;
    while wp.add(units as usize).read() != 0 {
        units += 1;
    }
    if to == CF_UNICODETEXT {
        return global_copy(w.addr(), 2 * (units + 1));
    }
    let n = k::WideCharToMultiByte(cp(to), 0, w.addr(), (units + 1) as i32, 0, 0, 0, 0).max(0) as u64;
    let a = crate::old::proc::buf(n.max(1))?;
    k::WideCharToMultiByte(cp(to), 0, w.addr(), (units + 1) as i32, a.addr(), n as i32, 0, 0);
    global_copy(a.addr(), n)
}

/// GetClipboardData (D368): the handle the program gave; a delayed format
/// is rendered by its owner (WM_RENDERFORMAT, sent and waited for) and
/// answered if it stored it, NULL with error 0 if not (r3
/// cb-self-get-unrendered zero 0); a synthesized format is made at its
/// first request.
#[unsafe(no_mangle)]
pub extern "system" fn GetClipboardData(format: u32) -> u64 {
    let mut rendered = false;
    for _ in 0..4 {
        let mut r = ClipboardStep::default();
        let (_, e) = call_e(op::CLIPBOARD, &[cb::GET, u64::from(format), u64::from(rendered), ptr::addr_of(&mut r)]);
        if e != 0 {
            ptr::set_last_error(e);
            return 0;
        }
        match r.kind {
            // A handle (or NULL after a render that stored nothing) leaves
            // the last error 0 (r3 cb-get-unicode-open same 0,
            // cb-self-get-unrendered zero 0).
            1 => {
                if r.first != 0 || rendered {
                    ptr::set_last_error(0);
                }
                return r.first;
            }
            2 => {
                SendMessageW(nt_types::narrow(r.first), WM_RENDERFORMAT, nt_types::narrow(r.second), 0);
                call_e(op::CLIPBOARD, &[cb::RENDER_DONE]);
                rendered = true;
            }
            // Another client's selection: read, kept in a global the
            // clipboard owns, then answered (D368).
            4 => {
                let f = r.first as u32;
                let (n, e) = call_e(op::CLIPBOARD, &[cb::FETCH, u64::from(f)]);
                if e != 0 {
                    ptr::set_last_error(e);
                    return 0;
                }
                let g = GlobalBlock::with_flags(GMEM_MOVEABLE, n.max(1));
                let p = g.as_ref().map_or(0, |g| k::GlobalLock(g.addr()));
                let Some(g) = g.filter(|_| p != 0) else {
                    ptr::set_last_error(8);
                    return 0;
                };
                call_e(op::CLIPBOARD, &[cb::FETCH_COPY, p]);
                k::GlobalUnlock(g.addr());
                if n == 0 {
                    drop(g);
                    rendered = true;
                    continue;
                }
                call_e(op::CLIPBOARD, &[cb::STORE_FETCHED, u64::from(f), g.addr()]);
                // The clipboard's now.
                let _ = g.into_raw();
            }
            _ => {
                let h = match format {
                    CF_METAFILEPICT | CF_ENHMETAFILE => meta::converted(format, r.second),
                    _ => convert(format, r.first as u32, r.second).map(GlobalBlock::into_raw),
                };
                let Some(h) = h else { return 0 };
                // The clipboard's: freed when emptied or replaced.
                call_e(op::CLIPBOARD, &[cb::STORE_SYNTH, u64::from(format), h]);
                ptr::set_last_error(0);
                return h;
            }
        }
    }
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn IsClipboardFormatAvailable(format: u32) -> u32 {
    call_e(op::CLIPBOARD, &[cb::AVAILABLE, u64::from(format)]).0 as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn CountClipboardFormats() -> i32 {
    clip(cb::COUNT, &[]) as i32
}

/// EnumClipboardFormats: 0 at the end with the last error 0 (r3 "end 0").
#[unsafe(no_mangle)]
pub extern "system" fn EnumClipboardFormats(prev: u32) -> u32 {
    let (v, e) = call_e(op::CLIPBOARD, &[cb::ENUM, u64::from(prev)]);
    ptr::set_last_error(e);
    v as u32
}

/// `int GetPriorityClipboardFormat(UINT *paFormatPriorityList, int
/// cFormats)`: the first format of the list there is data in; 0 for an empty
/// clipboard and -1 when it has none of them (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetPriorityClipboardFormat(list: Ptr, count: i32) -> i32 {
    if CountClipboardFormats() == 0 {
        return 0;
    }
    let list = GuestPtr::<u32>::new(nt_types::wide(list));
    (0..count.max(0) as usize)
        .map(|i| list.add(i).read())
        .find(|&f| IsClipboardFormatAvailable(f) != 0)
        .map_or(-1, |f| f as i32)
}

/// `BOOL GetUpdatedClipboardFormats(PUINT lpuiFormats, UINT cFormats, PUINT
/// pcFormatsOut)`: the formats on the clipboard, which need not be open, and
/// how many there are. Fewer entries than that fail with
/// ERROR_INSUFFICIENT_BUFFER and the number (inferred, as other calls of this
/// shape); a NULL count is ERROR_NOACCESS (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetUpdatedClipboardFormats(list: Ptr, count: u32, out: Ptr) -> u32 {
    let (list, out) = (nt_types::wide(list), nt_types::wide(out));
    if out == 0 {
        ptr::set_last_error(998);
        return 0;
    }
    let there = clip(cb::FORMATS, &[list, if list == 0 { 0 } else { u64::from(count) }]) as u32;
    ptr::write_u32(out, there);
    if there > count || (list == 0 && there != 0) {
        ptr::set_last_error(122);
        return 0;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClipboardOwner() -> u64 {
    call_e(op::CLIPBOARD, &[cb::OWNER]).0
}

#[unsafe(no_mangle)]
pub extern "system" fn GetOpenClipboardWindow() -> u64 {
    call_e(op::CLIPBOARD, &[cb::OPEN_WINDOW]).0
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClipboardSequenceNumber() -> u32 {
    call_e(op::CLIPBOARD, &[cb::SEQUENCE]).0 as u32
}

fn register(name: u64, ansi: bool) -> u32 {
    if !ansi || name == 0 {
        return clip(cb::REGISTER, &[name]) as u32;
    }
    let Some(w) = proc::a_to_w(name) else {
        ptr::set_last_error(8);
        return 0;
    };
    clip(cb::REGISTER, &[w.addr()]) as u32
}

/// RegisterClipboardFormat: 0xC000 on; case-insensitive; an empty name 0;
/// NULL ERROR_INVALID_PARAMETER (r3 cb-register-*).
#[unsafe(no_mangle)]
pub extern "system" fn RegisterClipboardFormatW(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    register(name, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn RegisterClipboardFormatA(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    register(name, true)
}

/// RegisterWindowMessage: the same atoms as the clipboard formats (r3
/// cb-register-windowmessage-same).
#[unsafe(no_mangle)]
pub extern "system" fn RegisterWindowMessageW(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    register(name, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn RegisterWindowMessageA(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    register(name, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClipboardFormatNameW(format: u32, buf: Ptr, count: i32) -> i32 {
    let buf = nt_types::wide(buf);
    clip(cb::FORMAT_NAME, &[u64::from(format), buf, count.max(0) as u64]) as i32
}

/// GetClipboardFormatNameA: the name in the ANSI code page, bytes counted.
#[unsafe(no_mangle)]
pub extern "system" fn GetClipboardFormatNameA(format: u32, buf: Ptr, count: i32) -> i32 {
    let buf = nt_types::wide(buf);
    let Some(w) = crate::old::proc::buf(2 * 256) else { return 0 };
    let n = clip(cb::FORMAT_NAME, &[u64::from(format), w.addr(), if count <= 0 { 0 } else { 256 }]);
    if n == 0 {
        return 0;
    }
    let Some(a) = proc::w_to_a(w.addr()) else { return 0 };
    let m = (ptr::strlen(a.addr()) as u64).min(count as u64 - 1);
    ptr::copy(buf, a.addr(), m);
    GuestPtr::<u8>::new(buf).add(m as usize).write(0);
    m as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn AddClipboardFormatListener(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    clip(cb::LISTENER, &[hwnd, 1]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn RemoveClipboardFormatListener(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    clip(cb::LISTENER, &[hwnd, 0]) as u32
}

/// SetClipboardViewer: the window becomes the chain's head and gets
/// WM_DRAWCLIPBOARD at once; the previous head (r3 cb-viewer-set 0).
#[unsafe(no_mangle)]
pub extern "system" fn SetClipboardViewer(hwnd: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let (prev, e) = call_e(op::CLIPBOARD, &[cb::SET_VIEWER, hwnd]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    if hwnd != 0 {
        SendMessageW(nt_types::narrow(hwnd), WM_DRAWCLIPBOARD, 0, 0);
    }
    prev
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClipboardViewer() -> u64 {
    call_e(op::CLIPBOARD, &[cb::VIEWER]).0
}

/// ChangeClipboardChain: the head is unlinked silently (r3
/// cb-viewer-remove-trace -); otherwise the head gets WM_CHANGECBCHAIN.
#[unsafe(no_mangle)]
pub extern "system" fn ChangeClipboardChain(hwnd: SPtr, next: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let next = nt_types::wide_s(next);
    let head = call_e(op::CLIPBOARD, &[cb::CHANGE_CHAIN, hwnd, next]).0;
    if head != 0 {
        SendMessageW(nt_types::narrow(head), WM_CHANGECBCHAIN, nt_types::narrow(hwnd), nt_types::narrow(next));
    }
    1
}

/// A window being destroyed that owns the clipboard renders its delayed
/// formats first (WM_RENDERALLFORMATS before WM_DESTROY, r3
/// cb-destroy-owner-trace); then it owns nothing.
pub(crate) fn owner_destroying(hwnd: u64) {
    if call_e(op::CLIPBOARD, &[cb::OWNER_DESTROYING, hwnd]).0 != 0 {
        crate::old::kernel_send(hwnd, WM_RENDERALLFORMATS, 0, 0);
    }
    call_e(op::CLIPBOARD, &[cb::OWNER_GONE, hwnd]);
}

/// Another client reads delayed format `format` this window owns (private
/// work from the runtime, D368): the owner renders it as for a request in
/// the process, and its bytes go to the offer; the runtime's bounded wait
/// on the main thread ends either way.
pub(crate) fn native_render(hwnd: u64, format: u32) {
    call_e(op::CLIPBOARD, &[cb::RENDER_BEGIN, u64::from(format)]);
    crate::old::kernel_send(hwnd, WM_RENDERFORMAT, u64::from(format), 0);
    call_e(op::CLIPBOARD, &[cb::RENDER_DONE]);
    let mut r = ClipboardPeek::default();
    call_e(op::CLIPBOARD, &[cb::PEEK, u64::from(format), ptr::addr_of(&mut r)]);
    let ok = r.kind == 1;
    if ok {
        snapshot_add(format, r.handle, false);
    }
    call_e(op::CLIPBOARD, &[cb::NATIVE_RENDERED, u64::from(format), u64::from(ok)]);
}
