//! Window properties (M9 Task 26, D366): GetProp, SetProp, RemoveProp and
//! EnumProps(Ex), kept with the window by the host; names are the
//! process's atoms, matched case-insensitively.

use nt_types::window::{self as op, PropEntry, atom, prop};

use crate::bridge::{Win32, ask, fail, set_last};
use crate::handle::{HProp, Hwnd};
use crate::imports::HeapBlock;
use crate::message::LParam;
use crate::ptr::{FnPtr, GuestFn, GuestPtr, GuestSlice, keeping, start_of, start_of_mut, wide_str};
use crate::strings::{Name, Unit};
use crate::window::Window;

/// `PROPENUMPROC`: three arguments, one fewer than [`EachPropEx`]. In
/// 32-bit code the procedure pops exactly its own (stdcall). The name is a string or an
/// atom.
type EachProp<U> = extern "system" fn(Hwnd, GuestPtr<U>, HProp) -> i32;
/// `PROPENUMPROCEX`: the fourth argument is EnumPropsEx's `lParam`.
type EachPropEx<U> = extern "system" fn(Hwnd, GuestPtr<U>, HProp, LParam) -> i32;

/// The atoms below are numbers in a name's place, not names.
const FIRST_NAME: u64 = 0xC000;
/// The most units an atom's name has.
const LONGEST_NAME: usize = 255;

/// The property names of user32's own begin so. No program is shown them.
const OWN: &[u8] = b"minwine.";
/// The property a window's help context identifier is kept in (D1201).
const HELP_ID: [u16; 13] = {
    let name = b"minwine.help\0";
    let mut out = [0u16; 13];
    let mut i = 0;
    while i < out.len() {
        out[i] = name[i] as u16;
        i += 1;
    }
    out
};

fn get<U: Unit>(hwnd: Hwnd, name: GuestPtr<U>) -> HProp {
    let Some(name) = Name::of(name) else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    let value: HProp = match ask(op::PROP, (hwnd, prop::GET, name.ptr())).ok() {
        Ok(value) => value,
        Err(e) => return fail(e),
    };
    // One that is not there, whose name is known (native run D36); not one that is NULL.
    if value.is_null() && !is_there(hwnd, &name) {
        set_last(Win32::FILE_NOT_FOUND);
    }
    value
}

fn set<U: Unit>(hwnd: Hwnd, name: GuestPtr<U>, value: HProp) -> u32 {
    let Some(name) = Name::of(name) else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    ask(op::PROP, (hwnd, prop::SET, name.ptr(), value)).told()
}

