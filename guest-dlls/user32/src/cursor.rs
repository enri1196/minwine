//! Cursors, icons and the caret (M9 Task 26, D369). The objects live in
//! the host's USER object table; module resources are read here through
//! kernelbase and their images handed to the host.

use crate::imports as k;
use crate::imports::HeapBlock;
use crate::proc;
use crate::ptr::GuestPtr;
use crate::{call, call_e, ptr};
use controls::icons::{DirHeader, GroupEntry};
use nt_types::window::{self as op, CaretRecord, cursor as c};

const IMAGE_BITMAP: u32 = 0;
const IMAGE_ICON: u32 = 1;
const IMAGE_CURSOR: u32 = 2;
const LR_DEFAULTSIZE: u32 = 0x40;
const LR_LOADFROMFILE: u32 = 0x10;
const LR_SHARED: u32 = 0x8000;
const RT_CURSOR: u64 = 1;
const RT_ICON: u64 = 3;
const RT_GROUP_CURSOR: u64 = 12;
const RT_GROUP_ICON: u64 = 14;
/// SM_CXICON and SM_CXCURSOR at 96 DPI.
const DEFAULT_SIZE: i32 = 32;

fn cur(selector: u64, args: &[u64]) -> u64 {
    let mut v = [0u64; 8];
    v[0] = selector;
    v[1..1 + args.len()].copy_from_slice(args);
    call(op::CURSOR, &v[..1 + args.len()])
}

/// A resource name argument in UTF-16 (an ordinal passes as it is).
fn wide_name(name: u64, ansi: bool) -> Option<(u64, Option<HeapBlock>)> {
    if !ansi || name <= 0xFFFF {
        return Some((name, None));
    }
    let b = proc::a_to_w(name)?;
    Some((b.addr(), Some(b)))
}

/// LookupIconIdFromDirectoryEx: the entry of a group directory whose size
/// is closest to `cx` by `cy` (0: the default size), the deepest colour
/// among equals (Windows' documentation); 0 for a bad directory.
#[unsafe(no_mangle)]
pub extern "system" fn LookupIconIdFromDirectoryEx(dir: u64, icon: u32, cx: i32, cy: i32, _flags: u32) -> i32 {
    if dir == 0 {
        return 0;
    }
    // The program's group directory, parsed from copies of its header and
    // of each entry (D688 rule 12).
    let header = GuestPtr::<[u8; size_of::<DirHeader>()]>::new(dir);
    let Some(head) = DirHeader::parse(&header.read()) else { return 0 };
    let n = head.count;
    if head.ty != if icon != 0 { DirHeader::ICON } else { DirHeader::CURSOR } || n == 0 {
        return 0;
    }
    let (cx, cy) = (if cx > 0 { cx } else { DEFAULT_SIZE }, if cy > 0 { cy } else { DEFAULT_SIZE });
    let entries = header.add(1).cast::<[u8; size_of::<GroupEntry>()]>();
    let mut best: Option<(i64, u16, u16)> = None;
    for i in 0..usize::from(n) {
        let Some(e) = GroupEntry::parse(&entries.add(i).read()) else { return 0 };
        let (w, h) = if icon != 0 { e.icon_size() } else { e.cursor_size() };
        let (w, h) = (w as i32, h as i32);
        let (bits, id) = (e.bit_count, e.id);
        let d = i64::from((w - cx).abs() + (h - cy).abs());
        let better = match best {
            None => true,
            Some((bd, bb, _)) => d < bd || (d == bd && bits > bb && bits <= 32),
        };
        if better {
            best = Some((d, bits, id));
        }
    }
    best.map_or(0, |(_, _, id)| i32::from(id))
}

#[unsafe(no_mangle)]
pub extern "system" fn LookupIconIdFromDirectory(dir: u64, icon: u32) -> i32 {
    LookupIconIdFromDirectoryEx(dir, icon, 0, 0, 0)
}

