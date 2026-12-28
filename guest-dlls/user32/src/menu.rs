//! Menus (M9 Task 26, D370): the objects are the host's; the MF_* forms
//! of AppendMenu, InsertMenu and ModifyMenu become MENUITEMINFOW records
//! with UTF-16 strings here. SetMenu and DrawMenuBar recompute the frame
//! with SetWindowPos(SWP_FRAMECHANGED | ...) as Windows does (run r3
//! menu-setmenu-trace `posing:0x37`).

use crate::old::imports as k;
use crate::old::imports::HeapBlock;
use crate::old::proc;
use crate::old::ptr::GuestPtr;
use crate::old::{call, call_e, ptr};
use core::sync::atomic::{AtomicU64, Ordering};
use guest_common::field;
use nt_types::abi::{MenuBarInfo, MenuInfo, MenuItemInfoW, MonitorInfo, Msg, Rect, WndClassExW};
use nt_types::window::{self as op, menu as m};
use nt_types::{Ptr, SPtr, winevent as we};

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
const MIIM_STRING: u32 = 0x40;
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
fn from_flags(flags: u32, id: u64, item: u64, ansi: bool) -> Option<(MenuItemInfoW, Option<HeapBlock>)> {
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
            type_data = b.addr();
            text = Some(b);
        } else {
            type_data = item;
        }
    }
    let popup = flags & MF_POPUP != 0;
    let b = MenuItemInfoW {
        cb_size: size_of::<MenuItemInfoW>() as u32,
        mask: MIIM_TYPE | MIIM_STATE | MIIM_ID | MIIM_SUBMENU | MIIM_DATA,
        kind,
        state: flags & STATES,
        id: id as u32,
        sub_menu: if popup { nt_types::narrow(id) } else { 0 },
        item_data: nt_types::narrow(data),
        type_data: nt_types::narrow(type_data),
        ..MenuItemInfoW::default()
    };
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
pub extern "system" fn DestroyMenu(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    menu(m::DESTROY, &[h]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn IsMenu(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    menu(m::IS, &[h]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn AppendMenuW(h: SPtr, flags: u32, id: Ptr, item: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let id = nt_types::wide(id);
    let item = nt_types::wide(item);
    insert(h, u32::MAX, flags | MF_BYPOSITION, id, item, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn AppendMenuA(h: SPtr, flags: u32, id: Ptr, item: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let id = nt_types::wide(id);
    let item = nt_types::wide(item);
    insert(h, u32::MAX, flags | MF_BYPOSITION, id, item, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn InsertMenuW(h: SPtr, at: u32, flags: u32, id: Ptr, item: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let id = nt_types::wide(id);
    let item = nt_types::wide(item);
    insert(h, at, flags, id, item, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn InsertMenuA(h: SPtr, at: u32, flags: u32, id: Ptr, item: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let id = nt_types::wide(id);
    let item = nt_types::wide(item);
    insert(h, at, flags, id, item, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn ModifyMenuW(h: SPtr, at: u32, flags: u32, id: Ptr, item: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let id = nt_types::wide(id);
    let item = nt_types::wide(item);
    modify(h, at, flags, id, item, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn ModifyMenuA(h: SPtr, at: u32, flags: u32, id: Ptr, item: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let id = nt_types::wide(id);
    let item = nt_types::wide(item);
    modify(h, at, flags, id, item, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn InsertMenuItemW(h: SPtr, at: u32, by_position: u32, mii: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let mii = nt_types::wide(mii);
    menu(m::INSERT, &[h, u64::from(at), u64::from(by_position != 0), mii]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetMenuItemInfoW(h: SPtr, at: u32, by_position: u32, mii: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let mii = nt_types::wide(mii);
    menu(m::SET_ITEM, &[h, u64::from(at), u64::from(by_position != 0), mii, 0]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenuItemInfoW(h: SPtr, at: u32, by_position: u32, mii: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let mii = nt_types::wide(mii);
    menu(m::GET_ITEM, &[h, u64::from(at), u64::from(by_position != 0), mii]) as u32
}

// ------------------------------------------------------------ the ANSI MENUITEMINFO (D1201)

/// The type bits of an item whose dwTypeData is no string.
const NO_STRING: u32 = MF_BITMAP | MF_OWNERDRAW | MF_SEPARATOR;

/// The caller's MENUITEMINFOA (laid out as the W one is) in a local, and its
/// size: whole, or without hbmpItem. `None` for another cbSize or a NULL
/// pointer, which the host refuses as it does the W functions'.
fn item_record(mii: u64) -> Option<(MenuItemInfoW, u64)> {
    if mii == 0 {
        return None;
    }
    let size = field!(GuestPtr::<MenuItemInfoW>::new(mii), MenuItemInfoW.cb_size).read() as usize;
    if size != size_of::<MenuItemInfoW>() && size != core::mem::offset_of!(MenuItemInfoW, bmp_item) {
        return None;
    }
    let mut m = MenuItemInfoW::default();
    ptr::copy(ptr::addr_of(&mut m), mii, size as u64);
    Some((m, size as u64))
}

/// `selector` with the caller's MENUITEMINFOA, its string in UTF-16.
fn give_item_a(selector: u64, h: u64, at: u32, by_position: u32, mii: u64) -> u32 {
    let send = |record: u64| menu(selector, &[h, u64::from(at), u64::from(by_position != 0), record, 0]) as u32;
    let Some((mut m, _)) = item_record(mii) else { return send(mii) };
    let string = m.mask & MIIM_STRING != 0 || (m.mask & MIIM_TYPE != 0 && m.kind & NO_STRING == 0);
    let mut text = None;
    if string && m.type_data != 0 {
        let Some(b) = proc::a_to_w(nt_types::wide(m.type_data)) else {
            ptr::set_last_error(8);
            return 0;
        };
        m.type_data = nt_types::narrow(b.addr());
        text = Some(b);
    }
    let r = send(ptr::addr_of(&mut m));
    drop(text);
    r
}

#[unsafe(no_mangle)]
pub extern "system" fn InsertMenuItemA(h: SPtr, at: u32, by_position: u32, mii: Ptr) -> u32 {
    give_item_a(m::INSERT, nt_types::wide_s(h), at, by_position, nt_types::wide(mii))
}

#[unsafe(no_mangle)]
pub extern "system" fn SetMenuItemInfoA(h: SPtr, at: u32, by_position: u32, mii: Ptr) -> u32 {
    give_item_a(m::SET_ITEM, nt_types::wide_s(h), at, by_position, nt_types::wide(mii))
}

/// `BOOL GetMenuItemInfoA(HMENU, UINT, BOOL, LPMENUITEMINFOA)`: the W
/// function's rules in bytes of the ANSI code page: at most cch - 1 of them
/// and a NUL go to dwTypeData, and cch becomes the string's length, all of
/// it when dwTypeData is NULL (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetMenuItemInfoA(h: SPtr, at: u32, by_position: u32, mii: Ptr) -> u32 {
    let (h, mii) = (nt_types::wide_s(h), nt_types::wide(mii));
    let get = |record: u64| menu(m::GET_ITEM, &[h, u64::from(at), u64::from(by_position != 0), record]) as u32;
    let Some((mut m, size)) = item_record(mii) else { return get(mii) };
    let (buffer, cch) = (nt_types::wide(m.type_data), m.cch);
    if m.mask & (MIIM_STRING | MIIM_TYPE) == 0 {
        return get(mii);
    }
    // The length first; a bitmap item's handle comes in dwTypeData.
    m.type_data = 0;
    let record = GuestPtr::of(&mut m);
    if get(record.addr()) == 0 {
        return 0;
    }
    let bitmap = field!(record, MenuItemInfoW.mask).read() & MIIM_TYPE != 0
        && field!(record, MenuItemInfoW.kind).read() & MF_BITMAP != 0;
    if !bitmap {
        let units = field!(record, MenuItemInfoW.cch).read();
        let Some(text) = proc::buf(2 * (u64::from(units) + 1)) else {
            ptr::set_last_error(8);
            return 0;
        };
        field!(record, MenuItemInfoW.type_data).write(nt_types::narrow(text.addr()));
        field!(record, MenuItemInfoW.cch).write(units + 1);
        if get(record.addr()) == 0 {
            return 0;
        }
        let Some(bytes) = proc::w_to_a(text.addr()) else {
            ptr::set_last_error(8);
            return 0;
        };
        field!(record, MenuItemInfoW.type_data).write(nt_types::narrow(buffer));
        field!(record, MenuItemInfoW.cch).write(copy_out(&bytes, buffer, cch));
    }
    ptr::copy(mii, record.addr(), size);
    1
}

/// The NUL-terminated bytes of `text` to `buffer` of `cap` bytes: as many
/// as fit before the NUL, whose number is the value; the whole length, with
/// nothing written, for a NULL buffer.
fn copy_out(text: &HeapBlock, buffer: u64, cap: u32) -> u32 {
    let n = ptr::strlen(text.addr()) as u32;
    if buffer == 0 {
        return n;
    }
    let n = n.min(cap.saturating_sub(1));
    if cap != 0 {
        ptr::copy(buffer, text.addr(), u64::from(n));
        GuestPtr::<u8>::new(buffer).add(n as usize).write(0);
    }
    n
}

/// `int GetMenuStringA(HMENU, UINT, LPSTR, int, UINT)`: GetMenuStringW's
/// string in the ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn GetMenuStringA(h: SPtr, id: u32, buffer: Ptr, max: i32, flags: u32) -> i32 {
    let units = GetMenuStringW(h, id, 0, 0, flags).max(0);
    let Some(w) = proc::buf(2 * (units as u64 + 1)) else { return 0 };
    GetMenuStringW(h, id, nt_types::narrow(w.addr()), units + 1, flags);
    let Some(a) = proc::w_to_a(w.addr()) else { return 0 };
    copy_out(&a, nt_types::wide(buffer), max.max(0) as u32) as i32
}

/// `LONG GetMenuCheckMarkDimensions(void)`: the width of the default check
/// mark bitmap in the low word and its height in the high one, which are
/// SM_CXMENUCHECK and SM_CYMENUCHECK (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetMenuCheckMarkDimensions() -> i32 {
    let size = |index: i32| crate::old::geometry::GetSystemMetrics(index) & 0xFFFF;
    size(71) | size(72) << 16
}

#[unsafe(no_mangle)]
pub extern "system" fn DeleteMenu(h: SPtr, at: u32, flags: u32) -> u32 {
    let h = nt_types::wide_s(h);
    menu(m::DELETE, &[h, u64::from(at), u64::from(flags & MF_BYPOSITION != 0), 1]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn RemoveMenu(h: SPtr, at: u32, flags: u32) -> u32 {
    let h = nt_types::wide_s(h);
    menu(m::DELETE, &[h, u64::from(at), u64::from(flags & MF_BYPOSITION != 0), 0]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn CheckMenuItem(h: SPtr, id: u32, flags: u32) -> u32 {
    let h = nt_types::wide_s(h);
    menu_or_minus(m::CHECK, &[h, u64::from(id), u64::from(flags & MF_BYPOSITION != 0), u64::from(flags & 8 != 0)])
        as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn CheckMenuRadioItem(h: SPtr, first: u32, last: u32, check: u32, flags: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let by = u64::from(flags & MF_BYPOSITION != 0);
    menu(m::RADIO, &[h, u64::from(first), u64::from(last), u64::from(check), by]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn EnableMenuItem(h: SPtr, id: u32, flags: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let by = u64::from(flags & MF_BYPOSITION != 0);
    menu_or_minus(m::ENABLE, &[h, u64::from(id), by, u64::from(flags & 3)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenuItemCount(h: SPtr) -> i32 {
    let h = nt_types::wide_s(h);
    menu_or_minus(m::COUNT, &[h]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenuItemID(h: SPtr, pos: i32) -> u32 {
    let h = nt_types::wide_s(h);
    menu_or_minus(m::ITEM_ID, &[h, pos as u32 as u64]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenuState(h: SPtr, id: u32, flags: u32) -> u32 {
    let h = nt_types::wide_s(h);
    menu_or_minus(m::STATE, &[h, u64::from(id), u64::from(flags & MF_BYPOSITION != 0)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenuStringW(h: SPtr, id: u32, buffer: Ptr, max: i32, flags: u32) -> i32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    let by = u64::from(flags & MF_BYPOSITION != 0);
    menu(m::STRING, &[h, u64::from(id), by, buffer, max.max(0) as u64]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetSubMenu(h: SPtr, pos: i32) -> u64 {
    let h = nt_types::wide_s(h);
    menu(m::SUBMENU, &[h, pos as u32 as u64])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenuDefaultItem(h: SPtr, by_position: u32, flags: u32) -> u32 {
    let h = nt_types::wide_s(h);
    menu_or_minus(m::DEFAULT_GET, &[h, u64::from(by_position != 0), u64::from(flags)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetMenuDefaultItem(h: SPtr, item: u32, by_position: u32) -> u32 {
    let h = nt_types::wide_s(h);
    menu(m::DEFAULT_SET, &[h, u64::from(item), u64::from(by_position != 0)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetMenuItemBitmaps(h: SPtr, at: u32, flags: u32, unchecked: SPtr, checked: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    let unchecked = nt_types::wide_s(unchecked);
    let checked = nt_types::wide_s(checked);
    let by = u64::from(flags & MF_BYPOSITION != 0);
    menu(m::BITMAPS, &[h, u64::from(at), by, checked, unchecked]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenuInfo(h: SPtr, info: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    menu(m::INFO_GET, &[h, info]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetMenuInfo(h: SPtr, info: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    menu(m::INFO_SET, &[h, info]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenu(hwnd: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    menu(m::GET_MENU, &[hwnd])
}

/// SetMenu: the frame is recomputed, which WM_NCCALCSIZE takes the bar's
/// band from; it ends with no error (run r3 menu-setmenu 1 0).
#[unsafe(no_mangle)]
pub extern "system" fn SetMenu(hwnd: SPtr, h: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let h = nt_types::wide_s(h);
    if menu(m::SET_MENU, &[hwnd, h]) == 0 {
        return 0;
    }
    crate::old::geometry::SetWindowPos(nt_types::narrow(hwnd), 0, 0, 0, 0, 0, FRAME_CHANGED);
    ptr::set_last_error(0);
    1
}

/// DrawMenuBar: the frame is recomputed and repainted (run r3
/// menu-drawmenubar-trace `posing:0x37`).
#[unsafe(no_mangle)]
pub extern "system" fn DrawMenuBar(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let (bar, e) = call_e(op::MENU, &[m::HAS_BAR, hwnd]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    if bar != 0 {
        crate::old::geometry::SetWindowPos(nt_types::narrow(hwnd), 0, 0, 0, 0, 0, FRAME_CHANGED);
    }
    ptr::set_last_error(0);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn GetSystemMenu(hwnd: SPtr, revert: u32) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    menu(m::SYSTEM, &[hwnd, u64::from(revert != 0)])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMenuBarInfo(hwnd: SPtr, object: i32, item: i32, info: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let info = nt_types::wide(info);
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
    let n = wide.as_ref().map_or(name, |b| b.addr());
    let res = k::FindResourceW(module, n, RT_MENU);
    if res == 0 {
        return 0;
    }
    let size = k::SizeofResource(module, res);
    let bits = k::LockResource(k::LoadResource(module, res));
    menu(m::LOAD, &[bits, u64::from(size)])
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadMenuW(module: Ptr, name: Ptr) -> u64 {
    let module = nt_types::wide(module);
    let name = nt_types::wide(name);
    load_menu(module, name, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadMenuA(module: Ptr, name: Ptr) -> u64 {
    let module = nt_types::wide(module);
    let name = nt_types::wide(name);
    load_menu(module, name, true)
}

/// `HMENU LoadMenuIndirectW(const MENUTEMPLATE *)`: a template in memory, the
/// extended form or not (D1314). Nothing gives its size: the host reads as far
/// as the item that ends the menu.
#[unsafe(no_mangle)]
pub extern "system" fn LoadMenuIndirectW(template: Ptr) -> u64 {
    let template = nt_types::wide(template);
    if template == 0 {
        ptr::set_last_error(87);
        return 0;
    }
    menu(m::LOAD, &[template, 0, 1])
}

/// LoadMenuIndirectA: the strings of a template are always Unicode (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LoadMenuIndirectA(template: Ptr) -> u64 {
    LoadMenuIndirectW(template)
}

const MIM_HELPID: u32 = 4;

/// `DWORD GetMenuContextHelpId(HMENU)`: the menu's help identifier, 0 without
/// one.
#[unsafe(no_mangle)]
pub extern "system" fn GetMenuContextHelpId(h: SPtr) -> u32 {
    let mut i = MenuInfo { cb_size: size_of::<MenuInfo>() as u32, mask: MIM_HELPID, ..MenuInfo::default() };
    let i = GuestPtr::of(&mut i);
    if GetMenuInfo(h, nt_types::narrow(i.addr())) == 0 {
        return 0;
    }
    field!(i, MenuInfo.context_help_id).read()
}

/// `BOOL SetMenuContextHelpId(HMENU, DWORD)`: one identifier for the whole
/// menu (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SetMenuContextHelpId(h: SPtr, id: u32) -> u32 {
    let mut i = MenuInfo {
        cb_size: size_of::<MenuInfo>() as u32,
        mask: MIM_HELPID,
        context_help_id: id,
        ..MenuInfo::default()
    };
    SetMenuInfo(h, nt_types::narrow(ptr::addr_of(&mut i)))
}

/// `BOOL HiliteMenuItem(HWND hWnd, HMENU hMenu, UINT uIDHiliteItem, UINT
/// uHilite)`: the item's highlight put on (MF_HILITE) or off, and the bar
/// drawn again if the menu is the window's. TRUE for an item that is not there
/// too, although Learn has it say whether the item is highlighted (native run
/// r2, D1419).
#[unsafe(no_mangle)]
pub extern "system" fn HiliteMenuItem(hwnd: SPtr, h: SPtr, id: u32, flags: u32) -> u32 {
    const MF_HILITE: u32 = 0x80;
    let by_position = u32::from(flags & MF_BYPOSITION != 0);
    let mut i =
        MenuItemInfoW { cb_size: size_of::<MenuItemInfoW>() as u32, mask: MIIM_STATE, ..MenuItemInfoW::default() };
    let i = GuestPtr::of(&mut i);
    if GetMenuItemInfoW(h, id, by_position, nt_types::narrow(i.addr())) == 0 {
        return IsMenu(h);
    }
    let state = field!(i, MenuItemInfoW.state);
    state.write((state.read() & !MF_HILITE) | (flags & MF_HILITE));
    if SetMenuItemInfoW(h, id, by_position, nt_types::narrow(i.addr())) == 0 {
        return 0;
    }
    let hwnd = nt_types::wide_s(hwnd);
    if hwnd != 0 && call_e(op::MENU, &[m::GET_MENU, hwnd]).0 == nt_types::wide_s(h) {
        paint_bar(hwnd);
    }
    1
}

/// ChangeMenu, which AppendMenu, InsertMenu, ModifyMenu, DeleteMenu and
/// RemoveMenu replaced (`winuser.h`): `flags` names the one with MF_APPEND,
/// MF_CHANGE, MF_DELETE or MF_REMOVE, none of them being MF_INSERT, `cmd` the
/// item there is and `new` the identifier of the one made (inferred from the
/// parameters' names and the flags' values).
fn change(h: SPtr, cmd: u32, item: Ptr, new: u32, flags: u32, ansi: bool) -> u32 {
    const MF_CHANGE: u32 = 0x80;
    const MF_APPEND: u32 = 0x100;
    const MF_DELETE: u32 = 0x200;
    const MF_REMOVE: u32 = 0x1000;
    let (menu, item) = (nt_types::wide_s(h), nt_types::wide(item));
    // A submenu's handle comes in 32 bits. In a 64-bit process it has the
    // letters of its table above bit 48 (nt-layer `marks.rs`), as `h` has.
    let high = if flags & MF_POPUP != 0 { menu >> 48 << 48 } else { 0 };
    let id = high | u64::from(new);
    if flags & MF_APPEND != 0 {
        insert(menu, u32::MAX, (flags & !MF_APPEND) | MF_BYPOSITION, id, item, ansi)
    } else if flags & MF_DELETE != 0 {
        DeleteMenu(h, cmd, flags & !MF_DELETE)
    } else if flags & MF_CHANGE != 0 {
        modify(menu, cmd, flags & !MF_CHANGE, id, item, ansi)
    } else if flags & MF_REMOVE != 0 {
        RemoveMenu(h, cmd, flags & !MF_REMOVE)
    } else {
        insert(menu, cmd, flags, id, item, ansi)
    }
}

/// `BOOL ChangeMenuW(HMENU hMenu, UINT cmd, LPCWSTR lpszNewItem, UINT
/// cmdInsert, UINT flags)`.
#[unsafe(no_mangle)]
pub extern "system" fn ChangeMenuW(h: SPtr, cmd: u32, item: Ptr, new: u32, flags: u32) -> u32 {
    change(h, cmd, item, new, flags, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn ChangeMenuA(h: SPtr, cmd: u32, item: Ptr, new: u32, flags: u32) -> u32 {
    change(h, cmd, item, new, flags, true)
}

/// DefWindowProc's WM_NCPAINT: a top-level window's menu bar through its
/// window DC (D370); nothing else of the frame is minwine's to draw (D366).
pub(crate) fn paint_bar(hwnd: u64) {
    if call_e(op::MENU, &[m::HAS_BAR, hwnd]).0 == 0 {
        return;
    }
    let hdc = crate::old::GetWindowDC(nt_types::narrow(hwnd));
    if hdc == 0 {
        return;
    }
    let (_, _) = call_e(op::MENU, &[m::DRAW_BAR, hwnd, hdc]);
    crate::old::ReleaseDC(nt_types::narrow(hwnd), nt_types::narrow(hdc));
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
    let procedure = menu_window_proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    let mut wc = WndClassExW {
        cb_size: size_of::<WndClassExW>() as u32,
        style: MENU_CLASS_STYLE,
        wnd_proc: nt_types::narrow(procedure as usize as u64),
        wnd_extra: 24,
        instance: nt_types::narrow(instance),
        background: 5,
        class_name: nt_types::narrow(MENU_CLASS.as_ptr() as u64),
        ..WndClassExW::default()
    };
    // 2: a system class (op::REGISTER), Unicode.
    let _ = call_e(op::REGISTER, &[ptr::addr_of(&mut wc), 2]);
    crate::old::controls::register(instance);
}

/// Paint menu window `hwnd` whole (its frame is its own, D386).
fn paint_popup(hwnd: u64) {
    let menu = crate::old::GetWindowLongPtrW(hwnd, EXTRA_MENU);
    let selected = crate::old::GetWindowLongPtrW(hwnd, EXTRA_SELECTED);
    let hdc = crate::old::GetWindowDC(nt_types::narrow(hwnd));
    if hdc != 0 {
        let _ = call_e(op::MENU, &[m::DRAW_POPUP, hwnd, hdc, menu, selected]);
        crate::old::ReleaseDC(nt_types::narrow(hwnd), nt_types::narrow(hdc));
    }
}

/// The `#32768` window procedure: it paints the menu; a close request
/// (the compositor's `popup_done`) ends the menu.
pub extern "system" fn menu_window_proc(hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    match message {
        WM_NCPAINT => {
            paint_popup(hwnd);
            0
        }
        WM_PAINT => {
            let mut ps = [0u8; 72];
            if crate::old::BeginPaint(nt_types::narrow(hwnd), nt_types::narrow(ptr::addr_of(&mut ps))) != 0 {
                paint_popup(hwnd);
                crate::old::EndPaint(nt_types::narrow(hwnd), nt_types::narrow(ptr::addr_of(&mut ps)));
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
        _ => crate::old::DefWindowProcW(
            nt_types::narrow(hwnd),
            message,
            nt_types::narrow(wparam),
            nt_types::narrow(lparam),
        ),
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
    GetMenuState(nt_types::narrow(menu), i as u32, MF_BYPOSITION)
}

/// WM_MENUSELECT for item `i`: its id (its position for a submenu) and
/// its flags with MF_HILITE (run r3 `menusel:201,0x80`, `202,0x81`), with
/// `extra` flags: MF_SYSMENU for the system menu's items (Task 27 r3
/// `menuselect:0xf120,0x2083,sys`), MF_MOUSESELECT for the pointer's (D446).
fn menu_select_ex(owner: u64, menu: u64, i: i32, extra: u32) {
    let st = state_of(menu, i);
    let popup = st & MF_POPUP != 0;
    let id = if popup { i as u32 } else { GetMenuItemID(nt_types::narrow(menu), i) };
    let flags = if popup { (st & 0xFF) | MF_POPUP } else { st & 0xFFFF } | MF_HILITE | extra;
    let wp = u64::from(id & 0xFFFF) | (u64::from(flags & 0xFFFF) << 16);
    crate::old::SendMessageW(nt_types::narrow(owner), WM_MENUSELECT, nt_types::narrow(wp), nt_types::narrow(menu));
}

/// The next selectable item from `from` in direction `step` (separators
/// skipped; disabled items can be selected, run r3
/// menu-track-returncmd-down2-enter).
fn next_item(menu: u64, from: i32, step: i32) -> i32 {
    let n = GetMenuItemCount(nt_types::narrow(menu));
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

/// The work area of the monitor holding screen point (`x`, `y`): left,
/// top, right, bottom.
fn work_area(x: i32, y: i32) -> Option<(i32, i32, i32, i32)> {
    let pt = u64::from(x as u32) | (u64::from(y as u32) << 32);
    let mon = crate::old::geometry::MonitorFromPoint(pt, 2);
    let mut mi = MonitorInfo { cb_size: size_of::<MonitorInfo>() as u32, ..MonitorInfo::default() };
    if mon == 0
        || crate::old::geometry::GetMonitorInfoW(nt_types::narrow(mon), nt_types::narrow(ptr::addr_of(&mut mi))) == 0
    {
        return None;
    }
    let w = mi.work;
    Some((w.left, w.top, w.right, w.bottom))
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
    if let Some((l, t, r, b)) = work_area(x, y) {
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

/// The size of `menu`'s window: width and height.
fn popup_size(menu: u64, owner: u64) -> (i32, i32) {
    let size = call_e(op::MENU, &[m::POPUP_SIZE, menu, owner]).0;
    ((size >> 32) as i32, size as u32 as i32)
}

/// A `#32768` window for `menu` at (`x`, `y`) by the TPM_* `flags`,
/// shown without the activation; 0 when it could not be made.
fn open_window(menu: u64, owner: u64, x: i32, y: i32, flags: u32, made: impl FnOnce()) -> u64 {
    let (w, h) = popup_size(menu, owner);
    let (px, py) = place(x, y, w, h, flags);
    make_window(menu, px, py, w, h, made)
}

/// A shown `#32768` window for `menu` at (`px`, `py`), `w` by `h`.
/// `made` is called before it is shown, and without a window too.
fn make_window(menu: u64, px: i32, py: i32, w: i32, h: i32, made: impl FnOnce()) -> u64 {
    let window = crate::old::CreateWindowExW(
        MENU_EX_STYLE,
        nt_types::narrow(MENU_CLASS.as_ptr() as u64),
        0,
        MENU_STYLE,
        px,
        py,
        w,
        h,
        0,
        0,
        0,
        0,
    );
    made();
    if window != 0 {
        crate::old::SetWindowLongPtrW(window, EXTRA_MENU, menu);
        crate::old::SetWindowLongPtrW(window, EXTRA_SELECTED, u64::MAX);
        shown_add(window, menu);
        // SW_SHOWNA: shown without taking the activation.
        crate::old::ShowWindow(nt_types::narrow(window), 8);
    }
    window
}

/// A popup's WinEvent (D1316).
fn popup_event(event: u32, window: u64) {
    if window != 0 {
        crate::old::winevents::raise(event, window, we::objid::CLIENT);
    }
}

/// Destroy a menu window made by [`make_window`].
fn drop_window(window: u64) {
    if window != 0 {
        shown_remove(window);
        crate::old::DestroyWindow(nt_types::narrow(window));
    }
}

/// A cascade's window (D446): beside item rectangle `item` (screen) of
/// the popup window `parent`, its first row level with the item, on the
/// parent's left when the work area ends on the right.
fn open_cascade(menu: u64, owner: u64, parent: u64, item: [i32; 4]) -> u64 {
    let (w, h) = popup_size(menu, owner);
    let mut pr = [0i32; 4];
    crate::old::geometry::GetWindowRect(nt_types::narrow(parent), nt_types::narrow(ptr::addr_of(&mut pr)));
    // The frame is as thick on the top as on the left.
    let frame = item[0] - pr[0];
    let (mut px, mut py) = (pr[2], item[1] - frame);
    if let Some((l, t, r, b)) = work_area(item[2], item[1]) {
        if px + w > r {
            px = (pr[0] - w).max(l);
        }
        if py + h > b {
            py = b - h;
        }
        py = py.max(t);
    }
    make_window(menu, px, py, w, h, || ())
}

/// Show item `i` of menu window `window` highlighted.
fn show_selected(window: u64, i: i32) {
    if window != 0 {
        crate::old::SetWindowLongPtrW(window, EXTRA_SELECTED, i as i64 as u64);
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

// ------------------------------------------------------------ the menus shown (GetMenuItemRect, D446)

/// The menu windows shown in the process: window, menu.
const SHOWN_SLOTS: usize = 32;
static SHOWN: [(AtomicU64, AtomicU64); SHOWN_SLOTS] = [const { (AtomicU64::new(0), AtomicU64::new(0)) }; SHOWN_SLOTS];

fn shown_add(window: u64, menu: u64) {
    for (w, m) in &SHOWN {
        if w.compare_exchange(0, window, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            m.store(menu, Ordering::Release);
            return;
        }
    }
}

fn shown_remove(window: u64) {
    for (w, m) in &SHOWN {
        if w.load(Ordering::Acquire) == window {
            m.store(0, Ordering::Release);
            w.store(0, Ordering::Release);
        }
    }
}

/// The menu window showing `menu`, 0 for none.
fn window_showing(menu: u64) -> u64 {
    SHOWN
        .iter()
        .map(|(w, m)| (w.load(Ordering::Acquire), m.load(Ordering::Acquire)))
        .find(|&(w, m)| w != 0 && m == menu && crate::old::state::IsWindow(nt_types::narrow(w)) != 0)
        .map_or(0, |(w, _)| w)
}

/// POPUP_ITEM_AT or BAR_ITEM_AT with `args`: the item, -1 for none or a
/// failed call.
fn item_at(args: &[u64]) -> i32 {
    match call_e(op::MENU, args) {
        (v, 0) => v as i32,
        _ => -1,
    }
}

/// GetMenuItemRect (D446): item `item`'s screen rectangle, on window
/// `hwnd`'s menu bar when `menu` is it, else in the menu window showing
/// popup menu `menu`; FALSE when it is not shown.
#[unsafe(no_mangle)]
pub extern "system" fn GetMenuItemRect(hwnd: SPtr, menu: SPtr, item: u32, rect: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let menu = nt_types::wide_s(menu);
    let rect = nt_types::wide(rect);
    if rect == 0 {
        return 0;
    }
    if hwnd != 0 && GetMenu(nt_types::narrow(hwnd)) == menu {
        let mut info = MenuBarInfo { cb_size: size_of::<MenuBarInfo>() as u32, ..MenuBarInfo::default() };
        if GetMenuBarInfo(
            nt_types::narrow(hwnd),
            OBJID_MENU,
            item as i32 + 1,
            nt_types::narrow(ptr::addr_of(&mut info)),
        ) == 0
        {
            return 0;
        }
        GuestPtr::<Rect>::new(rect).write(info.bar);
        return 1;
    }
    let window = window_showing(menu);
    if window == 0 {
        return 0;
    }
    call(op::MENU, &[m::ITEM_RECT, window, menu, u64::from(item), rect]) as u32
}

/// MenuItemFromPoint (D446): the item at screen point `pt` (a POINT by
/// value), on window `hwnd`'s menu bar when `menu` is it, else in the menu
/// window showing popup menu `menu`; -1 for none.
#[unsafe(no_mangle)]
pub extern "system" fn MenuItemFromPoint(hwnd: SPtr, menu: SPtr, pt: u64) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    let menu = nt_types::wide_s(menu);
    let (x, y) = (pt as u32 as i32, (pt >> 32) as u32 as i32);
    let (x, y) = (x as i64 as u64, y as i64 as u64);
    if hwnd != 0 && GetMenu(nt_types::narrow(hwnd)) == menu {
        return item_at(&[m::BAR_ITEM_AT, hwnd, x, y]);
    }
    match window_showing(menu) {
        0 => -1,
        w => item_at(&[m::POPUP_ITEM_AT, w, menu, x, y]),
    }
}

// ------------------------------------------------------------ the popups a loop shows (D446)

/// MF_MOUSESELECT: WM_MENUSELECT for a selection the pointer made (r4
/// `menusel:0x64,0x8080,file`).
const MF_MOUSESELECT: u32 = 0x8000;
const TPM_RIGHTBUTTON: u32 = 0x2;
/// SPI_GETMENUSHOWDELAY (r4 `menu-show-delay 400`): minwine has no setting
/// for it, so the default.
const SHOW_DELAY: u32 = 400;
/// How deep cascades go.
const MAX_DEPTH: usize = 8;
const SM_CXDOUBLECLK: i32 = 36;
const SM_CYDOUBLECLK: i32 = 37;

/// WM_MENUSELECT for item `i` of `menu` with `extra` flags; a separator is
/// id 0 with MF_SEPARATOR, grayed and disabled and no MF_HILITE (r4
/// `menusel:0x0,0x8803,file`).
fn item_select(owner: u64, menu: u64, i: i32, extra: u32) {
    if state_of(menu, i) & MF_SEPARATOR != 0 {
        let flags = MF_SEPARATOR | MF_GRAYED_DISABLED | extra;
        crate::old::SendMessageW(
            nt_types::narrow(owner),
            WM_MENUSELECT,
            nt_types::narrow(u64::from(flags & 0xFFFF) << 16),
            nt_types::narrow(menu),
        );
    } else {
        menu_select_ex(owner, menu, i, extra);
    }
}

/// A pointer message as a menu loop reads it (D446): a move, or a button
/// (Windows' order) going down or up; the non-client forms count as the
/// client ones. `None` for another message.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pointer {
    Move,
    Down(u8),
    Up(u8),
    Wheel,
}

fn pointer_of(message: u32, wparam: u64) -> Option<Pointer> {
    let m = match message {
        0x200..=0x20E => message,
        0xA0..=0xAD => message - 0xA0 + 0x200,
        _ => return None,
    };
    let x = if (wparam >> 16) & 0xFFFF == 2 { 4 } else { 3 };
    Some(match m {
        0x200 => Pointer::Move,
        0x201 | 0x203 => Pointer::Down(0),
        0x202 => Pointer::Up(0),
        0x204 | 0x206 => Pointer::Down(1),
        0x205 => Pointer::Up(1),
        0x207 | 0x209 => Pointer::Down(2),
        0x208 => Pointer::Up(2),
        0x20B | 0x20D => Pointer::Down(x),
        0x20C => Pointer::Up(x),
        _ => Pointer::Wheel,
    })
}

/// MSG.pt: the message's screen point.
fn msg_point(msg: GuestPtr<Msg>) -> (i32, i32) {
    let pt = field!(msg, Msg.pt).read();
    (pt.x, pt.y)
}

fn msg_time(msg: GuestPtr<Msg>) -> u32 {
    field!(msg, Msg.time).read()
}

fn screen_rect(window: u64) -> [i32; 4] {
    let mut r = [0i32; 4];
    crate::old::geometry::GetWindowRect(nt_types::narrow(window), nt_types::narrow(ptr::addr_of(&mut r)));
    r
}

fn inside(r: [i32; 4], x: i32, y: i32) -> bool {
    x >= r[0] && x < r[2] && y >= r[1] && y < r[3]
}

/// An open popup: its menu, window, selected item, and whether it is the
/// system menu.
#[derive(Clone, Copy)]
struct Open {
    menu: u64,
    window: u64,
    selected: i32,
    system: bool,
}

const CLOSED: Open = Open { menu: 0, window: 0, selected: -1, system: false };

/// The popups a menu loop shows, the first at the bottom, a cascade above
/// its parent (D446).
struct Levels {
    owner: u64,
    /// WM_INITMENUPOPUP and WM_UNINITMENUPOPUP are sent (not TPM_NONOTIFY).
    notify: bool,
    open: [Open; MAX_DEPTH],
    n: usize,
    /// A submenu item the pointer rests on: its level, position, and the
    /// tick its cascade opens at.
    due: Option<(usize, i32, u32)>,
}

impl Levels {
    fn new(owner: u64, notify: bool) -> Levels {
        Levels { owner, notify, open: [CLOSED; MAX_DEPTH], n: 0, due: None }
    }

    fn deepest(&self) -> Option<usize> {
        self.n.checked_sub(1)
    }

    /// Select item `i` of level `d`, telling the owner: the pointer's
    /// selection with MF_MOUSESELECT, the keyboard's without (r4).
    fn select(&mut self, d: usize, i: i32, mouse: bool) {
        let o = &mut self.open[d];
        o.selected = i;
        show_selected(o.window, i);
        if i >= 0 {
            let extra = if o.system { MF_SYSMENU } else { 0 } | if mouse { MF_MOUSESELECT } else { 0 };
            item_select(self.owner, o.menu, i, extra);
        }
    }

    /// Level `d` without a selection, telling no one.
    fn clear(&mut self, d: usize) {
        self.open[d].selected = -1;
        show_selected(self.open[d].window, -1);
    }

    /// Close the deepest popup (WM_UNINITMENUPOPUP).
    fn close_deepest(&mut self) {
        let Some(d) = self.deepest() else { return };
        let o = self.open[d];
        self.n = d;
        self.due = None;
        if self.notify {
            let lp = if o.system { u64::from(MF_SYSMENU) << 16 } else { 0 };
            crate::old::SendMessageW(
                nt_types::narrow(self.owner),
                WM_UNINITMENUPOPUP,
                nt_types::narrow(o.menu),
                nt_types::narrow(lp),
            );
        }
        popup_event(we::event::MENU_POPUP_END, o.window);
        drop_window(o.window);
    }

    /// Close popups, deepest first, until `keep` are left.
    fn close_to(&mut self, keep: usize) {
        while self.n > keep {
            self.close_deepest();
        }
    }

    /// Escape or Left in a cascade: the deepest closes and its parent item
    /// is selected again with the keyboard's flags (r4 `uninitpopup:recent
    /// menusel:0x3,0x90,file`).
    fn back(&mut self) {
        self.close_deepest();
        if let Some(d) = self.deepest() {
            let i = self.open[d].selected;
            if i >= 0 {
                self.select(d, i, false);
            }
        }
    }

    /// Open the cascade of item `i` of level `d`: WM_INITMENUPOPUP(submenu,
    /// position, 0) (r4 `initpopup:recent,3,0`), with no item selected, or
    /// the first when the keyboard opened it. False when the item opens
    /// nothing (not a submenu, grayed, or too deep).
    fn cascade(&mut self, d: usize, i: i32, first: bool) -> bool {
        let parent = self.open[d];
        let sub = GetSubMenu(nt_types::narrow(parent.menu), i);
        if sub == 0 || state_of(parent.menu, i) & MF_GRAYED_DISABLED != 0 || d + 1 >= MAX_DEPTH {
            return false;
        }
        self.close_to(d + 1);
        self.due = None;
        if self.notify {
            crate::old::SendMessageW(
                nt_types::narrow(self.owner),
                WM_INITMENUPOPUP,
                nt_types::narrow(sub),
                nt_types::narrow(u64::from(i as u32 & 0xFFFF)),
            );
        }
        let mut r = [0i32; 4];
        let _ = call_e(op::MENU, &[m::ITEM_RECT, parent.window, parent.menu, i as u64, ptr::addr_of(&mut r)]);
        let window = open_cascade(sub, self.owner, parent.window, r);
        popup_event(we::event::MENU_POPUP_START, window);
        self.open[d + 1] = Open { menu: sub, window, selected: -1, system: parent.system };
        self.n = d + 2;
        if first {
            let f = next_item(sub, -1, 1);
            if f >= 0 {
                self.select(d + 1, f, false);
            }
        }
        true
    }

    /// The level and item at screen point (`x`, `y`), the deepest popup
    /// first; the item is -1 on a popup's frame. `None` off every popup.
    fn hit(&self, x: i32, y: i32) -> Option<(usize, i32)> {
        (0..self.n).rev().find_map(|d| {
            let o = self.open[d];
            if o.window == 0 || !inside(screen_rect(o.window), x, y) {
                return None;
            }
            let at = [m::POPUP_ITEM_AT, o.window, o.menu, x as i64 as u64, y as i64 as u64];
            Some((d, item_at(&at)))
        })
    }

    /// The pointer over item `i` of level `d` at tick `now` (r4 `mm-*`,
    /// `pmm-*`): it is selected with MF_MOUSESELECT, closing the cascades
    /// of another item; a submenu item's cascade is due after the show
    /// delay.
    fn hover(&mut self, d: usize, i: i32, now: u32) {
        if i < 0 {
            return;
        }
        let o = self.open[d];
        if o.selected == i {
            // Back on the item whose cascade is open: the cascade's own
            // selection goes.
            if self.n > d + 1 && (self.n > d + 2 || self.open[d + 1].selected >= 0) {
                self.close_to(d + 2);
                self.clear(d + 1);
                self.select(d, i, true);
            }
            return;
        }
        if self.n > d + 1 {
            self.close_to(d + 1);
            // The item that had the cascade is selected again first, as on
            // the bar (r4 `uninitpopup:file menusel:0x0,0x8090,bar`).
            if o.selected >= 0 {
                self.select(d, o.selected, true);
            }
        }
        self.select(d, i, true);
        let st = state_of(o.menu, i);
        self.due = (st & MF_POPUP != 0 && st & MF_GRAYED_DISABLED == 0).then(|| (d, i, now.wrapping_add(SHOW_DELAY)));
    }

    /// A press over item `i` of level `d`: a submenu item opens its cascade
    /// at once (r4 `mm-click-file-click-recent`, `pmm-click-sub`).
    fn press(&mut self, d: usize, i: i32, now: u32) {
        if i < 0 {
            return;
        }
        self.hover(d, i, now);
        if self.n == d + 1 && self.open[d].selected == i {
            self.cascade(d, i, false);
        }
    }

    /// A release over item `i` of level `d`: the enabled command item it
    /// chooses (menu, position, system), whatever press began the drag;
    /// none over a disabled item, a separator or a submenu item (r4
    /// `left-open=1`).
    fn release(&mut self, d: usize, i: i32, now: u32) -> Option<(u64, i32, bool)> {
        if i < 0 {
            return None;
        }
        self.hover(d, i, now);
        let o = self.open[d];
        let st = state_of(o.menu, i);
        (st & (MF_POPUP | MF_SEPARATOR | MF_GRAYED_DISABLED) == 0).then_some((o.menu, i, o.system))
    }

    /// The show delay ran out: the due cascade opens.
    fn tick(&mut self, now: u32) {
        if let Some((d, i, t)) = self.due
            && now.wrapping_sub(t) as i32 >= 0
        {
            self.due = None;
            if self.n == d + 1 && self.open[d].selected == i {
                self.cascade(d, i, false);
            }
        }
    }

    /// How long the loop may wait for input: until the due cascade.
    fn wait_ms(&self, now: u32) -> u32 {
        match self.due {
            Some((_, _, t)) => (t.wrapping_sub(now) as i32).clamp(0, 100) as u32,
            None => 100,
        }
    }

    /// Up or Down in the deepest popup; `again` selects (and tells) even
    /// when the selection stays (TrackPopupMenu's, r3).
    fn step(&mut self, step: i32, again: bool) {
        let Some(d) = self.deepest() else { return };
        let o = self.open[d];
        let i = next_item(o.menu, o.selected, step);
        if again || (i >= 0 && i != o.selected) {
            if again && i < 0 {
                self.open[d].selected = i;
                show_selected(o.window, i);
                return;
            }
            self.select(d, i, false);
        }
    }

    /// Right on a submenu item (Windows' menu keys): its cascade, with its
    /// first item selected. False when the selection is no such item.
    fn right(&mut self) -> bool {
        let Some(d) = self.deepest() else { return false };
        let o = self.open[d];
        o.selected >= 0 && state_of(o.menu, o.selected) & MF_POPUP != 0 && self.cascade(d, o.selected, true)
    }
}

fn tick() -> u32 {
    k::GetTickCount()
}

/// TrackPopupMenu(Ex)'s modal loop on the calling thread (D370, D386,
/// D446).
fn track(menu: u64, flags: u32, x: i32, y: i32, owner: u64, tpm: u64) -> u32 {
    if call_e(op::MENU, &[m::IS, menu]).1 != 0 {
        ptr::set_last_error(1401);
        return 0;
    }
    if owner == 0 || crate::old::state::IsWindow(nt_types::narrow(owner)) == 0 {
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
        crate::old::SendMessageW(nt_types::narrow(owner), WM_ENTERMENULOOP, 1, 0);
        crate::old::SendMessageW(nt_types::narrow(owner), WM_INITMENU, nt_types::narrow(menu), 0);
        crate::old::SendMessageW(nt_types::narrow(owner), WM_INITMENUPOPUP, nt_types::narrow(menu), 0);
    }
    // The menu starts once its window is made and before it is shown, and is
    // about the owner itself: OBJID_MENU is a menu bar's (native run r2, D1419).
    let window = open_window(menu, owner, x, y, flags, || {
        crate::old::focus::SetCapture(nt_types::narrow(owner));
        crate::old::winevents::raise(we::event::MENU_START, owner, we::objid::WINDOW);
    });
    popup_event(we::event::MENU_POPUP_START, window);
    let mut lv = Levels::new(owner, notify);
    lv.open[0] = Open { menu, window, selected: -1, system: false };
    lv.n = 1;
    // The button that chooses: the left, and the right with TPM_RIGHTBUTTON
    // (r4 `pmm-rclick-two-rightbutton 202`).
    let right = flags & TPM_RIGHTBUTTON != 0;
    let chooses = |b: u8| b == 0 || (b == 1 && right);
    let mut chosen: Option<(u64, i32)> = None;
    let mut replay: Option<u8> = None;
    let mut idle_sent = false;
    let mut msg = Msg::default();
    let msg = GuestPtr::of(&mut msg);
    loop {
        if call_e(op::MENU, &[m::TRACK_ENDED]).0 != 0 {
            break;
        }
        lv.tick(tick());
        if crate::old::PeekMessageW(nt_types::narrow(msg.addr()), 0, 0, 0, 1) == 0 {
            // An empty queue: WM_ENTERIDLE once (run r3
            // menu-track-trace-timer-only `idle:2`), then wait.
            if notify && !idle_sent {
                idle_sent = true;
                crate::old::SendMessageW(
                    nt_types::narrow(owner),
                    WM_ENTERIDLE,
                    nt_types::narrow(MSGF_MENU),
                    nt_types::narrow(window),
                );
                continue;
            }
            crate::old::MsgWaitForMultipleObjects(0, 0, 0, lv.wait_ms(tick()), 0x4FF);
            continue;
        }
        idle_sent = false;
        // WH_SYSMSGFILTER and WH_MSGFILTER with MSGF_MENU (M9 Task 46,
        // D442).
        if crate::old::hooks::msg_filter(msg.addr(), crate::old::hooks::MSGF_MENU) {
            continue;
        }
        let message = field!(msg, Msg.message).read();
        let wparam = field!(msg, Msg.w_param).read();
        // The pointer, read by its screen point and dispatched only for the
        // right button's release without TPM_RIGHTBUTTON (D446).
        if let Some(p) = pointer_of(message, nt_types::wide(wparam)) {
            let (px, py) = msg_point(msg);
            let now = tick();
            let at = lv.hit(px, py);
            match (p, at) {
                (Pointer::Move, Some((d, i))) => lv.hover(d, i, now),
                (Pointer::Down(b), Some((d, i))) if chooses(b) => lv.press(d, i, now),
                // A press outside the menu ends it, and is not eaten (r4
                // `pmm-click-client`, `pmm-click-b`).
                (Pointer::Down(b), None) => {
                    replay = Some(b);
                    break;
                }
                (Pointer::Up(b), Some((d, i))) if chooses(b) => {
                    if let Some((m, i, _)) = lv.release(d, i, now) {
                        chosen = Some((m, i));
                        break;
                    }
                }
                (Pointer::Up(1), _) if !right => {
                    crate::old::DispatchMessageW(nt_types::narrow(msg.addr()));
                }
                _ => {}
            }
            continue;
        }
        match message {
            WM_QUIT => {
                crate::old::PostQuitMessage(wparam as i32);
                break;
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let vk = nt_types::wide(wparam) as u32;
                match vk {
                    0x28 | 0x26 => lv.step(if vk == 0x28 { 1 } else { -1 }, true),
                    // Right opens a submenu item's cascade, Left closes the
                    // deepest cascade (Windows' menu keys, D446).
                    0x27 => {
                        lv.right();
                    }
                    0x25 => {
                        if lv.n > 1 {
                            lv.back();
                        }
                    }
                    0x0D => {
                        let o = lv.open[lv.n - 1];
                        if o.selected >= 0 {
                            let st = state_of(o.menu, o.selected);
                            // A disabled item ends the menu with nothing
                            // chosen (run r3 menu-track-returncmd-down2-enter).
                            if st & MF_GRAYED_DISABLED == 0 && st & MF_POPUP == 0 {
                                chosen = Some((o.menu, o.selected));
                            }
                            if st & MF_POPUP == 0 {
                                break;
                            }
                        }
                    }
                    // Escape closes a cascade (r4 `uninitpopup:sub
                    // menusel:0x4,0x90,P`), else the menu.
                    0x1B if lv.n > 1 => lv.back(),
                    // Escape, and Alt or F10 (D415: AltGr's right Alt ends
                    // it too, r3 pm-it-altgr-oem1-bracket).
                    0x1B | VK_MENU | VK_F10 => break,
                    // Another key's character chooses by mnemonic (D412).
                    _ => {
                        crate::old::TranslateMessage(nt_types::narrow(msg.addr()));
                    }
                }
            }
            WM_CHAR | WM_SYSCHAR => {
                let d = lv.n - 1;
                let level = lv.open[d].menu;
                let (count, first) = mnemonic(level, wparam as u16);
                if count >= 1 {
                    lv.select(d, first, false);
                    let st = state_of(level, first);
                    if count == 1 && st & MF_POPUP == 0 {
                        if st & MF_GRAYED_DISABLED == 0 {
                            chosen = Some((level, first));
                        }
                        break;
                    }
                }
            }
            // The menu owns the keyboard while it runs.
            WM_KEYUP | WM_SYSKEYUP | WM_DEADCHAR | WM_SYSDEADCHAR => {}
            _ => {
                crate::old::DispatchMessageW(nt_types::narrow(msg.addr()));
            }
        }
    }
    // The cascades close first, then the capture goes: WM_CAPTURECHANGED(0)
    // to the owner (run r3 `capchg:0`; r4 `uninitpopup:sub capchg:0
    // uninitpopup:P`), unless WM_CANCELMODE took the capture already.
    lv.close_to(1);
    if crate::old::focus::GetCapture() == owner {
        crate::old::focus::ReleaseCapture();
    }
    popup_event(we::event::MENU_POPUP_END, window);
    drop_window(window);
    if notify {
        crate::old::SendMessageW(nt_types::narrow(owner), WM_UNINITMENUPOPUP, nt_types::narrow(menu), 0);
    }
    crate::old::SendMessageW(nt_types::narrow(owner), WM_MENUSELECT, 0xFFFF_0000, 0);
    if notify {
        crate::old::SendMessageW(nt_types::narrow(owner), WM_EXITMENULOOP, 1, 0);
    }
    crate::old::winevents::raise(we::event::MENU_END, owner, we::objid::WINDOW);
    let _ = call_e(op::MENU, &[m::TRACK, owner, menu, 0]);
    if let Some(b) = replay {
        let _ = call_e(op::MOUSE, &[nt_types::window::mouse::REPLAY, u64::from(b)]);
    }
    let id = chosen.map_or(0, |(m, i)| GetMenuItemID(nt_types::narrow(m), i));
    ptr::set_last_error(0);
    if flags & TPM_RETURNCMD != 0 {
        return id;
    }
    if let Some((level, i)) = chosen {
        // MIM_STYLE.
        let mut info = MenuInfo { cb_size: size_of::<MenuInfo>() as u32, mask: 0x10, ..MenuInfo::default() };
        GetMenuInfo(nt_types::narrow(level), nt_types::narrow(ptr::addr_of(&mut info)));
        let style = info.style;
        // WM_COMMAND after the loop (run r3 menu-track-trace-command-down-enter
        // `cmd:201,0,0`), or WM_MENUCOMMAND under MNS_NOTIFYBYPOS.
        if style & MNS_NOTIFYBYPOS != 0 {
            crate::old::PostMessageW(
                nt_types::narrow(owner),
                WM_MENUCOMMAND,
                nt_types::narrow(i as u64),
                nt_types::narrow(level),
            );
        } else {
            crate::old::PostMessageW(nt_types::narrow(owner), WM_COMMAND, nt_types::narrow(u64::from(id & 0xFFFF)), 0);
        }
        ptr::set_last_error(0);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn TrackPopupMenu(
    menu: SPtr,
    flags: u32,
    x: i32,
    y: i32,
    reserved: i32,
    owner: SPtr,
    rect: Ptr,
) -> u32 {
    let menu = nt_types::wide_s(menu);
    let owner = nt_types::wide_s(owner);
    let rect = nt_types::wide(rect);
    let _ = (reserved, rect);
    track(menu, flags, x, y, owner, 0)
}

/// TrackPopupMenuEx: TPMPARAMS (cbSize 20) is checked; its exclusion
/// rectangle is not used (D386).
#[unsafe(no_mangle)]
pub extern "system" fn TrackPopupMenuEx(menu: SPtr, flags: u32, x: i32, y: i32, owner: SPtr, tpm: Ptr) -> u32 {
    let menu = nt_types::wide_s(menu);
    let owner = nt_types::wide_s(owner);
    let tpm = nt_types::wide(tpm);
    track(menu, flags, x, y, owner, tpm)
}

// ------------------------------------------------------------ the menu bar's loop (D412, D415, D446)

/// Where the bar loop's selection is on the top level: a bar item, or the
/// system menu (through its wrapper).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Top {
    None,
    Item(i32),
    System,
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
    /// The popups open, the top-level selection's first.
    lv: Levels,
    /// The chosen item: its menu, position, and whether it is a system
    /// command.
    chosen: Option<(u64, i32, bool)>,
    /// Popups follow the pointer over the bar: the loop began with a press
    /// (D446).
    follow: bool,
    /// A press in the loop whose release has not come.
    pressed: bool,
    /// The last press on the bar: its time and screen point.
    last_press: (u32, i32, i32),
}

const OBJID_MENU: i32 = -3;
const MNC_EXECUTE: u64 = 2;

/// How the bar's loop starts: SC_KEYMENU's lParam, or SC_MOUSEMENU's press
/// at a screen point at a message time.
enum Start {
    Key(u64),
    Mouse(i32, i32, u32),
}

impl Bar {
    fn count(&self) -> i32 {
        if self.bar != 0 { GetMenuItemCount(nt_types::narrow(self.bar)).max(0) } else { 0 }
    }

    /// Select `t` on the top level, telling the owner when it changes (or
    /// always, with `force`, after a popup closed).
    fn select_top(&mut self, t: Top, force: bool) {
        self.select_top_ex(t, force, false);
    }

    /// [`Self::select_top`] by the pointer (`mouse`: MF_MOUSESELECT, r4
    /// `menusel:0x0,0x8090,bar`) or the keyboard.
    fn select_top_ex(&mut self, t: Top, force: bool, mouse: bool) {
        if t == self.top && !force {
            return;
        }
        self.top = t;
        let extra = if mouse { MF_MOUSESELECT } else { 0 };
        match t {
            Top::Item(i) => menu_select_ex(self.owner, self.bar, i, extra),
            Top::System => {
                let flags = MF_SYSMENU | MF_POPUP | MF_HILITE | extra;
                crate::old::SendMessageW(
                    nt_types::narrow(self.owner),
                    WM_MENUSELECT,
                    nt_types::narrow(u64::from(flags) << 16),
                    nt_types::narrow(self.wrapper),
                );
            }
            Top::None => {}
        }
    }

    /// The submenu the top-level selection opens, with its position and
    /// whether it is the system menu.
    fn submenu(&self) -> Option<(u64, i32, bool)> {
        match self.top {
            Top::Item(i) => match GetSubMenu(nt_types::narrow(self.bar), i) {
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
        self.open_popup_ex(true)
    }

    /// [`Self::open_popup`], with no item selected when the pointer opened
    /// it (`first` false, r4 `menusel:0x0,0x8090,bar initpopup:file,0,0`).
    fn open_popup_ex(&mut self, first: bool) -> bool {
        let Some((menu, pos, system)) = self.submenu() else { return false };
        self.lv.close_to(0);
        let lp = u64::from(pos as u32 & 0xFFFF) | (u64::from(system) << 16);
        crate::old::SendMessageW(
            nt_types::narrow(self.owner),
            WM_INITMENUPOPUP,
            nt_types::narrow(menu),
            nt_types::narrow(lp),
        );
        let (x, y) = self.popup_origin(pos, system);
        let window = open_window(menu, self.owner, x, y, 0, || ());
        popup_event(we::event::MENU_POPUP_START, window);
        self.lv.open[0] = Open { menu, window, selected: -1, system };
        self.lv.n = 1;
        let f = next_item(menu, -1, 1);
        if first && f >= 0 {
            self.lv.select(0, f, false);
        }
        true
    }

    /// Below the bar item, or at the window's corner for the system menu.
    fn popup_origin(&self, pos: i32, system: bool) -> (i32, i32) {
        if !system {
            let mut info = MenuBarInfo { cb_size: size_of::<MenuBarInfo>() as u32, ..MenuBarInfo::default() };
            if GetMenuBarInfo(
                nt_types::narrow(self.owner),
                OBJID_MENU,
                pos + 1,
                nt_types::narrow(ptr::addr_of(&mut info)),
            ) != 0
            {
                return (info.bar.left, info.bar.bottom);
            }
        }
        let mut r = Rect::default();
        crate::old::geometry::GetWindowRect(nt_types::narrow(self.owner), nt_types::narrow(ptr::addr_of(&mut r)));
        (r.left, r.top)
    }

    /// Close the open popups, deepest first (WM_UNINITMENUPOPUP); with
    /// `reselect`, the top-level item is selected again (r3
    /// `mb-alt-down-esc-esc`).
    fn close_popup(&mut self, reselect: bool) {
        if self.lv.n == 0 {
            return;
        }
        self.lv.close_to(0);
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
        let was_open = self.lv.n > 0;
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
        if c == u16::from(b' ') && self.system != 0 && !(self.lv.n > 0 && self.lv.open[0].system) {
            self.close_popup(false);
            self.select_top(Top::System, false);
            self.open_popup();
            return false;
        }
        if let Some(d) = self.lv.deepest() {
            let Open { menu, system, .. } = self.lv.open[d];
            let (count, first) = mnemonic(menu, c);
            if count == 0 {
                let flags = MF_POPUP | if system { MF_SYSMENU } else { 0 };
                let r = crate::old::SendMessageW(
                    nt_types::narrow(self.owner),
                    WM_MENUCHAR,
                    nt_types::narrow(u64::from(c) | u64::from(flags) << 16),
                    nt_types::narrow(menu),
                );
                return r >> 16 & 0xFFFF == MNC_EXECUTE && self.choose(menu, (r & 0xFFFF) as i32, system);
            }
            self.lv.select(d, first, false);
            return count == 1 && self.choose(menu, first, system);
        }
        // On the top level: the bar's mnemonics, else WM_MENUCHAR, which
        // ends the loop (r3 mb-f10-q, mb-alt-q, mb-nobar-alt-f).
        let (count, first) = if self.bar != 0 { mnemonic(self.bar, c) } else { (0, -1) };
        if count == 0 {
            let (menu, flags) = if self.bar != 0 { (self.bar, 0) } else { (self.wrapper, MF_SYSMENU) };
            let r = crate::old::SendMessageW(
                nt_types::narrow(self.owner),
                WM_MENUCHAR,
                nt_types::narrow(u64::from(c) | u64::from(flags) << 16),
                nt_types::narrow(menu),
            );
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
    fn key(&mut self, vk: u32, msg: GuestPtr<Msg>) -> bool {
        match vk {
            // Alt or F10 ends it at once (mb-f10-alt, mb-f10-f10).
            VK_MENU | VK_F10 => true,
            0x1B => {
                if self.lv.n > 1 {
                    // A cascade closes alone (r4 `uninitpopup:recent
                    // menusel:0x3,0x90,file`).
                    self.lv.back();
                    false
                } else if self.lv.n == 1 {
                    self.close_popup(true);
                    false
                } else {
                    true
                }
            }
            // Right opens a submenu item's cascade, else moves along the bar;
            // Left closes a cascade, else moves along the bar (Windows' menu
            // keys, D446).
            0x27 => {
                if !self.lv.right() {
                    self.step(1);
                }
                false
            }
            0x25 => {
                if self.lv.n > 1 {
                    self.lv.back();
                } else {
                    self.step(-1);
                }
                false
            }
            0x26 | 0x28 => {
                if self.lv.n > 0 {
                    self.lv.step(if vk == 0x28 { 1 } else { -1 }, false);
                } else {
                    self.open_popup();
                }
                false
            }
            0x0D => match self.lv.deepest().map(|d| self.lv.open[d]) {
                Some(o) => o.selected >= 0 && self.choose(o.menu, o.selected, o.system),
                None => match self.top {
                    Top::Item(i) if GetSubMenu(nt_types::narrow(self.bar), i) == 0 => self.choose(self.bar, i, false),
                    _ => {
                        self.open_popup();
                        false
                    }
                },
            },
            _ => {
                crate::old::TranslateMessage(nt_types::narrow(msg.addr()));
                false
            }
        }
    }

    /// The bar's item at screen point (`x`, `y`): -1 on the bar off its
    /// items, `None` off the bar.
    fn bar_hit(&self, x: i32, y: i32) -> Option<i32> {
        if self.bar == 0 {
            return None;
        }
        let mut info = MenuBarInfo { cb_size: size_of::<MenuBarInfo>() as u32, ..MenuBarInfo::default() };
        if GetMenuBarInfo(nt_types::narrow(self.owner), OBJID_MENU, 0, nt_types::narrow(ptr::addr_of(&mut info))) == 0 {
            return None;
        }
        let b = info.bar;
        if !inside([b.left, b.top, b.right, b.bottom], x, y) {
            return None;
        }
        Some(item_at(&[m::BAR_ITEM_AT, self.owner, x as i64 as u64, y as i64 as u64]))
    }

    /// The top-level item selected again by the pointer, its popup's
    /// selection gone and its cascades closed: off every menu (r4
    /// `mm-click-file-move-open-move-client`) or back on its bar item.
    fn back_to_top(&mut self) {
        if self.lv.n == 0 || (self.lv.n == 1 && self.lv.open[0].selected < 0) {
            return;
        }
        self.lv.close_to(1);
        self.lv.clear(0);
        self.lv.due = None;
        let t = self.top;
        self.select_top_ex(t, true, true);
    }

    /// The pointer off every menu: the deepest popup's selection goes and
    /// the item that opened it is selected again (r4 `menusel:0x0,0x8090,bar`);
    /// the popups stay open.
    fn off(&mut self) {
        let Some(d) = self.lv.deepest() else { return };
        if self.lv.open[d].selected < 0 {
            return;
        }
        if d == 0 {
            self.back_to_top();
            return;
        }
        self.lv.clear(d);
        self.lv.due = None;
        let i = self.lv.open[d - 1].selected;
        self.lv.select(d - 1, i, true);
    }

    /// The pointer over bar item `i` (r4 `mm-click-file-move-edit`): an
    /// open popup closes, its item is selected again, then the new one,
    /// whose popup opens when popups follow the pointer.
    fn hover_top(&mut self, i: i32) {
        if i < 0 {
            return;
        }
        if self.top == Top::Item(i) {
            self.back_to_top();
            return;
        }
        let follow = self.follow || self.lv.n > 0;
        if self.lv.n > 0 {
            self.lv.close_to(0);
            let t = self.top;
            self.select_top_ex(t, true, true);
        }
        self.select_top_ex(Top::Item(i), false, true);
        if follow {
            self.open_popup_ex(false);
        }
    }

    /// A left press on bar item `i` at `time` and (`x`, `y`). A second
    /// press on the item whose popup is open is ignored within the
    /// double-click time and rectangle of the last (r4
    /// `mm-click-file-twice`), else it ends the loop (Windows' toggle).
    fn press_top(&mut self, i: i32, time: u32, x: i32, y: i32) -> Option<Option<u8>> {
        let (t0, x0, y0) = self.last_press;
        self.last_press = (time, x, y);
        if self.top == Top::Item(i) && self.lv.n > 0 {
            let (cx, cy) = (
                crate::old::geometry::GetSystemMetrics(SM_CXDOUBLECLK),
                crate::old::geometry::GetSystemMetrics(SM_CYDOUBLECLK),
            );
            let near = time.wrapping_sub(t0) < crate::old::mouse::GetDoubleClickTime()
                && (x - x0).abs() <= cx / 2
                && (y - y0).abs() <= cy / 2;
            return if near { None } else { Some(None) };
        }
        self.pressed = true;
        self.follow = true;
        if self.top != Top::Item(i) {
            self.hover_top(i);
        }
        if self.lv.n == 0 {
            self.open_popup_ex(false);
        }
        None
    }

    /// A pointer message at screen point (`x`, `y`) and message time `time`
    /// (D446). `Some(replay)` ends the loop, giving the press back when
    /// `replay` holds its button.
    fn pointer(&mut self, p: Pointer, x: i32, y: i32, time: u32, msg: GuestPtr<Msg>) -> Option<Option<u8>> {
        let now = tick();
        let popup = self.lv.hit(x, y);
        let bar = if popup.is_none() { self.bar_hit(x, y) } else { None };
        match (p, popup, bar) {
            (Pointer::Move, Some((d, i)), _) => self.lv.hover(d, i, now),
            (Pointer::Move, None, Some(i)) => self.hover_top(i),
            (Pointer::Move, None, None) => self.off(),
            (Pointer::Down(0), Some((d, i)), _) => {
                self.pressed = true;
                self.lv.press(d, i, now);
            }
            (Pointer::Down(0), None, Some(i)) if i >= 0 => return self.press_top(i, time, x, y),
            // The bar off its items ends the loop with nothing.
            (Pointer::Down(0), None, Some(_)) => return Some(None),
            // A press off the menus and the bar ends it and is not eaten (r4
            // `mm-click-file-click-client`, `mm-click-file-click-b`).
            (Pointer::Down(b), None, None) => return Some(Some(b)),
            (Pointer::Up(0), _, _) => {
                let pressed = core::mem::replace(&mut self.pressed, false);
                match (popup, bar) {
                    (Some((d, i)), _) => {
                        if let Some(c) = self.lv.release(d, i, now) {
                            self.chosen = Some(c);
                            return Some(None);
                        }
                    }
                    // A command item on the bar is chosen on release over it
                    // (r4 `mm-click-help`).
                    (None, Some(i)) if i >= 0 && self.top == Top::Item(i) && self.lv.n == 0 => {
                        let st = state_of(self.bar, i);
                        if st & (MF_POPUP | MF_GRAYED_DISABLED) == 0 {
                            self.chosen = Some((self.bar, i, false));
                            return Some(None);
                        }
                    }
                    (None, Some(_)) => {}
                    // Released elsewhere after a press on a command item:
                    // nothing (r4 `mm-press-help-release-client`).
                    (None, None) => {
                        if pressed && self.lv.n == 0 {
                            return Some(None);
                        }
                    }
                }
            }
            // The right button's release goes to the owner as ordinary
            // input (r4 `mm-click-file-rclick-open`: `M.rup`, `M.ctxmenu`).
            (Pointer::Up(1), _, _) => {
                crate::old::DispatchMessageW(nt_types::narrow(msg.addr()));
            }
            _ => {}
        }
        None
    }
}

/// WM_SYSCOMMAND(SC_KEYMENU, `lparam`)'s keyboard loop on the menu bar of
/// `owner`, or on its system menu when it has none (D412, D415): lParam 0
/// selects the first item, a space opens the system menu, another
/// character chooses by mnemonic.
pub(crate) fn bar_loop(owner: u64, lparam: u64) {
    run_bar(owner, Start::Key(lparam));
}

/// WM_SYSCOMMAND(SC_MOUSEMENU, `lparam`): the bar's loop from a press at
/// screen point `lparam` (D446): the bar item under it is selected, a
/// submenu item's popup opens with no item selected.
pub(crate) fn bar_mouse_loop(owner: u64, lparam: u64) {
    let (x, y) = (i32::from(lparam as u16 as i16), i32::from((lparam >> 16) as u16 as i16));
    run_bar(owner, Start::Mouse(x, y, crate::old::GetMessageTime() as u32));
}

fn run_bar(owner: u64, start: Start) {
    let child = crate::old::GetWindowLongW(nt_types::narrow(owner), -16) & 0x4000_0000 != 0;
    let bar = if child { 0 } else { GetMenu(nt_types::narrow(owner)) };
    if bar == 0 && matches!(start, Start::Mouse(..)) {
        return;
    }
    let system = GetSystemMenu(nt_types::narrow(owner), 0);
    let wrapper = CreatePopupMenu();
    if wrapper != 0 && system != 0 {
        let empty = [0u16; 1];
        AppendMenuW(
            nt_types::narrow(wrapper),
            MF_STRING_POPUP,
            nt_types::narrow(system),
            nt_types::narrow(empty.as_ptr() as u64),
        );
    }
    let top_menu = if bar != 0 { bar } else { wrapper };
    if top_menu == 0 || call(op::MENU, &[m::TRACK, owner, top_menu, 1]) == 0 {
        drop_wrapper(wrapper, system);
        return;
    }
    crate::old::SendMessageW(nt_types::narrow(owner), WM_ENTERMENULOOP, 0, 0);
    crate::old::SendMessageW(nt_types::narrow(owner), WM_INITMENU, nt_types::narrow(top_menu), 0);
    let bar_object = if bar != 0 { we::objid::MENU } else { we::objid::SYSMENU };
    crate::old::winevents::raise(we::event::MENU_START, owner, bar_object);
    crate::old::focus::SetCapture(nt_types::narrow(owner));
    let mut b = Bar {
        owner,
        bar,
        system,
        wrapper,
        top: Top::None,
        lv: Levels::new(owner, true),
        chosen: None,
        follow: false,
        pressed: false,
        last_press: (0, 0, 0),
    };
    let mut done = match start {
        Start::Key(0) => {
            b.select_top(if bar != 0 { Top::Item(0) } else { Top::System }, false);
            false
        }
        Start::Key(c) => b.character(c as u16),
        // The bar item under the press (r4 `mm-click-file`: `menusel:0x0,0x8090,bar
        // initpopup:file,0,0`; `mm-click-help`: `menusel:0x78,0x8080,bar`).
        Start::Mouse(x, y, time) => match b.bar_hit(x, y) {
            Some(i) if i >= 0 => {
                (b.follow, b.pressed, b.last_press) = (true, true, (time, x, y));
                b.select_top_ex(Top::Item(i), false, true);
                b.open_popup_ex(false);
                false
            }
            _ => true,
        },
    };
    let mut replay: Option<u8> = None;
    let mut msg = Msg::default();
    let msg = GuestPtr::of(&mut msg);
    while !done {
        if call_e(op::MENU, &[m::TRACK_ENDED]).0 != 0 {
            break;
        }
        b.lv.tick(tick());
        if crate::old::PeekMessageW(nt_types::narrow(msg.addr()), 0, 0, 0, 1) == 0 {
            crate::old::MsgWaitForMultipleObjects(0, 0, 0, b.lv.wait_ms(tick()), 0x4FF);
            continue;
        }
        if crate::old::hooks::msg_filter(msg.addr(), crate::old::hooks::MSGF_MENU) {
            continue;
        }
        let message = field!(msg, Msg.message).read();
        let wparam = field!(msg, Msg.w_param).read();
        // The pointer, read by its screen point (D446).
        if let Some(p) = pointer_of(message, nt_types::wide(wparam)) {
            let (x, y) = msg_point(msg);
            if let Some(r) = b.pointer(p, x, y, msg_time(msg), msg) {
                replay = r;
                break;
            }
            continue;
        }
        done = match message {
            WM_QUIT => {
                crate::old::PostQuitMessage(wparam as i32);
                true
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => b.key(nt_types::wide(wparam) as u32, msg),
            WM_CHAR | WM_SYSCHAR => b.character(wparam as u16),
            // The loop owns the keyboard (D415).
            WM_KEYUP | WM_SYSKEYUP | WM_DEADCHAR | WM_SYSDEADCHAR => false,
            _ => {
                crate::old::DispatchMessageW(nt_types::narrow(msg.addr()));
                false
            }
        };
    }
    // The end (r3 mb-*): the popups, the capture, WM_MENUSELECT(0, 0xFFFF,
    // 0), WM_EXITMENULOOP, then the press given back (D446) or the command.
    b.close_popup(false);
    if crate::old::focus::GetCapture() == owner {
        crate::old::focus::ReleaseCapture();
    }
    crate::old::SendMessageW(nt_types::narrow(owner), WM_MENUSELECT, 0xFFFF_0000, 0);
    crate::old::SendMessageW(nt_types::narrow(owner), WM_EXITMENULOOP, 0, 0);
    crate::old::winevents::raise(we::event::MENU_END, owner, bar_object);
    let _ = call_e(op::MENU, &[m::TRACK, owner, top_menu, 0]);
    let chosen = b.chosen;
    drop_wrapper(wrapper, system);
    if let Some(button) = replay {
        let _ = call_e(op::MOUSE, &[nt_types::window::mouse::REPLAY, u64::from(button)]);
    }
    if let Some((menu, i, sys)) = chosen {
        let id = GetMenuItemID(nt_types::narrow(menu), i);
        if sys {
            crate::old::PostMessageW(nt_types::narrow(owner), WM_SYSCOMMAND, nt_types::narrow(u64::from(id)), 0);
        } else {
            crate::old::PostMessageW(nt_types::narrow(owner), WM_COMMAND, nt_types::narrow(u64::from(id & 0xFFFF)), 0);
        }
    }
}

/// Destroy the loop's wrapper without the system menu it holds.
fn drop_wrapper(wrapper: u64, system: u64) {
    if wrapper == 0 {
        return;
    }
    if system != 0 {
        RemoveMenu(nt_types::narrow(wrapper), 0, MF_BYPOSITION);
    }
    DestroyMenu(nt_types::narrow(wrapper));
}
