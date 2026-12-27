//! Window properties (M9 Task 26, D366): GetProp, SetProp, RemoveProp and
//! EnumProps(Ex), kept with the window by the host; names are the
//! process's atoms, matched case-insensitively.

use crate::imports::HeapBlock;
use crate::proc;
use crate::ptr::{GuestFn, GuestPtr, GuestSlice};
use crate::{call, call_e, ptr};
use guest_common::hwnd::Hwnd;
use nt_types::window::{self as op, PropEntry, prop};
use nt_types::{Ptr, SPtr};

/// `PROPENUMPROC`: three arguments, one fewer than [`PropEnumProcEx`]. In
/// 32-bit code the procedure pops exactly its own (stdcall).
type PropEnumProc = extern "system" fn(Hwnd, Ptr, SPtr) -> i32;
/// `PROPENUMPROCEX`: the fourth argument is EnumPropsEx's `lParam`.
type PropEnumProcEx = extern "system" fn(Hwnd, Ptr, SPtr, SPtr) -> i32;

/// The program's procedure, with the `lParam` only the Ex one takes.
#[derive(Clone, Copy)]
enum PropProc {
    Plain(GuestFn<PropEnumProc>),
    Ex(GuestFn<PropEnumProcEx>, SPtr),
}

impl PropProc {
    fn plain(f: Ptr) -> Self {
        PropProc::Plain(GuestFn::new(nt_types::wide(f)))
    }

    fn ex(f: Ptr, data: SPtr) -> Self {
        PropProc::Ex(GuestFn::new(nt_types::wide(f)), data)
    }

    fn call(self, hwnd: Hwnd, name: &PropName, value: u64) -> i32 {
        let (name, value) = (nt_types::narrow(name.word), nt_types::narrow(value));
        match self {
            PropProc::Plain(f) => f.call((hwnd, name, value)),
            PropProc::Ex(f, data) => f.call((hwnd, name, value, data)),
        }
    }
}

/// A property name as the program gives it: an atom, or the address of a
/// string in the code page of the export's A or W form.
#[derive(Clone, Copy)]
struct NameArg {
    word: u64,
    ansi: bool,
}

impl NameArg {
    fn utf16(name: Ptr) -> Self {
        NameArg { word: nt_types::wide(name), ansi: false }
    }

    fn ansi(name: Ptr) -> Self {
        NameArg { word: nt_types::wide(name), ansi: true }
    }
}

/// A property name ready to pass on: an atom, or the address of a string,
/// with the buffer it is in when that is ours.
struct PropName {
    word: u64,
    _text: Option<HeapBlock>,
}

impl PropName {
    /// A name argument in UTF-16: an atom passes as it is; an ANSI string is
    /// converted.
    fn of_arg(name: NameArg) -> Option<Self> {
        if !name.ansi || name.word <= 0xFFFF {
            return Some(PropName { word: name.word, _text: None });
        }
        let b = proc::a_to_w(name.word)?;
        Some(PropName { word: b.addr(), _text: Some(b) })
    }

    /// The name EnumProps passes for atom `atom`: a string atom's name
    /// (UTF-16, or ANSI for the A forms) in a buffer, an integer atom as its
    /// value.
    fn of_atom(atom: u64, ansi: bool) -> Option<Self> {
        if atom < 0xC000 {
            return Some(PropName { word: atom, _text: None });
        }
        let n = call_e(op::PROP, &[0, prop::ATOM_NAME, atom, 0, 0]).0;
        let b = crate::proc::buf(2 * (n + 1))?;
        call_e(op::PROP, &[0, prop::ATOM_NAME, atom, b.addr(), n + 1]);
        if !ansi {
            return Some(PropName { word: b.addr(), _text: Some(b) });
        }
        let a = proc::w_to_a(b.addr())?;
        Some(PropName { word: a.addr(), _text: Some(a) })
    }
}

fn get(hwnd: Hwnd, name: NameArg) -> u64 {
    let Some(n) = PropName::of_arg(name) else {
        ptr::set_last_error(8);
        return 0;
    };
    call(op::PROP, &[hwnd.wide(), prop::GET, n.word])
}

fn set(hwnd: Hwnd, name: NameArg, value: u64) -> u32 {
    let Some(n) = PropName::of_arg(name) else {
        ptr::set_last_error(8);
        return 0;
    };
    call(op::PROP, &[hwnd.wide(), prop::SET, n.word, value]) as u32
}

