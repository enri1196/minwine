//! Menus (M9 Task 26, D370): the objects are the host's; the MF_* forms
//! of AppendMenu, InsertMenu and ModifyMenu become MENUITEMINFOW records
//! with UTF-16 strings here. SetMenu and DrawMenuBar recompute the frame
//! with SetWindowPos(SWP_FRAMECHANGED | ...) as Windows does (run r3
//! menu-setmenu-trace `posing:0x37`).

use crate::imports as k;
use crate::proc::{self, Buf};
use crate::{call, call_e, ptr};
use nt_types::window::{self as op, menu as m};

const MF_BITMAP: u32 = 0x4;
const MF_POPUP: u32 = 0x10;
const MF_OWNERDRAW: u32 = 0x100;
const MF_BYPOSITION: u32 = 0x400;
const MF_SEPARATOR: u32 = 0x800;
/// The type bits an MF_* item keeps (MFT_*).
const TYPES: u32 = 0x4 | 0x20 | 0x40 | 0x100 | 0x200 | 0x800 | 0x2000 | 0x4000;
/// The state bits (MFS_*).
const STATES: u32 = 0x1 | 0x2 | 0x8 | 0x80 | 0x1000;
const MIIM_STATE: u32 = 0x1;
const MIIM_ID: u32 = 0x2;
const MIIM_SUBMENU: u32 = 0x4;
const MIIM_TYPE: u32 = 0x10;
const MIIM_DATA: u32 = 0x20;
const RT_MENU: u64 = 4;
/// SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED.
const FRAME_CHANGED: u32 = 0x37;

fn menu(selector: u64, args: &[u64]) -> u64 {
    let mut v = [0u64; 8];
    v[0] = selector;
    v[1..1 + args.len()].copy_from_slice(args);
    call(op::MENU, &v[..1 + args.len()])
}

/// A selector whose failure answers -1 (GetMenuItemCount and the like).
fn menu_or_minus(selector: u64, args: &[u64]) -> u64 {
    let mut v = [0u64; 8];
    v[0] = selector;
    v[1..1 + args.len()].copy_from_slice(args);
    let (r, e) = call_e(op::MENU, &v[..1 + args.len()]);
    if e != 0 {
        ptr::set_last_error(e);
        return u64::MAX;
    }
    r
}

/// A MENUITEMINFOW for an MF_* item: a submenu for MF_POPUP, a bitmap for
/// MF_BITMAP, item data for MF_OWNERDRAW, else a string; MF_STRING with a
/// NULL string is a separator (run r3 menu-items-popup `105/0x803`).
fn from_flags(flags: u32, id: u64, item: u64, ansi: bool) -> Option<([u8; 80], Option<Buf>)> {
    let mut kind = flags & TYPES;
    let mut text = None;
    let mut data = 0;
    let mut type_data = 0;
    if flags & MF_OWNERDRAW != 0 {
        data = item;
    } else if flags & MF_BITMAP != 0 {
        type_data = item;
    } else if flags & MF_SEPARATOR == 0 {
        if item == 0 {
            kind |= MF_SEPARATOR;
        } else if ansi {
            let b = proc::a_to_w(item)?;
            type_data = b.0;
            text = Some(b);
        } else {
            type_data = item;
        }
    }
    let popup = flags & MF_POPUP != 0;
    let mut b = [0u8; 80];
    let mut put4 = |i: usize, v: u32| b[i..i + 4].copy_from_slice(&v.to_le_bytes());
    put4(0, 80);
    put4(4, MIIM_TYPE | MIIM_STATE | MIIM_ID | MIIM_SUBMENU | MIIM_DATA);
    put4(8, kind);
    put4(12, flags & STATES);
    put4(16, id as u32);
    b[24..32].copy_from_slice(&(if popup { id } else { 0 }).to_le_bytes());
    b[48..56].copy_from_slice(&data.to_le_bytes());
    b[56..64].copy_from_slice(&type_data.to_le_bytes());
    Some((b, text))
}

fn insert(h: u64, at: u32, flags: u32, id: u64, item: u64, ansi: bool) -> u32 {
    let Some((mut b, _keep)) = from_flags(flags, id, item, ansi) else {
        ptr::set_last_error(8);
        return 0;
    };
    let by = u64::from(flags & MF_BYPOSITION != 0);
    menu(m::INSERT, &[h, u64::from(at), by, ptr::addr_of(&mut b)]) as u32
}