fn remove<U: Unit>(hwnd: Hwnd, name: GuestPtr<U>) -> HProp {
    let Some(name) = Name::of(name) else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    // One that is NULL leaves the last error (native run D37).
    let kept: HProp = ask(op::PROP, (hwnd, prop::GET, name.ptr())).quiet();
    let null = kept.is_null() && is_there(hwnd, &name);
    match ask(op::PROP, (hwnd, prop::REMOVE, name.ptr())).ok::<HProp>() {
        Ok(value) if null || !value.is_null() => value,
        // Not there, on a window or on none (native run D36).
        _ => fail(Win32::FILE_NOT_FOUND),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GetPropW(hwnd: Hwnd, name: GuestPtr<u16>) -> HProp {
    get(hwnd, name)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetPropA(hwnd: Hwnd, name: GuestPtr<u8>) -> HProp {
    get(hwnd, name)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetPropW(hwnd: Hwnd, name: GuestPtr<u16>, value: HProp) -> u32 {
    set(hwnd, name, value)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetPropA(hwnd: Hwnd, name: GuestPtr<u8>, value: HProp) -> u32 {
    set(hwnd, name, value)
}

#[unsafe(no_mangle)]
pub extern "system" fn RemovePropW(hwnd: Hwnd, name: GuestPtr<u16>) -> HProp {
    remove(hwnd, name)
}

#[unsafe(no_mangle)]
pub extern "system" fn RemovePropA(hwnd: Hwnd, name: GuestPtr<u8>) -> HProp {
    remove(hwnd, name)
}

// ------------------------------------------------------------ all of them

/// The properties a window has, newest first.
struct List {
    block: HeapBlock,
    n: usize,
}

impl List {
    /// `Ok(None)` without memory for them.
    fn of(hwnd: Hwnd) -> Result<Option<List>, Win32> {
        let ask = |to: GuestPtr<PropEntry>, room: usize| {
            ask(op::PROP, (hwnd, prop::LIST, 0u32, to, room as u64)).ok::<u64>().map(|n| n as usize)
        };
        let mut room = ask(GuestPtr::null(), 0)?;
        loop {
            let Some(block) = HeapBlock::new_zeroed((size_of::<PropEntry>() * room.max(1)) as u64) else {
                return Ok(None);
            };
            let n = ask(block.start(), room)?;
            if n <= room {
                return Ok(Some(List { block, n }));
            }
            // Another thread set more meanwhile.
            room = n;
        }
    }

    fn entries(&self) -> GuestSlice<PropEntry> {
        GuestSlice::new(self.block.start(), self.n)
    }
}

/// Has the window a property of that name, NULL or not?
fn is_there(hwnd: Hwnd, name: &Name) -> bool {
    let name = name.ptr();
    let units = if name.addr() <= 0xFFFF { 0 } else { wide_str(name).len() };
    let found = ask(op::ATOM, (atom::FIND, atom::GLOBAL, name, units as u64)).ok::<u64>();
    found.is_ok_and(|atom| has(hwnd, atom))
}

/// Has the window the property with that atom?
fn has(hwnd: Hwnd, atom: u64) -> bool {
    matches!(List::of(hwnd), Ok(Some(list)) if list.entries().iter().any(|p| p.atom == atom))
}

/// `f` with the name of the property `atom`, in memory of its own or as the number it is;
/// `None` for one of user32's.
fn with_name<U: Unit>(atom: u64, f: impl FnOnce(GuestPtr<U>) -> i32) -> Option<i32> {
    if atom < FIRST_NAME {
        return Some(f(GuestPtr::new(atom)));
    }
    let mut name = [0u16; LONGEST_NAME + 1];
    let at = start_of_mut(&mut name);
    // Without a window: the name is the process's.
    let _ = ask(op::PROP, (Hwnd::NULL, prop::ATOM_NAME, atom, at, name.len() as u64));
    let name = wide_str(at);
    if OWN.iter().enumerate().all(|(i, c)| i < name.len() && name.get(i) == u16::from(*c)) {
        return None;
    }
    if !U::SET.is_ansi() {
        return Some(f(at.cast()));
    }
    // A character takes three bytes at most.
    let mut bytes = [0u8; 3 * LONGEST_NAME + 1];
    let room = bytes.len() - 1;
    let at = start_of_mut(&mut bytes);
    u16::convert(name, GuestSlice::new(at, room));
    Some(f(at.cast()))
}

/// EnumProps(Ex): each property, oldest first, until the callback answers
/// FALSE; the value is the callback's last answer, -1 with no properties
/// (Learn; the order: native run D35). The callback may set, remove and change them: it
/// gets those that were there at the start, as they were.
///
/// 64-bit Windows ends with ERROR_INVALID_HANDLE at one that is gone by its turn, 32-bit
/// Windows still gives it (native run D35).
fn enum_props<U: Unit>(hwnd: Hwnd, f: impl Fn(GuestPtr<U>, HProp) -> i32) -> i32 {
    const STILL_THERE: bool = cfg!(target_pointer_width = "64");
    const NONE: i32 = -1;
    let list = match List::of(hwnd) {
        Ok(Some(list)) => list,
        Ok(None) => return NONE,
        Err(e) => {
            set_last(e);
            return NONE;
        }
    };
    let each = |list: &List| {
        let mut last = NONE;
        for i in (0..list.n).rev() {
            let PropEntry { atom, value } = list.entries().get(i);
            if STILL_THERE && last != NONE && !has(hwnd, atom) {
                set_last(Win32::INVALID_HANDLE);
                break;
            }
            let Some(answer) = with_name(atom, |name| f(name, HProp::from_wide(value))) else { continue };
            last = answer;
            if last == 0 {
                break;
            }
        }
        last
    };
    keeping(list, |list| each(list)).1
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumPropsExW(hwnd: Hwnd, f: FnPtr<EachPropEx<u16>>, data: LParam) -> i32 {
    let f = GuestFn::<EachPropEx<u16>>::new(f.addr());
    enum_props(hwnd, |name, value| f.call((hwnd, name, value, data)))
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumPropsExA(hwnd: Hwnd, f: FnPtr<EachPropEx<u8>>, data: LParam) -> i32 {
    let f = GuestFn::<EachPropEx<u8>>::new(f.addr());
    enum_props(hwnd, |name, value| f.call((hwnd, name, value, data)))
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumPropsW(hwnd: Hwnd, f: FnPtr<EachProp<u16>>) -> i32 {
    let f = GuestFn::<EachProp<u16>>::new(f.addr());
    enum_props(hwnd, |name, value| f.call((hwnd, name, value)))
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumPropsA(hwnd: Hwnd, f: FnPtr<EachProp<u8>>) -> i32 {
    let f = GuestFn::<EachProp<u8>>::new(f.addr());
    enum_props(hwnd, |name, value| f.call((hwnd, name, value)))
}

// ------------------------------------------------------------ the help context (D1201)

/// `BOOL SetWindowContextHelpId(HWND, DWORD)`: the identifier WM_HELP gives
/// for the window; 0 takes it away. A bad window is
/// ERROR_INVALID_WINDOW_HANDLE.
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowContextHelpId(hwnd: Hwnd, id: u32) -> u32 {
    if !hwnd.is_valid() {
        return 0;
    }
    let name = start_of(&HELP_ID);
    if id == 0 {
        let _ = ask(op::PROP, (hwnd, prop::REMOVE, name));
        return 1;
    }
    ask(op::PROP, (hwnd, prop::SET, name, id)).told()
}

/// `DWORD GetWindowContextHelpId(HWND)`: the window's own identifier, 0
/// without one, which is no error (native run D36).
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowContextHelpId(hwnd: Hwnd) -> u32 {
    if hwnd.is_desktop() || !hwnd.is_valid() {
        return 0;
    }
    ask(op::PROP, (hwnd, prop::GET, start_of(&HELP_ID))).quiet()
}