fn remove(hwnd: Hwnd, name: NameArg) -> u64 {
    let Some(n) = PropName::of_arg(name) else {
        ptr::set_last_error(8);
        return 0;
    };
    call(op::PROP, &[hwnd.wide(), prop::REMOVE, n.word])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetPropW(hwnd: SPtr, name: Ptr) -> u64 {
    get(Hwnd::new(hwnd), NameArg::utf16(name))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetPropA(hwnd: SPtr, name: Ptr) -> u64 {
    get(Hwnd::new(hwnd), NameArg::ansi(name))
}

#[unsafe(no_mangle)]
pub extern "system" fn SetPropW(hwnd: SPtr, name: Ptr, value: SPtr) -> u32 {
    set(Hwnd::new(hwnd), NameArg::utf16(name), nt_types::wide_s(value))
}

#[unsafe(no_mangle)]
pub extern "system" fn SetPropA(hwnd: SPtr, name: Ptr, value: SPtr) -> u32 {
    set(Hwnd::new(hwnd), NameArg::ansi(name), nt_types::wide_s(value))
}

#[unsafe(no_mangle)]
pub extern "system" fn RemovePropW(hwnd: SPtr, name: Ptr) -> u64 {
    remove(Hwnd::new(hwnd), NameArg::utf16(name))
}

#[unsafe(no_mangle)]
pub extern "system" fn RemovePropA(hwnd: SPtr, name: Ptr) -> u64 {
    remove(Hwnd::new(hwnd), NameArg::ansi(name))
}

/// EnumProps(Ex): each property, newest first, until the callback answers
/// FALSE; the value is the callback's last answer, -1 with no properties
/// (Windows' documentation).
fn enum_props(hwnd: Hwnd, f: PropProc, ansi: bool) -> i32 {
    let (n, e) = call_e(op::PROP, &[hwnd.wide(), prop::LIST, 0, 0, 0]);
    if e != 0 {
        ptr::set_last_error(e);
        return -1;
    }
    if n == 0 {
        return -1;
    }
    let Some(block) = crate::proc::buf(size_of::<PropEntry>() as u64 * n) else { return -1 };
    let got = call_e(op::PROP, &[hwnd.wide(), prop::LIST, 0, block.addr(), n]).0.min(n);
    let list = GuestSlice::<PropEntry>::new(GuestPtr::new(block.addr()), got as usize);
    let mut last = -1;
    for PropEntry { atom, value } in list.iter() {
        let Some(name) = PropName::of_atom(atom, ansi) else { continue };
        last = f.call(hwnd, &name, value);
        if last == 0 {
            break;
        }
    }
    last
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumPropsExW(hwnd: SPtr, f: Ptr, data: SPtr) -> i32 {
    enum_props(Hwnd::new(hwnd), PropProc::ex(f, data), false)
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumPropsExA(hwnd: SPtr, f: Ptr, data: SPtr) -> i32 {
    enum_props(Hwnd::new(hwnd), PropProc::ex(f, data), true)
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumPropsW(hwnd: SPtr, f: Ptr) -> i32 {
    enum_props(Hwnd::new(hwnd), PropProc::plain(f), false)
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumPropsA(hwnd: SPtr, f: Ptr) -> i32 {
    enum_props(Hwnd::new(hwnd), PropProc::plain(f), true)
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

fn help_name() -> NameArg {
    NameArg { word: HELP_ID.as_ptr() as u64, ansi: false }
}

/// `BOOL SetWindowContextHelpId(HWND, DWORD)`: the identifier WM_HELP gives
/// for the window; 0 takes it away. A bad window is
/// ERROR_INVALID_WINDOW_HANDLE.
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowContextHelpId(hwnd: SPtr, id: u32) -> u32 {
    if crate::state::IsWindow(hwnd) == 0 {
        ptr::set_last_error(1400);
        return 0;
    }
    let hwnd = Hwnd::new(hwnd);
    if id == 0 {
        remove(hwnd, help_name());
        return 1;
    }
    set(hwnd, help_name(), u64::from(id))
}

/// `DWORD GetWindowContextHelpId(HWND)`: the window's own identifier, 0
/// without one.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowContextHelpId(hwnd: SPtr) -> u32 {
    get(Hwnd::new(hwnd), help_name()) as u32
}