fn modify(h: u64, at: u32, flags: u32, id: u64, item: u64, ansi: bool) -> u32 {
    let Some((mut b, _keep)) = from_flags(flags, id, item, ansi) else {
        ptr::set_last_error(8);
        return 0;
    };
    let by = u64::from(flags & MF_BYPOSITION != 0);
    menu(m::SET_ITEM, &[h, u64::from(at), by, ptr::addr_of(&mut b), 1]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateMenu() -> u64 {
    menu(m::CREATE, &[0])
}

#[unsafe(no_mangle)]
pub extern "system" fn CreatePopupMenu() -> u64 {
    menu(m::CREATE, &[1])
}

#[unsafe(no_mangle)]
pub extern "system" fn DestroyMenu(h: u64) -> u32 {
    menu(m::DESTROY, &[h]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn IsMenu(h: u64) -> u32 {
    menu(m::IS, &[h]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn AppendMenuW(h: u64, flags: u32, id: u64, item: u64) -> u32 {
    insert(h, u32::MAX, flags | MF_BYPOSITION, id, item, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn AppendMenuA(h: u64, flags: u32, id: u64, item: u64) -> u32 {
    insert(h, u32::MAX, flags | MF_BYPOSITION, id, item, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn InsertMenuW(h: u64, at: u32, flags: u32, id: u64, item: u64) -> u32 {
    insert(h, at, flags, id, item, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn InsertMenuA(h: u64, at: u32, flags: u32, id: u64, item: u64) -> u32 {
    insert(h, at, flags, id, item, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn ModifyMenuW(h: u64, at: u32, flags: u32, id: u64, item: u64) -> u32 {
    modify(h, at, flags, id, item, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn ModifyMenuA(h: u64, at: u32, flags: u32, id: u64, item: u64) -> u32 {
    modify(h, at, flags, id, item, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn InsertMenuItemW(h: u64, at: u32, by_position: u32, mii: u64) -> u32 {
    menu(m::INSERT, &[h, u64::from(at), u64::from(by_position != 0), mii]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetMenuItemInfoW(h: u64, at: u32, by_position: u32, mii: u64) -> u32 {
    menu(m::SET_ITEM, &[h, u64::from(at), u64::from(by_position != 0), mii, 0]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenuItemInfoW(h: u64, at: u32, by_position: u32, mii: u64) -> u32 {
    menu(m::GET_ITEM, &[h, u64::from(at), u64::from(by_position != 0), mii]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn DeleteMenu(h: u64, at: u32, flags: u32) -> u32 {
    menu(m::DELETE, &[h, u64::from(at), u64::from(flags & MF_BYPOSITION != 0), 1]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn RemoveMenu(h: u64, at: u32, flags: u32) -> u32 {
    menu(m::DELETE, &[h, u64::from(at), u64::from(flags & MF_BYPOSITION != 0), 0]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn CheckMenuItem(h: u64, id: u32, flags: u32) -> u32 {
    menu_or_minus(m::CHECK, &[h, u64::from(id), u64::from(flags & MF_BYPOSITION != 0), u64::from(flags & 8 != 0)])
        as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn CheckMenuRadioItem(h: u64, first: u32, last: u32, check: u32, flags: u32) -> u32 {
    let by = u64::from(flags & MF_BYPOSITION != 0);
    menu(m::RADIO, &[h, u64::from(first), u64::from(last), u64::from(check), by]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn EnableMenuItem(h: u64, id: u32, flags: u32) -> u32 {
    let by = u64::from(flags & MF_BYPOSITION != 0);
    menu_or_minus(m::ENABLE, &[h, u64::from(id), by, u64::from(flags & 3)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenuItemCount(h: u64) -> i32 {
    menu_or_minus(m::COUNT, &[h]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenuItemID(h: u64, pos: i32) -> u32 {
    menu_or_minus(m::ITEM_ID, &[h, pos as u32 as u64]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenuState(h: u64, id: u32, flags: u32) -> u32 {
    menu_or_minus(m::STATE, &[h, u64::from(id), u64::from(flags & MF_BYPOSITION != 0)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenuStringW(h: u64, id: u32, buffer: u64, max: i32, flags: u32) -> i32 {
    let by = u64::from(flags & MF_BYPOSITION != 0);
    menu(m::STRING, &[h, u64::from(id), by, buffer, max.max(0) as u64]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetSubMenu(h: u64, pos: i32) -> u64 {
    menu(m::SUBMENU, &[h, pos as u32 as u64])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenuDefaultItem(h: u64, by_position: u32, flags: u32) -> u32 {
    menu_or_minus(m::DEFAULT_GET, &[h, u64::from(by_position != 0), u64::from(flags)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetMenuDefaultItem(h: u64, item: u32, by_position: u32) -> u32 {
    menu(m::DEFAULT_SET, &[h, u64::from(item), u64::from(by_position != 0)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetMenuItemBitmaps(h: u64, at: u32, flags: u32, unchecked: u64, checked: u64) -> u32 {
    let by = u64::from(flags & MF_BYPOSITION != 0);
    menu(m::BITMAPS, &[h, u64::from(at), by, checked, unchecked]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenuInfo(h: u64, info: u64) -> u32 {
    menu(m::INFO_GET, &[h, info]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetMenuInfo(h: u64, info: u64) -> u32 {
    menu(m::INFO_SET, &[h, info]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenu(hwnd: u64) -> u64 {
    menu(m::GET_MENU, &[hwnd])
}

/// SetMenu: the frame is recomputed, which WM_NCCALCSIZE takes the bar's
/// band from; it ends with no error (run r3 menu-setmenu 1 0).
#[unsafe(no_mangle)]
pub extern "system" fn SetMenu(hwnd: u64, h: u64) -> u32 {
    if menu(m::SET_MENU, &[hwnd, h]) == 0 {
        return 0;
    }
    crate::geometry::SetWindowPos(hwnd, 0, 0, 0, 0, 0, FRAME_CHANGED);
    ptr::set_last_error(0);
    1
}

/// DrawMenuBar: the frame is recomputed and repainted (run r3
/// menu-drawmenubar-trace `posing:0x37`).
#[unsafe(no_mangle)]
pub extern "system" fn DrawMenuBar(hwnd: u64) -> u32 {
    let (bar, e) = call_e(op::MENU, &[m::HAS_BAR, hwnd]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    if bar != 0 {
        crate::geometry::SetWindowPos(hwnd, 0, 0, 0, 0, 0, FRAME_CHANGED);
    }
    ptr::set_last_error(0);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn GetSystemMenu(hwnd: u64, revert: u32) -> u64 {
    menu(m::SYSTEM, &[hwnd, u64::from(revert != 0)])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenuBarInfo(hwnd: u64, object: i32, item: i32, info: u64) -> u32 {
    menu(m::BAR_INFO, &[hwnd, object as u32 as u64, item as u32 as u64, info]) as u32
}

/// LoadMenuW and LoadMenuA: a module's RT_MENU template; a missing one
/// keeps FindResource's error (run r3 menu-load-missing 0 1812).
fn load_menu(module: u64, name: u64, ansi: bool) -> u64 {
    let wide = if ansi && name > 0xFFFF { proc::a_to_w(name) } else { None };
    if ansi && name > 0xFFFF && wide.is_none() {
        ptr::set_last_error(8);
        return 0;
    }
    let n = wide.as_ref().map_or(name, |b| b.0);
    let res = k::FindResourceW(module, n, RT_MENU);
    if res == 0 {
        return 0;
    }
    let size = k::SizeofResource(module, res);
    let bits = k::LockResource(k::LoadResource(module, res));
    menu(m::LOAD, &[bits, u64::from(size)])
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadMenuW(module: u64, name: u64) -> u64 {
    load_menu(module, name, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadMenuA(module: u64, name: u64) -> u64 {
    load_menu(module, name, true)
}

/// DefWindowProc's WM_NCPAINT: a top-level window's menu bar through its
/// window DC (D370); nothing else of the frame is minwine's to draw (D366).
pub(crate) fn paint_bar(hwnd: u64) {
    if call_e(op::MENU, &[m::HAS_BAR, hwnd]).0 == 0 {
        return;
    }
    let hdc = crate::GetWindowDC(hwnd);
    if hdc == 0 {
        return;
    }
    let (_, _) = call_e(op::MENU, &[m::DRAW_BAR, hwnd, hdc]);
    crate::ReleaseDC(hwnd, hdc);
}

// ------------------------------------------------------------ popup menus (D370, D386)

const WM_CLOSE: u32 = 0x10;
const WM_PAINT: u32 = 0x0F;
const WM_ERASEBKGND: u32 = 0x14;
const WM_NCPAINT: u32 = 0x85;
const WM_MOUSEACTIVATE: u32 = 0x21;
const WM_KEYDOWN: u32 = 0x100;
const WM_SYSKEYDOWN: u32 = 0x104;
const WM_CHAR: u32 = 0x102;
const WM_SYSCHAR: u32 = 0x106;
const WM_KEYUP: u32 = 0x101;
const WM_DEADCHAR: u32 = 0x103;
const WM_SYSDEADCHAR: u32 = 0x107;
const WM_SYSCOMMAND: u32 = 0x112;
const WM_MENUCHAR: u32 = 0x120;
const VK_MENU: u32 = 0x12;
const VK_F10: u32 = 0x79;
const MF_SYSMENU: u32 = 0x2000;
const MF_STRING_POPUP: u32 = 0x10;
const WM_SYSKEYUP: u32 = 0x105;
const WM_QUIT: u32 = 0x12;
const WM_COMMAND: u32 = 0x111;
const WM_INITMENU: u32 = 0x116;
const WM_INITMENUPOPUP: u32 = 0x117;
const WM_MENUSELECT: u32 = 0x11F;
const WM_ENTERIDLE: u32 = 0x121;
const WM_MENUCOMMAND: u32 = 0x126;
const WM_UNINITMENUPOPUP: u32 = 0x125;
const WM_ENTERMENULOOP: u32 = 0x211;
const WM_EXITMENULOOP: u32 = 0x212;
const MSGF_MENU: u64 = 2;
const MF_HILITE: u32 = 0x80;
const MF_GRAYED_DISABLED: u32 = 0x3;
const TPM_CENTERALIGN: u32 = 0x4;
const TPM_RIGHTALIGN: u32 = 0x8;
const TPM_VCENTERALIGN: u32 = 0x10;
const TPM_BOTTOMALIGN: u32 = 0x20;
const TPM_NONOTIFY: u32 = 0x80;
const TPM_RETURNCMD: u32 = 0x100;
const MNS_NOTIFYBYPOS: u32 = 0x0800_0000;
/// The menu window's class, styles and extra bytes (run r3
/// ctl-classinfo-menu, menu-window-*).
const MENU_CLASS: &[u16] = &[b'#' as u16, b'3' as u16, b'2' as u16, b'7' as u16, b'6' as u16, b'8' as u16, 0];
const MENU_CLASS_STYLE: u32 = 0x20808;
const MENU_STYLE: u32 = 0x8480_0000;
const MENU_EX_STYLE: u32 = 0x189;
/// Window extra bytes of a menu window: the menu, the selected item.
const EXTRA_MENU: i32 = 0;
const EXTRA_SELECTED: i32 = 8;

/// Register user32's system classes (D371, D386): at process start.
pub(crate) fn register_system_classes(instance: u64) {
    let mut wc = [0u8; 80];
    wc[..4].copy_from_slice(&80u32.to_le_bytes());
    wc[4..8].copy_from_slice(&MENU_CLASS_STYLE.to_le_bytes());
    let procedure = menu_window_proc as extern "system" fn(u64, u32, u64, u64) -> u64;
    wc[8..16].copy_from_slice(&(procedure as usize as u64).to_le_bytes());
    wc[20..24].copy_from_slice(&24u32.to_le_bytes());
    wc[24..32].copy_from_slice(&instance.to_le_bytes());
    wc[48..56].copy_from_slice(&5u64.to_le_bytes());
    wc[64..72].copy_from_slice(&(MENU_CLASS.as_ptr() as u64).to_le_bytes());
    // 2: a system class (op::REGISTER), Unicode.
    let _ = call_e(op::REGISTER, &[ptr::addr_of(&mut wc), 2]);
    crate::controls::register(instance);
}

/// Paint menu window `hwnd` whole (its frame is its own, D386).
fn paint_popup(hwnd: u64) {
    let menu = crate::GetWindowLongPtrW(hwnd, EXTRA_MENU);
    let selected = crate::GetWindowLongPtrW(hwnd, EXTRA_SELECTED);
    let hdc = crate::GetWindowDC(hwnd);
    if hdc != 0 {
        let _ = call_e(op::MENU, &[m::DRAW_POPUP, hwnd, hdc, menu, selected]);
        crate::ReleaseDC(hwnd, hdc);
    }
}

/// The `#32768` window procedure: it paints the menu; a close request
/// (the compositor's `popup_done`) ends the menu.
pub extern "system" fn menu_window_proc(hwnd: u64, message: u32, wparam: u64, lparam: u64) -> u64 {
    match message {
        WM_NCPAINT => {
            paint_popup(hwnd);
            0
        }
        WM_PAINT => {
            let mut ps = [0u8; 72];
            if crate::BeginPaint(hwnd, ptr::addr_of(&mut ps)) != 0 {
                paint_popup(hwnd);
                crate::EndPaint(hwnd, ptr::addr_of(&mut ps));
            }
            0
        }
        WM_ERASEBKGND => 1,
        // MA_NOACTIVATE: a menu never takes the activation.
        WM_MOUSEACTIVATE => 3,
        WM_CLOSE => {
            EndMenu();
            0
        }
        _ => crate::DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

/// EndMenu: the calling thread's menu ends; TRUE either way (run r3
/// menu-endmenu-outside 1 12345).
#[unsafe(no_mangle)]
pub extern "system" fn EndMenu() -> u32 {
    let _ = call_e(op::MENU, &[m::END_MENU]);
    1
}

fn state_of(menu: u64, i: i32) -> u32 {
    GetMenuState(menu, i as u32, MF_BYPOSITION)
}

/// WM_MENUSELECT for item `i`: its id (its position for a submenu) and
/// its flags with MF_HILITE (run r3 `menusel:201,0x80`, `202,0x81`).
fn menu_select(owner: u64, menu: u64, i: i32) {
    menu_select_ex(owner, menu, i, 0);
}

/// [`menu_select`] with `extra` flags: MF_SYSMENU for the system menu's
/// items (Task 27 r3 `menuselect:0xf120,0x2083,sys`).
fn menu_select_ex(owner: u64, menu: u64, i: i32, extra: u32) {
    let st = state_of(menu, i);
    let popup = st & MF_POPUP != 0;
    let id = if popup { i as u32 } else { GetMenuItemID(menu, i) };
    let flags = if popup { (st & 0xFF) | MF_POPUP } else { st & 0xFFFF } | MF_HILITE | extra;
    let wp = u64::from(id & 0xFFFF) | (u64::from(flags & 0xFFFF) << 16);
    crate::SendMessageW(owner, WM_MENUSELECT, wp, menu);
}

/// The next selectable item from `from` in direction `step` (separators
/// skipped; disabled items can be selected, run r3
/// menu-track-returncmd-down2-enter).
fn next_item(menu: u64, from: i32, step: i32) -> i32 {
    let n = GetMenuItemCount(menu);
    if n <= 0 {
        return -1;
    }
    let mut i = from;
    for _ in 0..n {
        i = if i < 0 { if step > 0 { 0 } else { n - 1 } } else { (i + step).rem_euclid(n) };
        if state_of(menu, i) & MF_SEPARATOR == 0 {
            return i;
        }
    }
    -1
}

/// The menu window's position (D370): the point by the TPM_* alignment,
/// kept inside the work area of the point's monitor.
fn place(x: i32, y: i32, w: i32, h: i32, flags: u32) -> (i32, i32) {
    let mut px = if flags & TPM_RIGHTALIGN != 0 {
        x - w
    } else if flags & TPM_CENTERALIGN != 0 {
        x - w / 2
    } else {
        x
    };
    let mut py = if flags & TPM_BOTTOMALIGN != 0 {
        y - h
    } else if flags & TPM_VCENTERALIGN != 0 {
        y - h / 2
    } else {
        y
    };
    let pt = u64::from(x as u32) | (u64::from(y as u32) << 32);
    let mon = crate::geometry::MonitorFromPoint(pt, 2);
    let mut mi = [0u8; 40];
    mi[..4].copy_from_slice(&40u32.to_le_bytes());
    if mon != 0 && crate::geometry::GetMonitorInfoW(mon, ptr::addr_of(&mut mi)) != 0 {
        let v = |i: usize| i32::from_le_bytes(mi[i..i + 4].try_into().expect("4"));
        let (l, t, r, b) = (v(20), v(24), v(28), v(32));
        if px + w > r {
            px = if x - w >= l { x - w } else { r - w };
        }
        if py + h > b {
            py = if y - h >= t { y - h } else { b - h };
        }
        px = px.max(l);
        py = py.max(t);
    }
    (px, py)
}

/// A `#32768` window for `menu` at (`x`, `y`) by the TPM_* `flags`,
/// shown without the activation; 0 when it could not be made.
fn open_window(menu: u64, owner: u64, x: i32, y: i32, flags: u32) -> u64 {
    let size = call_e(op::MENU, &[m::POPUP_SIZE, menu, owner]).0;
    let (w, h) = ((size >> 32) as i32, size as u32 as i32);
    let (px, py) = place(x, y, w, h, flags);
    let window =
        crate::CreateWindowExW(MENU_EX_STYLE, MENU_CLASS.as_ptr() as u64, 0, MENU_STYLE, px, py, w, h, 0, 0, 0, 0);
    if window != 0 {
        crate::SetWindowLongPtrW(window, EXTRA_MENU, menu);
        crate::SetWindowLongPtrW(window, EXTRA_SELECTED, u64::MAX);
        // SW_SHOWNA: shown without taking the activation.
        crate::ShowWindow(window, 8);
    }
    window
}

/// Show item `i` of menu window `window` highlighted.
fn show_selected(window: u64, i: i32) {
    if window != 0 {
        crate::SetWindowLongPtrW(window, EXTRA_SELECTED, i as i64 as u64);
        paint_popup(window);
    }
}

/// The items character `c` chooses in `menu` by mnemonic (D412): how many,
/// and the first's position.
fn mnemonic(menu: u64, c: u16) -> (u32, i32) {
    let found = call_e(op::MENU, &[m::MNEMONIC, menu, u64::from(c)]).0;
    let (count, first) = ((found >> 32) as u32, found as u32);
    if count == 0 || first == u32::MAX { (0, -1) } else { (count, first as i32) }
}

/// TrackPopupMenu(Ex)'s modal loop on the calling thread (D370, D386).
fn track(menu: u64, flags: u32, x: i32, y: i32, owner: u64, tpm: u64) -> u32 {
    if call_e(op::MENU, &[m::IS, menu]).1 != 0 {
        ptr::set_last_error(1401);
        return 0;
    }
    if owner == 0 || crate::state::IsWindow(owner) == 0 {
        ptr::set_last_error(1400);
        return 0;
    }
    if tpm != 0 && ptr::read_u32(tpm) != 20 {
        ptr::set_last_error(87);
        return 0;
    }
    if call(op::MENU, &[m::TRACK, owner, menu, 1]) == 0 {
        return 0;
    }
    let notify = flags & TPM_NONOTIFY == 0;
    if notify {
        crate::SendMessageW(owner, WM_ENTERMENULOOP, 1, 0);
        crate::SendMessageW(owner, WM_INITMENU, menu, 0);
        crate::SendMessageW(owner, WM_INITMENUPOPUP, menu, 0);
    }
    crate::focus::SetCapture(owner);
    let window = open_window(menu, owner, x, y, flags);
    let mut selected: i32 = -1;
    let mut chosen: Option<i32> = None;
    let mut idle_sent = false;
    let mut msg = [0u8; 48];
    loop {
        if call_e(op::MENU, &[m::TRACK_ENDED]).0 != 0 {
            break;
        }
        if crate::PeekMessageW(ptr::addr_of(&mut msg), 0, 0, 0, 1) == 0 {
            // An empty queue: WM_ENTERIDLE once (run r3
            // menu-track-trace-timer-only `idle:2`), then wait.
            if notify && !idle_sent {
                idle_sent = true;
                crate::SendMessageW(owner, WM_ENTERIDLE, MSGF_MENU, window);
                continue;
            }
            crate::MsgWaitForMultipleObjects(0, 0, 0, 100, 0x4FF);
            continue;
        }
        idle_sent = false;
        // WH_SYSMSGFILTER and WH_MSGFILTER with MSGF_MENU (M9 Task 46,
        // D442).
        if crate::hooks::msg_filter(ptr::addr_of(&mut msg), crate::hooks::MSGF_MENU) {
            continue;
        }
        let message = u32::from_le_bytes(msg[8..12].try_into().expect("4"));
        let wparam = u64::from_le_bytes(msg[16..24].try_into().expect("8"));
        match message {
            WM_QUIT => {
                crate::PostQuitMessage(wparam as i32);
                break;
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let vk = wparam as u32;
                let select = |i: i32, selected: &mut i32| {
                    *selected = i;
                    show_selected(window, i);
                    if i >= 0 {
                        menu_select(owner, menu, i);
                    }
                };
                match vk {
                    0x28 | 0x26 => {
                        let i = next_item(menu, selected, if vk == 0x28 { 1 } else { -1 });
                        select(i, &mut selected);
                    }
                    0x0D => {
                        if selected >= 0 {
                            let st = state_of(menu, selected);
                            // A disabled item ends the menu with nothing
                            // chosen (run r3 menu-track-returncmd-down2-enter).
                            if st & MF_GRAYED_DISABLED == 0 && st & MF_POPUP == 0 {
                                chosen = Some(selected);
                            }
                            if st & MF_POPUP == 0 {
                                break;
                            }
                        }
                    }
                    // Escape, and Alt or F10 (D415: AltGr's right Alt ends
                    // it too, r3 pm-it-altgr-oem1-bracket).
                    0x1B | VK_MENU | VK_F10 => break,
                    // Another key's character chooses by mnemonic (D412).
                    _ => {
                        crate::TranslateMessage(ptr::addr_of(&mut msg));
                    }
                }
            }
            WM_CHAR | WM_SYSCHAR => {
                let (count, first) = mnemonic(menu, wparam as u16);
                if count >= 1 {
                    selected = first;
                    show_selected(window, first);
                    menu_select(owner, menu, first);
                    let st = state_of(menu, first);
                    if count == 1 && st & MF_POPUP == 0 {
                        if st & MF_GRAYED_DISABLED == 0 {
                            chosen = Some(first);
                        }
                        break;
                    }
                }
            }
            // The menu owns the keyboard while it runs.
            WM_KEYUP | WM_SYSKEYUP | WM_DEADCHAR | WM_SYSDEADCHAR => {}
            _ => {
                crate::DispatchMessageW(ptr::addr_of(&mut msg));
            }
        }
    }
    // WM_CAPTURECHANGED(0) to the owner (run r3 `capchg:0`), unless
    // WM_CANCELMODE took the capture already.
    if crate::focus::GetCapture() == owner {
        crate::focus::ReleaseCapture();
    }
    if window != 0 {
        crate::DestroyWindow(window);
    }
    if notify {
        crate::SendMessageW(owner, WM_UNINITMENUPOPUP, menu, 0);
    }
    crate::SendMessageW(owner, WM_MENUSELECT, 0xFFFF_0000, 0);
    if notify {
        crate::SendMessageW(owner, WM_EXITMENULOOP, 1, 0);
    }
    let _ = call_e(op::MENU, &[m::TRACK, owner, menu, 0]);
    let id = chosen.map_or(0, |i| GetMenuItemID(menu, i));
    ptr::set_last_error(0);
    if flags & TPM_RETURNCMD != 0 {
        return id;
    }
    if let Some(i) = chosen {
        let mut info = [0u8; 40];
        info[..4].copy_from_slice(&40u32.to_le_bytes());
        info[4..8].copy_from_slice(&0x10u32.to_le_bytes());
        GetMenuInfo(menu, ptr::addr_of(&mut info));
        let style = u32::from_le_bytes(info[8..12].try_into().expect("4"));
        // WM_COMMAND after the loop (run r3 menu-track-trace-command-down-enter
        // `cmd:201,0,0`), or WM_MENUCOMMAND under MNS_NOTIFYBYPOS.
        if style & MNS_NOTIFYBYPOS != 0 {
            crate::PostMessageW(owner, WM_MENUCOMMAND, i as u64, menu);
        } else {
            crate::PostMessageW(owner, WM_COMMAND, u64::from(id & 0xFFFF), 0);
        }
        ptr::set_last_error(0);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn TrackPopupMenu(
    menu: u64,
    flags: u32,
    x: i32,
    y: i32,
    reserved: i32,
    owner: u64,
    rect: u64,
) -> u32 {
    let _ = (reserved, rect);
    track(menu, flags, x, y, owner, 0)
}

/// TrackPopupMenuEx: TPMPARAMS (cbSize 20) is checked; its exclusion
/// rectangle is not used (D386).
#[unsafe(no_mangle)]
pub extern "system" fn TrackPopupMenuEx(menu: u64, flags: u32, x: i32, y: i32, owner: u64, tpm: u64) -> u32 {
    track(menu, flags, x, y, owner, tpm)
}

// ------------------------------------------------------------ the menu bar's keyboard loop (D412, D415)

/// Where the bar loop's selection is on the top level: a bar item, or the
/// system menu (through its wrapper).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Top {
    None,
    Item(i32),
    System,
}

/// An open popup: its menu, window, selected item, and whether it is the
/// system menu.
struct Open {
    menu: u64,
    window: u64,
    selected: i32,
    system: bool,
}

struct Bar {
    owner: u64,
    /// The window's menu bar, 0 for none (the loop then runs on the system
    /// menu).
    bar: u64,
    system: u64,
    /// A menu holding the system menu as its only item (D415).
    wrapper: u64,
    top: Top,
    open: Option<Open>,
    /// The chosen item: its menu, position, and whether it is a system
    /// command.
    chosen: Option<(u64, i32, bool)>,
}

const OBJID_MENU: i32 = -3;
const MNC_EXECUTE: u64 = 2;

impl Bar {
    fn count(&self) -> i32 {
        if self.bar != 0 { GetMenuItemCount(self.bar).max(0) } else { 0 }
    }

    /// Select `t` on the top level, telling the owner when it changes (or
    /// always, with `force`, after a popup closed).
    fn select_top(&mut self, t: Top, force: bool) {
        if t == self.top && !force {
            return;
        }
        self.top = t;
        match t {
            Top::Item(i) => menu_select(self.owner, self.bar, i),
            Top::System => {
                let flags = MF_SYSMENU | MF_POPUP | MF_HILITE;
                crate::SendMessageW(self.owner, WM_MENUSELECT, u64::from(flags) << 16, self.wrapper);
            }
            Top::None => {}
        }
    }

    /// The submenu the top-level selection opens, with its position and
    /// whether it is the system menu.
    fn submenu(&self) -> Option<(u64, i32, bool)> {
        match self.top {
            Top::Item(i) => match GetSubMenu(self.bar, i) {
                0 => None,
                s => Some((s, i, false)),
            },
            Top::System if self.system != 0 => Some((self.system, 0, true)),
            _ => None,
        }
    }

    /// Open the selection's popup with its first item selected (r3
    /// `mb-f10-down-*`: WM_INITMENUPOPUP, then WM_MENUSELECT).
    fn open_popup(&mut self) -> bool {
        let Some((menu, pos, system)) = self.submenu() else { return false };
        let lp = u64::from(pos as u32 & 0xFFFF) | (u64::from(system) << 16);
        crate::SendMessageW(self.owner, WM_INITMENUPOPUP, menu, lp);
        let (x, y) = self.popup_origin(pos, system);
        let window = open_window(menu, self.owner, x, y, 0);
        let mut o = Open { menu, window, selected: -1, system };
        let first = next_item(menu, -1, 1);
        if first >= 0 {
            o.selected = first;
            show_selected(window, first);
            menu_select_ex(self.owner, menu, first, if system { MF_SYSMENU } else { 0 });
        }
        self.open = Some(o);
        true
    }

    /// Below the bar item, or at the window's corner for the system menu.
    fn popup_origin(&self, pos: i32, system: bool) -> (i32, i32) {
        let rd = |b: &[u8], i: usize| i32::from_le_bytes(b[i..i + 4].try_into().expect("4"));
        if !system {
            let mut info = [0u8; 48];
            info[..4].copy_from_slice(&48u32.to_le_bytes());
            if GetMenuBarInfo(self.owner, OBJID_MENU, pos + 1, ptr::addr_of(&mut info)) != 0 {
                return (rd(&info, 4), rd(&info, 16));
            }
        }
        let mut r = [0u8; 16];
        crate::geometry::GetWindowRect(self.owner, ptr::addr_of(&mut r));
        (rd(&r, 0), rd(&r, 4))
    }

    /// Close the open popup (WM_UNINITMENUPOPUP); with `reselect`, the
    /// top-level item is selected again (r3 `mb-alt-down-esc-esc`).
    fn close_popup(&mut self, reselect: bool) {
        let Some(o) = self.open.take() else { return };
        let lp = if o.system { u64::from(MF_SYSMENU) << 16 } else { 0 };
        crate::SendMessageW(self.owner, WM_UNINITMENUPOPUP, o.menu, lp);
        if o.window != 0 {
            crate::DestroyWindow(o.window);
        }
        if reselect {
            let t = self.top;
            self.select_top(t, true);
        }
    }

    /// Right (`step` 1) or Left (-1) on the top level: the bar items, then
    /// the system menu (r3 `mb-f10-left-esc`); an open popup moves with it
    /// (r3 `mb-alt-f-right-esc`).
    fn step(&mut self, step: i32) {
        let n = self.count();
        if n == 0 {
            return;
        }
        let was_open = self.open.is_some();
        self.close_popup(true);
        let next = match self.top {
            Top::Item(i) if (i + step) < 0 || (i + step) >= n => Top::System,
            Top::Item(i) => Top::Item(i + step),
            _ if step > 0 => Top::Item(0),
            _ => Top::Item(n - 1),
        };
        self.select_top(next, false);
        if was_open {
            self.open_popup();
        }
    }

    /// Move the open popup's selection.
    fn step_popup(&mut self, step: i32) {
        let owner = self.owner;
        if let Some(o) = self.open.as_mut() {
            let i = next_item(o.menu, o.selected, step);
            if i >= 0 && i != o.selected {
                o.selected = i;
                show_selected(o.window, i);
                menu_select_ex(owner, o.menu, i, if o.system { MF_SYSMENU } else { 0 });
            }
        }
    }

    /// Choose item `i` of `menu`: a disabled one ends the loop with
    /// nothing (r3 `mb-f10-right-down-enter-disabled`). True when the loop
    /// ends.
    fn choose(&mut self, menu: u64, i: i32, system: bool) -> bool {
        let st = state_of(menu, i);
        if st & MF_POPUP != 0 {
            return false;
        }
        if st & MF_GRAYED_DISABLED == 0 {
            self.chosen = Some((menu, i, system));
        }
        true
    }

    /// A character (D412: mnemonics by character). True when the loop
    /// ends.
    fn character(&mut self, c: u16) -> bool {
        if c == u16::from(b' ') && self.system != 0 && !self.open.as_ref().is_some_and(|o| o.system) {
            self.close_popup(false);
            self.select_top(Top::System, false);
            self.open_popup();
            return false;
        }
        if let Some((menu, selected, system)) = self.open.as_ref().map(|o| (o.menu, o.selected, o.system)) {
            let (count, first) = mnemonic(menu, c);
            if count == 0 {
                let flags = MF_POPUP | if system { MF_SYSMENU } else { 0 };
                let r = crate::SendMessageW(self.owner, WM_MENUCHAR, u64::from(c) | u64::from(flags) << 16, menu);
                return r >> 16 & 0xFFFF == MNC_EXECUTE && self.choose(menu, (r & 0xFFFF) as i32, system);
            }
            if first != selected {
                let owner = self.owner;
                if let Some(o) = self.open.as_mut() {
                    o.selected = first;
                    show_selected(o.window, first);
                }
                menu_select_ex(owner, menu, first, if system { MF_SYSMENU } else { 0 });
            }
            return count == 1 && self.choose(menu, first, system);
        }
        // On the top level: the bar's mnemonics, else WM_MENUCHAR, which
        // ends the loop (r3 mb-f10-q, mb-alt-q, mb-nobar-alt-f).
        let (count, first) = if self.bar != 0 { mnemonic(self.bar, c) } else { (0, -1) };
        if count == 0 {
            let (menu, flags) = if self.bar != 0 { (self.bar, 0) } else { (self.wrapper, MF_SYSMENU) };
            let r = crate::SendMessageW(self.owner, WM_MENUCHAR, u64::from(c) | u64::from(flags) << 16, menu);
            if r >> 16 & 0xFFFF == MNC_EXECUTE && self.bar != 0 {
                self.choose(self.bar, (r & 0xFFFF) as i32, false);
            }
            return true;
        }
        self.select_top(Top::Item(first), false);
        if self.open_popup() {
            return false;
        }
        self.choose(self.bar, first, false)
    }

    /// A key-down (r3 `mb-*`). True when the loop ends.
    fn key(&mut self, vk: u32, msg: &mut [u8; 48]) -> bool {
        match vk {
            // Alt or F10 ends it at once (mb-f10-alt, mb-f10-f10).
            VK_MENU | VK_F10 => true,
            0x1B => {
                if self.open.is_some() {
                    self.close_popup(true);
                    false
                } else {
                    true
                }
            }
            0x27 => {
                self.step(1);
                false
            }
            0x25 => {
                self.step(-1);
                false
            }
            0x26 | 0x28 => {
                if self.open.is_some() {
                    self.step_popup(if vk == 0x28 { 1 } else { -1 });
                } else {
                    self.open_popup();
                }
                false
            }
            0x0D => match self.open.as_ref().map(|o| (o.menu, o.selected, o.system)) {
                Some((menu, i, system)) => i >= 0 && self.choose(menu, i, system),
                None => match self.top {
                    Top::Item(i) if GetSubMenu(self.bar, i) == 0 => self.choose(self.bar, i, false),
                    _ => {
                        self.open_popup();
                        false
                    }
                },
            },
            _ => {
                crate::TranslateMessage(ptr::addr_of(msg));
                false
            }
        }
    }
}

/// WM_SYSCOMMAND(SC_KEYMENU, `lparam`)'s keyboard loop on the menu bar of
/// `owner`, or on its system menu when it has none (D412, D415): lParam 0
/// selects the first item, a space opens the system menu, another
/// character chooses by mnemonic.
pub(crate) fn bar_loop(owner: u64, lparam: u64) {
    let child = crate::GetWindowLongW(owner, -16) & 0x4000_0000 != 0;
    let bar = if child { 0 } else { GetMenu(owner) };
    let system = GetSystemMenu(owner, 0);
    let wrapper = CreatePopupMenu();
    if wrapper != 0 && system != 0 {
        let empty = [0u16; 1];
        AppendMenuW(wrapper, MF_STRING_POPUP, system, empty.as_ptr() as u64);
    }
    let top_menu = if bar != 0 { bar } else { wrapper };
    if top_menu == 0 || call(op::MENU, &[m::TRACK, owner, top_menu, 1]) == 0 {
        drop_wrapper(wrapper, system);
        return;
    }
    crate::SendMessageW(owner, WM_ENTERMENULOOP, 0, 0);
    crate::SendMessageW(owner, WM_INITMENU, top_menu, 0);
    crate::focus::SetCapture(owner);
    let mut b = Bar { owner, bar, system, wrapper, top: Top::None, open: None, chosen: None };
    let mut done = match lparam {
        0 => {
            b.select_top(if bar != 0 { Top::Item(0) } else { Top::System }, false);
            false
        }
        c => b.character(c as u16),
    };
    let mut msg = [0u8; 48];
    while !done {
        if call_e(op::MENU, &[m::TRACK_ENDED]).0 != 0 {
            break;
        }
        if crate::PeekMessageW(ptr::addr_of(&mut msg), 0, 0, 0, 1) == 0 {
            crate::MsgWaitForMultipleObjects(0, 0, 0, 100, 0x4FF);
            continue;
        }
        if crate::hooks::msg_filter(ptr::addr_of(&mut msg), crate::hooks::MSGF_MENU) {
            continue;
        }
        let message = u32::from_le_bytes(msg[8..12].try_into().expect("4"));
        let wparam = u64::from_le_bytes(msg[16..24].try_into().expect("8"));
        done = match message {
            WM_QUIT => {
                crate::PostQuitMessage(wparam as i32);
                true
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => b.key(wparam as u32, &mut msg),
            WM_CHAR | WM_SYSCHAR => b.character(wparam as u16),
            // The loop owns the keyboard (D415).
            WM_KEYUP | WM_SYSKEYUP | WM_DEADCHAR | WM_SYSDEADCHAR => false,
            _ => {
                crate::DispatchMessageW(ptr::addr_of(&mut msg));
                false
            }
        };
    }
    // The end (r3 mb-*): the popup, the capture, WM_MENUSELECT(0, 0xFFFF,
    // 0), WM_EXITMENULOOP, then the command.
    b.close_popup(false);
    if crate::focus::GetCapture() == owner {
        crate::focus::ReleaseCapture();
    }
    crate::SendMessageW(owner, WM_MENUSELECT, 0xFFFF_0000, 0);
    crate::SendMessageW(owner, WM_EXITMENULOOP, 0, 0);
    let _ = call_e(op::MENU, &[m::TRACK, owner, top_menu, 0]);
    let chosen = b.chosen;
    drop_wrapper(wrapper, system);
    if let Some((menu, i, sys)) = chosen {
        let id = GetMenuItemID(menu, i);
        if sys {
            crate::PostMessageW(owner, WM_SYSCOMMAND, u64::from(id), 0);
        } else {
            crate::PostMessageW(owner, WM_COMMAND, u64::from(id & 0xFFFF), 0);
        }
    }
}

/// Destroy the loop's wrapper without the system menu it holds.
fn drop_wrapper(wrapper: u64, system: u64) {
    if wrapper == 0 {
        return;
    }
    if system != 0 {
        RemoveMenu(wrapper, 0, MF_BYPOSITION);
    }
    DestroyMenu(wrapper);
}