/// CreateIconFromResourceEx: an RT_ICON or RT_CURSOR image, a DIB
/// (Windows 3.x format) or a whole PNG file (D441, decoded on the host);
/// cx and cy 0 keep the image's own size (a PNG's from its IHDR, whatever
/// its directory entry said) unless LR_DEFAULTSIZE asks for the default.
/// An image that does not decode is NULL.
#[unsafe(no_mangle)]
pub extern "system" fn CreateIconFromResourceEx(
    bits: u64,
    size: u32,
    icon: u32,
    _version: u32,
    cx: i32,
    cy: i32,
    flags: u32,
) -> u64 {
    if bits == 0 || size < 4 {
        return 0;
    }
    let d = |v: i32| if v == 0 && flags & LR_DEFAULTSIZE != 0 { DEFAULT_SIZE } else { v };
    cur(c::FROM_RESOURCE, &[bits, u64::from(size), u64::from(icon != 0), d(cx) as i64 as u64, d(cy) as i64 as u64])
}

/// CreateIconFromResource: at the default size (run r3
/// icon-info-from-resource: a 16 x 16 image becomes 32 x 32).
#[unsafe(no_mangle)]
pub extern "system" fn CreateIconFromResource(bits: u64, size: u32, icon: u32, version: u32) -> u64 {
    CreateIconFromResourceEx(bits, size, icon, version, 0, 0, LR_DEFAULTSIZE)
}

/// A module's icon or cursor group `name`, at `cx` by `cy`.
fn from_module(module: u64, name: u64, icon: bool, cx: i32, cy: i32) -> u64 {
    let group = if icon { RT_GROUP_ICON } else { RT_GROUP_CURSOR };
    let res = k::FindResourceW(module, name, group);
    if res == 0 {
        // FindResource's error (ERROR_RESOURCE_DATA_NOT_FOUND and the
        // others) stays (run r3 cur-load-own-module 0 1812).
        return 0;
    }
    let dir = k::LockResource(k::LoadResource(module, res));
    let id = LookupIconIdFromDirectoryEx(dir, u32::from(icon), cx, cy, 0);
    if id == 0 {
        return 0;
    }
    let image = k::FindResourceW(module, id as u64, if icon { RT_ICON } else { RT_CURSOR });
    if image == 0 {
        return 0;
    }
    let size = k::SizeofResource(module, image);
    let bits = k::LockResource(k::LoadResource(module, image));
    CreateIconFromResourceEx(bits, size, u32::from(icon), 0x0003_0000, cx, cy, 0)
}

