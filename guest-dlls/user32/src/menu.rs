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
