//! Accelerator tables and TranslateAccelerator (M9 Task 27, D409, D416):
//! the host keeps the tables (bridge operation 105); the matching, the
//! menu lookup and the messages are here. Rules from native runs r1 and r2
//! of `m9_keyboard_probe`, `acc-*` and `ta-*`, with r3's parameters.

use crate::old::imports::{self as k, HeapBlock};
use crate::old::ptr::GuestPtr;
use crate::old::{SendMessageW, call, call_e, ptr};
use core::mem::size_of;
use guest_common::field;
use nt_types::abi::{Accel, Msg};
use nt_types::window::{self as op, accel as a};
use nt_types::{Ptr, SPtr};

const FVIRTKEY: u8 = 0x01;
const FSHIFT: u8 = 0x04;
const FCONTROL: u8 = 0x08;
const FALT: u8 = 0x10;
const MODIFIERS: u8 = FSHIFT | FCONTROL | FALT;
/// An ACCEL's size (6).
const ENTRY: u64 = size_of::<Accel>() as u64;
/// The most entries one table holds (D416).
const MAX_ENTRIES: i32 = 32767;
const RT_ACCELERATOR: u64 = 9;
const INVALID_PARAMETER: u32 = 87;
const NOT_ENOUGH_MEMORY: u32 = 8;
const INVALID_WINDOW: u32 = 1400;
const WM_KEYDOWN: u32 = 0x100;
const WM_CHAR: u32 = 0x102;
const WM_SYSKEYDOWN: u32 = 0x104;
const WM_COMMAND: u32 = 0x111;
const WM_SYSCOMMAND: u32 = 0x112;
const WM_INITMENU: u32 = 0x116;
const WM_INITMENUPOPUP: u32 = 0x117;
const WM_UNINITMENUPOPUP: u32 = 0x125;
const MF_BYPOSITION: u32 = 0x400;
const MF_GRAYED_DISABLED: u32 = 0x3;
const WS_CHILD: u32 = 0x4000_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
/// How deep the menu bar's submenus are searched (D416).
const MAX_DEPTH: u32 = 8;

/// Entry `i` of the ACCEL array at `p`.
fn entry(p: u64, i: u64) -> GuestPtr<Accel> {
    GuestPtr::<Accel>::new(p).add(i as usize)
}

fn is_char(p: u64, i: u64) -> bool {
    field!(entry(p, i), Accel.virt).read() & FVIRTKEY == 0
}

/// CreateAcceleratorTableW: a NULL array is NULL with the last error left
/// alone (r2 `acc-create-null 0 12345`).
#[unsafe(no_mangle)]
pub extern "system" fn CreateAcceleratorTableW(entries: Ptr, count: i32) -> u64 {
    let entries = nt_types::wide(entries);
    if entries == 0 {
        return 0;
    }
    call(op::ACCEL, &[a::CREATE, entries, count as u32 as u64])
}

/// CreateAcceleratorTableA: a character entry's key is a byte of the
/// system code page (D409, D416), converted in a copy.
#[unsafe(no_mangle)]
pub extern "system" fn CreateAcceleratorTableA(entries: Ptr, count: i32) -> u64 {
    let entries = nt_types::wide(entries);
    if entries == 0 {
        return 0;
    }
    if count <= 0 {
        ptr::set_last_error(INVALID_PARAMETER);
        return 0;
    }
    if count > MAX_ENTRIES {
        ptr::set_last_error(NOT_ENOUGH_MEMORY);
        return 0;
    }
    let n = count as u64;
    let Some(table) = HeapBlock::new(n * ENTRY) else {
        ptr::set_last_error(NOT_ENOUGH_MEMORY);
        return 0;
    };
    let copy = table.addr();
    ptr::copy(copy, entries, n * ENTRY);
    for i in 0..n {
        let key = field!(entry(copy, i), Accel.key);
        let k = key.read();
        if is_char(copy, i) && k <= 0xFF {
            key.write(crate::old::proc::byte_to_w(k as u8));
        }
    }
    call(op::ACCEL, &[a::CREATE, copy, n])
}

/// CopyAcceleratorTableW: a NULL buffer gives the count; the last error is
/// left alone (r2 `acc-copy`, `acc-copy-3`, `acc-copy-0-buffer`).
#[unsafe(no_mangle)]
pub extern "system" fn CopyAcceleratorTableW(table: SPtr, buffer: Ptr, count: i32) -> i32 {
    let table = nt_types::wide_s(table);
    let buffer = nt_types::wide(buffer);
    call(op::ACCEL, &[a::COPY, table, buffer, count.max(0) as u64]) as i32
}