fn load(module: u64, name: u64, icon: bool, ansi: bool) -> u64 {
    if module == 0 {
        if name > 0xFFFF {
            ptr::set_last_error(if icon { 1813 } else { 1814 });
            return 0;
        }
        return cur(c::SYSTEM, &[u64::from(icon), name]);
    }
    let Some((n, _keep)) = wide_name(name, ansi) else {
        ptr::set_last_error(8);
        return 0;
    };
    from_module(module, n, icon, DEFAULT_SIZE, DEFAULT_SIZE)
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadCursorW(module: u64, name: u64) -> u64 {
    load(module, name, false, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadCursorA(module: u64, name: u64) -> u64 {
    load(module, name, false, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadIconW(module: u64, name: u64) -> u64 {
    load(module, name, true, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadIconA(module: u64, name: u64) -> u64 {
    load(module, name, true, true)
}

const RT_BITMAP: u64 = 2;

/// A bitmap: a system one (OBM_*, minwine's images) or a module's RT_BITMAP
/// as a new 32-bpp device bitmap (D369); a module without it keeps
/// FindResource's error (run r3 bitmap-load-missing 0 1812).
fn load_bitmap(module: u64, name: u64, ansi: bool) -> u64 {
    if module == 0 {
        if name > 0xFFFF {
            ptr::set_last_error(1812);
            return 0;
        }
        return cur(c::BITMAP, &[0, name]);
    }
    let Some((n, _keep)) = wide_name(name, ansi) else {
        ptr::set_last_error(8);
        return 0;
    };
    let res = k::FindResourceW(module, n, RT_BITMAP);
    if res == 0 {
        return 0;
    }
    let size = k::SizeofResource(module, res);
    let bits = k::LockResource(k::LoadResource(module, res));
    cur(c::BITMAP, &[1, bits, u64::from(size)])
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadBitmapW(module: u64, name: u64) -> u64 {
    load_bitmap(module, name, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadBitmapA(module: u64, name: u64) -> u64 {
    load_bitmap(module, name, true)
}

/// LoadImage (D369, D380): a system icon or cursor needs LR_SHARED
/// (Windows' documentation; run r3 cur-loadimage-unshared zero) and then
/// is the shared object at its own size; a bitmap is LoadBitmap's; another
/// type is NULL; loading from a file is ERROR_NOT_SUPPORTED for now.
fn load_image(module: u64, name: u64, ty: u32, cx: i32, cy: i32, flags: u32, ansi: bool) -> u64 {
    if flags & LR_LOADFROMFILE != 0 {
        ptr::set_last_error(50);
        return 0;
    }
    if ty == IMAGE_BITMAP {
        return load_bitmap(module, name, ansi);
    }
    if ty != IMAGE_ICON && ty != IMAGE_CURSOR {
        return 0;
    }
    let icon = ty == IMAGE_ICON;
    let d = |v: i32| if v == 0 && flags & LR_DEFAULTSIZE != 0 { DEFAULT_SIZE } else { v };
    if module == 0 {
        if flags & LR_SHARED == 0 {
            return 0;
        }
        let h = load(0, name, icon, ansi);
        if h == 0 {
            return 0;
        }
        return cur(c::COPY, &[h, d(cx) as i64 as u64, d(cy) as i64 as u64, 1]);
    }
    let Some((n, _keep)) = wide_name(name, ansi) else {
        ptr::set_last_error(8);
        return 0;
    };
    let (w, h) = (d(cx), d(cy));
    from_module(module, n, icon, if w > 0 { w } else { 0 }, if h > 0 { h } else { 0 })
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadImageW(module: u64, name: u64, ty: u32, cx: i32, cy: i32, flags: u32) -> u64 {
    load_image(module, name, ty, cx, cy, flags, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadImageA(module: u64, name: u64, ty: u32, cx: i32, cy: i32, flags: u32) -> u64 {
    load_image(module, name, ty, cx, cy, flags, true)
}

/// CopyImage of an icon or cursor: a new object at the size asked (run r3
/// icon-copyimage other, icon-info-copy16).
#[unsafe(no_mangle)]
pub extern "system" fn CopyImage(h: u64, ty: u32, cx: i32, cy: i32, _flags: u32) -> u64 {
    if ty != IMAGE_ICON && ty != IMAGE_CURSOR {
        ptr::set_last_error(50);
        return 0;
    }
    cur(c::COPY, &[h, cx as i64 as u64, cy as i64 as u64, 0])
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateCursor(_module: u64, hx: i32, hy: i32, w: i32, h: i32, and: u64, xor: u64) -> u64 {
    cur(c::CREATE, &[0, hx as i64 as u64, hy as i64 as u64, w as i64 as u64, h as i64 as u64, and, xor])
}

/// CreateIcon: monochrome planes only here (1 plane, 1 bit).
#[unsafe(no_mangle)]
pub extern "system" fn CreateIcon(_module: u64, w: i32, h: i32, planes: u8, bits: u8, and: u64, xor: u64) -> u64 {
    if planes != 1 || bits != 1 {
        ptr::set_last_error(50);
        return 0;
    }
    cur(c::CREATE, &[1, (w / 2) as i64 as u64, (h / 2) as i64 as u64, w as i64 as u64, h as i64 as u64, and, xor])
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateIconIndirect(info: u64) -> u64 {
    cur(c::INDIRECT, &[info])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetIconInfo(h: u64, info: u64) -> u32 {
    cur(c::INFO, &[h, info]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn DestroyCursor(h: u64) -> u32 {
    cur(c::DESTROY, &[h]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn DestroyIcon(h: u64) -> u32 {
    cur(c::DESTROY, &[h]) as u32
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn DrawIconEx(
    hdc: u64,
    x: i32,
    y: i32,
    h: u64,
    cx: i32,
    cy: i32,
    _step: u32,
    _brush: u64,
    flags: u32,
) -> u32 {
    cur(c::DRAW, &[hdc, x as i64 as u64, y as i64 as u64, h, cx as i64 as u64, cy as i64 as u64, u64::from(flags)])
        as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn DrawIcon(hdc: u64, x: i32, y: i32, h: u64) -> u32 {
    DrawIconEx(hdc, x, y, h, 0, 0, 0, 0, 3)
}

/// SetCursor: the previous cursor; a bad handle keeps the current one
/// (ERROR_INVALID_CURSOR_HANDLE).
#[unsafe(no_mangle)]
pub extern "system" fn SetCursor(h: u64) -> u64 {
    cur(c::SET, &[h])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCursor() -> u64 {
    cur(c::GET, &[])
}

/// ShowCursor: the new display count (from 0, run r3 cur-show-*).
#[unsafe(no_mangle)]
pub extern "system" fn ShowCursor(show: u32) -> i32 {
    cur(c::SHOW, &[u64::from(show != 0)]) as i32
}

/// `BOOL GetCursorInfo(PCURSORINFO pci)` (D798): `cbSize` must be the
/// structure's 24 bytes (Learn says the caller sets it; another size is
/// `ERROR_INVALID_PARAMETER`, inferred). `flags` is `CURSOR_SHOWING` while
/// ShowCursor's count is 0 or more (Learn), `hCursor` GetCursor's cursor,
/// `ptScreenPos` GetCursorPos's point. That `flags` follows only the
/// count (not a NULL cursor, nor `CURSOR_SUPPRESSED`, which needs touch or
/// pen input) is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn GetCursorInfo(pci: u64) -> u32 {
    use guest_common::field;
    use nt_types::abi::CursorInfo;
    /// `CURSOR_SHOWING`.
    const CURSOR_SHOWING: u32 = 1;
    let p = GuestPtr::<CursorInfo>::new(pci);
    if p.is_null() {
        ptr::set_last_error(998);
        return 0;
    }
    if field!(p, CursorInfo.cb_size).read() as usize != core::mem::size_of::<CursorInfo>() {
        ptr::set_last_error(87);
        return 0;
    }
    let showing = cur(c::SHOW_COUNT, &[]) as i64 as i32 >= 0;
    field!(p, CursorInfo.flags).write(if showing { CURSOR_SHOWING } else { 0 });
    field!(p, CursorInfo.h_cursor).write(GetCursor());
    let mut pt = nt_types::abi::Point::default();
    let ok = crate::mouse::GetCursorPos(ptr::addr_of(&mut pt));
    field!(p, CursorInfo.pt_screen_pos).write(pt);
    ok
}

/// A cursor or icon object (no error otherwise).
pub(crate) fn is_image(h: u64) -> bool {
    call_e(op::CURSOR, &[c::VALID, h]).0 != 0
}

/// MessageBeep: no sound device is used; TRUE with ERROR_NOT_SUPPORTED, as
/// Windows answers without one (D374, run r3 cur-wm-setcursor-error).
#[unsafe(no_mangle)]
pub extern "system" fn MessageBeep(_kind: u32) -> u32 {
    ptr::set_last_error(50);
    1
}

/// DefWindowProc's WM_SETCURSOR (D369, run r3 cur-wm-setcursor-*): a
/// child asks its parent first; the client gets the class cursor, a
/// sizing border its sizing cursor (TRUE), HTERROR with a button press a
/// beep and the arrow, anything else the arrow.
pub(crate) fn default_setcursor(hwnd: u64, lparam: u64) -> u64 {
    let hit = lparam as u16 as i16;
    let mouse = (lparam >> 16) as u16;
    let parent = crate::state::GetParent(hwnd);
    let child = call_e(op::LONG, &[hwnd, (-16i64) as u64, 0, 0, 4, 0]).0 & 0x4000_0000 != 0;
    if child && parent != 0 && crate::SendMessageW(parent, 0x20, hwnd, lparam) != 0 {
        return 1;
    }
    let arrow = || cur(c::SYSTEM, &[0, 32512]);
    match hit {
        1 => {
            let class = crate::GetClassLongPtrW(hwnd, -12);
            if class != 0 {
                SetCursor(class);
            }
            0
        }
        10..=17 => {
            let id = match hit {
                10 | 11 => 32644,
                12 | 15 => 32645,
                13 | 17 => 32642,
                _ => 32643,
            };
            SetCursor(cur(c::SYSTEM, &[0, id]));
            1
        }
        -2 => {
            if matches!(mouse, 0x201 | 0x204 | 0x207 | 0x20B) {
                MessageBeep(0);
            }
            SetCursor(arrow());
            0
        }
        _ => {
            SetCursor(arrow());
            0
        }
    }
}

/// DefWindowProc's WM_SETICON (`set`) and WM_GETICON.
pub(crate) fn default_icon(hwnd: u64, which: u64, set: bool, value: u64) -> u64 {
    call_e(op::CURSOR, &[c::WINDOW_ICON, hwnd, which, u64::from(set), value]).0
}

// ------------------------------------------------------------ the caret

/// GetCaretBlinkTime: 530 ms (run r3 caret-blink-time).
#[unsafe(no_mangle)]
pub extern "system" fn GetCaretBlinkTime() -> u32 {
    530
}

const DSTINVERT: u64 = 0x0055_0009;
const CARET_ERASE: u64 = 0;
const CARET_BLINK: u64 = 1;
const CARET_DRAW: u64 = 2;
const CARET_ERASE_IN: u64 = 3;

/// The caret's drawing (D369): the host says whether to invert and where;
/// the rectangle is inverted in the caret window's DC. The caret's window.
pub(crate) fn caret_paint(mode: u64, hwnd: u64) -> u64 {
    let mut r = CaretRecord::default();
    let (flip, _) = call_e(op::CURSOR, &[c::CARET_INVERT, mode, hwnd, ptr::addr_of(&mut r)]);
    if flip != 0 {
        let dc = call_e(op::GET_DC, &[r.hwnd, 0]).0;
        if dc != 0 {
            call_e(op::GDI_PATBLT, &[dc, r.x, r.y, r.width, r.height, DSTINVERT]);
            call_e(op::RELEASE_DC, &[r.hwnd, dc]);
        }
    }
    r.hwnd
}

/// The caret's blink, due on its internal timer.
pub(crate) fn caret_blink() {
    caret_paint(CARET_BLINK, 0);
}

/// Before a window is painted its caret is erased (D369).
pub(crate) fn caret_before_paint(hwnd: u64) {
    caret_paint(CARET_ERASE_IN, hwnd);
}

fn caret_timer(hwnd: u64, on: bool) {
    if hwnd == 0 {
        return;
    }
    if on {
        call_e(op::SET_TIMER, &[hwnd, c::CARET_TIMER, u64::from(GetCaretBlinkTime()), 0]);
    } else {
        call_e(op::KILL_TIMER, &[hwnd, c::CARET_TIMER]);
    }
}

/// CreateCaret: the previous caret is erased and goes; the new one starts
/// hidden, blinking on its window's internal timer (D369).
#[unsafe(no_mangle)]
pub extern "system" fn CreateCaret(hwnd: u64, bitmap: u64, w: i32, h: i32) -> u32 {
    let old = caret_paint(CARET_ERASE, 0);
    let ok = cur(c::CARET_CREATE, &[hwnd, bitmap, w as i64 as u64, h as i64 as u64]) as u32;
    if ok != 0 {
        caret_timer(old, false);
        caret_timer(hwnd, true);
    }
    ok
}

#[unsafe(no_mangle)]
pub extern "system" fn DestroyCaret() -> u32 {
    let hwnd = caret_paint(CARET_ERASE, 0);
    let ok = cur(c::CARET_DESTROY, &[]) as u32;
    if ok != 0 {
        caret_timer(hwnd, false);
    }
    ok
}

/// ShowCaret: shown at once when its count reaches 0.
#[unsafe(no_mangle)]
pub extern "system" fn ShowCaret(hwnd: u64) -> u32 {
    let ok = cur(c::CARET_SHOW, &[hwnd, 1]) as u32;
    if ok != 0 {
        caret_paint(CARET_DRAW, 0);
    }
    ok
}

/// HideCaret: erased at once.
#[unsafe(no_mangle)]
pub extern "system" fn HideCaret(hwnd: u64) -> u32 {
    let ok = cur(c::CARET_SHOW, &[hwnd, 0]) as u32;
    if ok != 0 {
        caret_paint(CARET_ERASE, 0);
    }
    ok
}

/// SetCaretPos: erased where it was, drawn where it goes while shown.
#[unsafe(no_mangle)]
pub extern "system" fn SetCaretPos(x: i32, y: i32) -> u32 {
    caret_paint(CARET_ERASE, 0);
    let ok = cur(c::CARET_SET_POS, &[x as i64 as u64, y as i64 as u64]) as u32;
    if ok != 0 {
        caret_paint(CARET_DRAW, 0);
    }
    ok
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCaretPos(pt: u64) -> u32 {
    cur(c::CARET_GET_POS, &[pt]) as u32
}
