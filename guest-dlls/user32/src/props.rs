//! Window properties (M9 Task 26, D366): GetProp, SetProp, RemoveProp and
//! EnumProps(Ex), kept with the window by the host; names are the
//! process's atoms, matched case-insensitively.

use crate::imports::HeapBlock;
use crate::proc;
use crate::ptr::{GuestFn, GuestPtr, GuestSlice};
use crate::{call, call_e, ptr};
use nt_types::window::{self as op, PropEntry, prop};
use nt_types::{Ptr, SPtr};

/// A name argument in UTF-16: an atom passes as it is; an ANSI string is
/// converted (the buffer lives as long as the call needs it).
fn wide_name(name: u64, ansi: bool) -> Option<(u64, Option<HeapBlock>)> {
    if !ansi || name <= 0xFFFF {
        return Some((name, None));
    }
    let b = proc::a_to_w(name)?;
    Some((b.addr(), Some(b)))
}

fn get(hwnd: u64, name: u64, ansi: bool) -> u64 {
    let Some((n, _keep)) = wide_name(name, ansi) else {
        ptr::set_last_error(8);
        return 0;
    };
    call(op::PROP, &[hwnd, prop::GET, n])
}

fn set(hwnd: u64, name: u64, value: u64, ansi: bool) -> u32 {
    let Some((n, _keep)) = wide_name(name, ansi) else {
        ptr::set_last_error(8);
        return 0;
    };
    call(op::PROP, &[hwnd, prop::SET, n, value]) as u32
}

fn remove(hwnd: u64, name: u64, ansi: bool) -> u64 {
    let Some((n, _keep)) = wide_name(name, ansi) else {
        ptr::set_last_error(8);
        return 0;
    };
    call(op::PROP, &[hwnd, prop::REMOVE, n])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetPropW(hwnd: SPtr, name: Ptr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let name = nt_types::wide(name);
    get(hwnd, name, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetPropA(hwnd: SPtr, name: Ptr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let name = nt_types::wide(name);
    get(hwnd, name, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetPropW(hwnd: SPtr, name: Ptr, value: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let name = nt_types::wide(name);
    let value = nt_types::wide_s(value);
    set(hwnd, name, value, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetPropA(hwnd: SPtr, name: Ptr, value: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let name = nt_types::wide(name);
    let value = nt_types::wide_s(value);
    set(hwnd, name, value, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn RemovePropW(hwnd: SPtr, name: Ptr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let name = nt_types::wide(name);
    remove(hwnd, name, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn RemovePropA(hwnd: SPtr, name: Ptr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let name = nt_types::wide(name);
    remove(hwnd, name, true)
}

/// The name EnumProps passes for atom `atom`: a string atom's name (UTF-16,
/// or ANSI for the A forms) in a buffer, an integer atom as its value.
fn enum_name(atom: u64, ansi: bool) -> Option<(u64, Option<HeapBlock>)> {
    if atom < 0xC000 {
        return Some((atom, None));
    }
    let n = call_e(op::PROP, &[0, prop::ATOM_NAME, atom, 0, 0]).0;
    let b = crate::proc::buf(2 * (n + 1))?;
    call_e(op::PROP, &[0, prop::ATOM_NAME, atom, b.addr(), n + 1]);
    if !ansi {
        return Some((b.addr(), Some(b)));
    }
    let a = proc::w_to_a(b.addr())?;
    Some((a.addr(), Some(a)))
}

/// `PROPENUMPROC`: three arguments, one fewer than [`PropEnumProcEx`]. In
/// 32-bit code the procedure pops exactly its own (stdcall).
type PropEnumProc = extern "system" fn(SPtr, Ptr, SPtr) -> i32;
/// `PROPENUMPROCEX`: the fourth argument is EnumPropsEx's `lParam`.
type PropEnumProcEx = extern "system" fn(SPtr, Ptr, SPtr, Ptr) -> i32;

/// EnumProps(Ex): each property, newest first, until the callback answers
/// FALSE; the value is the callback's last answer, -1 with no properties
/// (Windows' documentation).
fn enum_props(hwnd: u64, f: u64, data: u64, ex: bool, ansi: bool) -> i32 {
    let (n, e) = call_e(op::PROP, &[hwnd, prop::LIST, 0, 0, 0]);
    if e != 0 {
        ptr::set_last_error(e);
        return -1;
    }
    if n == 0 {
        return -1;
    }
    let Some(block) = crate::proc::buf(size_of::<PropEntry>() as u64 * n) else { return -1 };
    let got = call_e(op::PROP, &[hwnd, prop::LIST, 0, block.addr(), n]).0.min(n);
    let list = GuestSlice::<PropEntry>::new(GuestPtr::new(block.addr()), got as usize);
    let mut last = -1;
    for PropEntry { atom, value } in list.iter() {
        let Some((name, _keep)) = enum_name(atom, ansi) else { continue };
        let (hwnd, name, value) = (nt_types::narrow(hwnd), nt_types::narrow(name), nt_types::narrow(value));
        last = if ex {
            GuestFn::<PropEnumProcEx>::new(f).call((hwnd, name, value, nt_types::narrow(data)))
        } else {
            GuestFn::<PropEnumProc>::new(f).call((hwnd, name, value))
        };
        if last == 0 {
            break;
        }
    }
    last
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumPropsExW(hwnd: SPtr, f: Ptr, data: SPtr) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    let f = nt_types::wide(f);
    let data = nt_types::wide_s(data);
    enum_props(hwnd, f, data, true, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumPropsExA(hwnd: SPtr, f: Ptr, data: SPtr) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    let f = nt_types::wide(f);
    let data = nt_types::wide_s(data);
    enum_props(hwnd, f, data, true, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumPropsW(hwnd: SPtr, f: Ptr) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    let f = nt_types::wide(f);
    enum_props(hwnd, f, 0, false, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumPropsA(hwnd: SPtr, f: Ptr) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    let f = nt_types::wide(f);
    enum_props(hwnd, f, 0, false, true)
}

// ------------------------------------------------------------ the help context (D1201)

/// The property a window's help context identifier is kept in, no
/// program's own.
const HELP_ID: [u16; 13] = {
    let s = b"minwine.help\0";
    let mut out = [0u16; 13];
    let mut i = 0;
    while i < 13 {
        out[i] = s[i] as u16;
        i += 1;
    }
    out
};

/// `BOOL SetWindowContextHelpId(HWND, DWORD)`: the identifier WM_HELP gives
/// for the window; 0 takes it away. A bad window is
/// ERROR_INVALID_WINDOW_HANDLE.
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowContextHelpId(hwnd: SPtr, id: u32) -> u32 {
    if crate::state::IsWindow(hwnd) == 0 {
        ptr::set_last_error(1400);
        return 0;
    }
    let (hwnd, name) = (nt_types::wide_s(hwnd), HELP_ID.as_ptr() as u64);
    if id == 0 {
        remove(hwnd, name, false);
        return 1;
    }
    set(hwnd, name, u64::from(id), false)
}

/// `DWORD GetWindowContextHelpId(HWND)`: the window's own identifier, 0
/// without one.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowContextHelpId(hwnd: SPtr) -> u32 {
    get(nt_types::wide_s(hwnd), HELP_ID.as_ptr() as u64, false) as u32
}