/// CopyAcceleratorTableA: the character keys back through the system code
/// page (`?` for a character it lacks).
#[unsafe(no_mangle)]
pub extern "system" fn CopyAcceleratorTableA(table: SPtr, buffer: Ptr, count: i32) -> i32 {
    let table = nt_types::wide_s(table);
    let buffer = nt_types::wide(buffer);
    let n = CopyAcceleratorTableW(nt_types::narrow(table), nt_types::narrow(buffer), count);
    if buffer != 0 {
        for i in 0..n.max(0) as u64 {
            if is_char(buffer, i) {
                let key = field!(entry(buffer, i), Accel.key);
                key.write(u16::from(crate::old::proc::w_to_byte(key.read())));
            }
        }
    }
    n
}

/// DestroyAcceleratorTable: TRUE once, then FALSE and 1403 (r2
/// `acc-destroy-again`, `acc-destroy-null`).
#[unsafe(no_mangle)]
pub extern "system" fn DestroyAcceleratorTable(table: SPtr) -> u32 {
    let table = nt_types::wide_s(table);
    call(op::ACCEL, &[a::DESTROY, table]) as u32
}

/// LoadAcceleratorsW and LoadAcceleratorsA: a module's RT_ACCELERATOR; a
/// missing one keeps FindResource's error (r2 `acc-load-missing* 1812`).
fn load(module: u64, name: u64, ansi: bool) -> u64 {
    let wide = if ansi && name > 0xFFFF { crate::old::proc::a_to_w(name) } else { None };
    if ansi && name > 0xFFFF && wide.is_none() {
        ptr::set_last_error(NOT_ENOUGH_MEMORY);
        return 0;
    }
    let n = wide.as_ref().map_or(name, |b| b.addr());
    let res = k::FindResourceW(module, n, RT_ACCELERATOR);
    if res == 0 {
        return 0;
    }
    let size = k::SizeofResource(module, res);
    let bits = k::LockResource(k::LoadResource(module, res));
    if bits == 0 {
        return 0;
    }
    call(op::ACCEL, &[a::LOAD, bits, u64::from(size)])
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadAcceleratorsW(module: Ptr, name: Ptr) -> u64 {
    let module = nt_types::wide(module);
    let name = nt_types::wide(name);
    load(module, name, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadAcceleratorsA(module: Ptr, name: Ptr) -> u64 {
    let module = nt_types::wide(module);
    let name = nt_types::wide(name);
    load(module, name, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn TranslateAcceleratorW(hwnd: SPtr, table: SPtr, msg: Ptr) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    let table = nt_types::wide_s(table);
    let msg = nt_types::wide(msg);
    translate(hwnd, table, msg, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn TranslateAcceleratorA(hwnd: SPtr, table: SPtr, msg: Ptr) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    let table = nt_types::wide_s(table);
    let msg = nt_types::wide(msg);
    translate(hwnd, table, msg, true)
}

/// The modifiers down in the thread's key state, as ACCEL flags (D409:
/// not the message's).
fn modifiers() -> u8 {
    let down = |vk: i32| crate::old::keyboard::GetKeyState(vk) < 0;
    let mut m = 0;
    if down(0x10) {
        m |= FSHIFT;
    }
    if down(0x11) {
        m |= FCONTROL;
    }
    if down(0x12) {
        m |= FALT;
    }
    m
}

/// The command of the first entry matching the message (D409): FVIRTKEY
/// entries a key-down's virtual key, the others a WM_CHAR's character, the
/// modifiers equal.
fn find(table: u64, n: u64, message: u32, key: u64) -> Option<Result<u16, u32>> {
    let virt = match message {
        WM_KEYDOWN | WM_SYSKEYDOWN => true,
        WM_CHAR => false,
        _ => return None,
    };
    let Some(copy) = HeapBlock::new(n * ENTRY) else { return Some(Err(NOT_ENOUGH_MEMORY)) };
    let entries = copy.addr();
    let (got, e) = call_e(op::ACCEL, &[a::COPY, table, entries, n]);
    if e != 0 {
        return Some(Err(e));
    }
    let mods = modifiers();
    let mut found = None;
    for i in 0..got {
        let e = entry(entries, i);
        let flags = field!(e, Accel.virt).read();
        let k = u64::from(field!(e, Accel.key).read());
        if (flags & FVIRTKEY != 0) == virt && k == key && flags & MODIFIERS == mods {
            found = Some(Ok(field!(e, Accel.cmd).read()));
            break;
        }
    }
    found
}

/// Where a command is: the menu holding it, that menu's position in its
/// parent, and the item's state.
struct Holder {
    menu: u64,
    position: i32,
    state: u32,
}

/// The menu bar's search (D416): a menu's own items, then each submenu.
fn holder(menu: u64, cmd: u32, position: i32, depth: u32) -> Option<Holder> {
    let n = crate::old::menu::GetMenuItemCount(nt_types::narrow(menu));
    for i in 0..n {
        if crate::old::menu::GetSubMenu(nt_types::narrow(menu), i) == 0
            && crate::old::menu::GetMenuItemID(nt_types::narrow(menu), i) == cmd
        {
            let state = crate::old::menu::GetMenuState(nt_types::narrow(menu), i as u32, MF_BYPOSITION);
            return Some(Holder { menu, position, state });
        }
    }
    if depth >= MAX_DEPTH {
        return None;
    }
    (0..n).find_map(|i| {
        let sub = crate::old::menu::GetSubMenu(nt_types::narrow(menu), i);
        if sub == 0 { None } else { holder(sub, cmd, i, depth + 1) }
    })
}

/// TranslateAccelerator (D409, D416): 1 when an entry matched, whether a
/// command was sent or not; the last error is left alone then.
fn translate(hwnd: u64, table: u64, msg: u64, ansi: bool) -> i32 {
    // A NULL or bad MSG faults in the caller (r2 `ta-null-msg-exception`).
    let msg = GuestPtr::<Msg>::new(msg);
    let message = field!(msg, Msg.message).read();
    let wparam = field!(msg, Msg.w_param).read();
    if hwnd == 0 {
        return 0;
    }
    let saved = ptr::last_error();
    if crate::old::state::IsWindow(nt_types::narrow(hwnd)) == 0 {
        ptr::set_last_error(INVALID_WINDOW);
        return 0;
    }
    let (n, e) = call_e(op::ACCEL, &[a::COPY, table, 0, 0]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    let key = if message == WM_CHAR && ansi {
        crate::old::proc::char_a_to_w(nt_types::wide(wparam))
    } else {
        nt_types::wide(wparam)
    };
    let cmd = match find(table, n, message, key) {
        None => {
            ptr::set_last_error(saved);
            return 0;
        }
        Some(Err(e)) => {
            ptr::set_last_error(e);
            return 0;
        }
        Some(Ok(c)) => u32::from(c),
    };
    let style = crate::old::GetWindowLongW(nt_types::narrow(hwnd), -16);
    let bar = if style & WS_CHILD != 0 { 0 } else { crate::old::menu::GetMenu(nt_types::narrow(hwnd)) };
    let in_bar = if bar != 0 { holder(bar, cmd, 0, 0) } else { None };
    let system = if in_bar.is_none() && style & WS_SYSMENU != 0 {
        let s = crate::old::menu::GetSystemMenu(nt_types::narrow(hwnd), 0);
        if s != 0 { holder(s, cmd, 0, 0).map(|h| (s, h)) } else { None }
    } else {
        None
    };
    let enabled = crate::old::geometry::IsIconic(nt_types::narrow(hwnd)) == 0
        && crate::old::state::IsWindowEnabled(nt_types::narrow(hwnd)) != 0
        && crate::old::focus::GetCapture() != hwnd;
    ptr::set_last_error(saved);
    // r3 `ta-ctrl-s`, `ta-alt-f4-sc-close`: the popup's WM_INITMENUPOPUP
    // has a high word of FALSE, also for the system menu, and its
    // WM_UNINITMENUPOPUP comes last.
    if let Some(h) = in_bar {
        let popup = h.menu != bar;
        SendMessageW(nt_types::narrow(hwnd), WM_INITMENU, nt_types::narrow(bar), 0);
        if popup {
            SendMessageW(
                nt_types::narrow(hwnd),
                WM_INITMENUPOPUP,
                nt_types::narrow(h.menu),
                nt_types::narrow(u64::from(h.position as u16)),
            );
        }
        if enabled && h.state & MF_GRAYED_DISABLED == 0 {
            SendMessageW(nt_types::narrow(hwnd), WM_COMMAND, nt_types::narrow(0x1_0000 | u64::from(cmd)), 0);
        }
        if popup {
            SendMessageW(nt_types::narrow(hwnd), WM_UNINITMENUPOPUP, nt_types::narrow(h.menu), 0);
        }
    } else if let Some((s, h)) = system {
        SendMessageW(nt_types::narrow(hwnd), WM_INITMENU, nt_types::narrow(s), 0);
        SendMessageW(nt_types::narrow(hwnd), WM_INITMENUPOPUP, nt_types::narrow(s), 0);
        if enabled && h.state & MF_GRAYED_DISABLED == 0 {
            SendMessageW(nt_types::narrow(hwnd), WM_SYSCOMMAND, nt_types::narrow(u64::from(cmd)), 0x1_0000);
        }
        SendMessageW(nt_types::narrow(hwnd), WM_UNINITMENUPOPUP, nt_types::narrow(s), 0);
    } else if enabled {
        SendMessageW(nt_types::narrow(hwnd), WM_COMMAND, nt_types::narrow(0x1_0000 | u64::from(cmd)), 0);
    }
    1
}
