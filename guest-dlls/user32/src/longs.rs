//! The values a window and a class keep by an index: GetWindowLong, SetWindowLong and
//! their pointer-sized and class forms (M9 Tasks 23 and 25).

use nt_types::window::{self as op, private};

use crate::bridge::{Win32, ask, error, fail, set_last};
use crate::class::{MenuName, shown_menu_name};
use crate::handle::Hwnd;
use crate::message::{Charset, LParam, LResult, Message, WParam, wm};
use crate::ptr::GuestPtr;
use crate::send::{How, notify, send};
use crate::strings::Unit;
use crate::window::{Window, gwl, ws, ws_ex};

/// A `LONG_PTR` that a window or a class keeps: a number, a handle or an address, as its
/// index says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct LongPtr(u64);

impl LongPtr {
    pub(crate) const fn new(value: u64) -> LongPtr {
        LongPtr(value)
    }

    /// The value of a function that takes 32 bits.
    pub(crate) const fn short(value: u32) -> LongPtr {
        LongPtr(value as u64)
    }

    pub(crate) const fn wide(self) -> u64 {
        self.0
    }

    /// Its low 32 bits, for a function that answers no more.
    pub(crate) const fn low(self) -> u32 {
        self.0 as u32
    }
}

impl crate::bridge::Slot for LongPtr {
    fn slot(self) -> u64 {
        self.0
    }
}

impl crate::bridge::Answer for LongPtr {
    fn from_slot(v: u64) -> LongPtr {
        LongPtr(v)
    }
}

/// The bytes a `Get`/`SetWindowLongPtr` or `ClassLongPtr` call moves: a
/// pointer. The host takes 8 for every index that names a value of its own
/// (a negative one) and the caller's pointer size for the extra bytes.
pub(crate) const fn ptr_width(index: i32) -> u32 {
    if cfg!(target_arch = "x86") && index >= 0 { 4 } else { 8 }
}

/// The bytes a `Get`/`SetWindowLong` or `ClassLong` call moves: 4; in the
/// 32-bit user32, where these are the only form, as [`ptr_width`].
pub(crate) const fn long_width(index: i32) -> u32 {
    if cfg!(target_arch = "x86") { ptr_width(index) } else { 4 }
}

// ------------------------------------------------------------ windows

/// A window's value at `index`, as a function for `set` sees it (a procedure's address).
pub(crate) fn window_long(hwnd: Hwnd, index: i32, width: u32, set: Charset) -> LongPtr {
    const READ: bool = false;
    ask(op::LONG, (hwnd, index, READ, LongPtr::default(), width, set)).told()
}

/// Give the window `value` at `index`; the one before.
pub(crate) fn set_window_long(hwnd: Hwnd, index: i32, value: LongPtr, width: u32, set: Charset) -> LongPtr {
    const WRITE: bool = true;
    if index == gwl::STYLE || index == gwl::EXSTYLE {
        return restyle(hwnd, index, value.low()).map_or_else(fail, LongPtr::short);
    }
    ask(op::LONG, (hwnd, index, WRITE, value, width, set)).told()
}

nt_types::abi_struct! {
    #[layout(size = 8, no_padding)]
    /// `STYLESTRUCT`, which WM_STYLECHANGING and WM_STYLECHANGED show.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct StyleStruct {
        old: u32 = 0,
        new: u32 = 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 8, no_padding)]
    /// What `private::STYLE` carries: the new style, and then the error of the change.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Restyle {
        style: u32 = 0,
        error: u32 = 4,
    }
}

/// A new style for the window; the one before. Its own thread does it, whichever thread
/// of the process asks (native run D35).
fn restyle(hwnd: Hwnd, index: i32, style: u32) -> Result<u32, Win32> {
    let thread = hwnd.thread();
    if thread == 0 || thread == crate::ptr::thread_id() || hwnd.is_foreign() {
        return change_style(hwnd, index, style);
    }
    let mut asked = Restyle { style, error: 0 };
    let at = GuestPtr::of(&mut asked);
    let m = Message::new(hwnd, private::STYLE, WParam::number(u64::from(index as u32)), LParam::at(at));
    match send(m, How::Sync, Charset::Unicode) {
        Some(old) => Win32(at.read().error).ok().map(|()| old.uint()),
        None => Err(crate::bridge::last()),
    }
}

/// `private::STYLE`: another thread's [`restyle`].
pub(crate) fn restyled(m: Message) -> LResult {
    let asked = m.lp.ptr::<Restyle>();
    let (old, error) = match change_style(m.hwnd, m.wp.uint() as i32, asked.read().style) {
        Ok(old) => (old, Win32::SUCCESS),
        Err(e) => (0, e),
    };
    guest_common::field!(asked, Restyle.error).write(error.0);
    LResult::from(old)
}

/// One of the styles without a message.
fn set_style(hwnd: Hwnd, index: i32, style: u32) -> Result<u32, Win32> {
    const WRITE: bool = true;
    const WIDTH: u32 = 4;
    ask(op::LONG, (hwnd, index, WRITE, style, WIDTH, Charset::Unicode)).ok()
}

/// Change a style of a window of this thread: WM_STYLECHANGING, which may alter it, the
/// change, and WM_STYLECHANGED (M9 Task 25, run r2 fs-style-trace). The answer is the
/// style before the first message, whatever that message does; for a window that it
/// destroys with the error (native run D35).
fn change_style(hwnd: Hwnd, index: i32, style: u32) -> Result<u32, Win32> {
    const READ: bool = false;
    const WIDTH: u32 = 4;
    let old: u32 = ask(op::LONG, (hwnd, index, READ, 0u32, WIDTH, Charset::Unicode)).ok()?;
    let which = WParam::number(i64::from(index) as u64);
    let mut shown = StyleStruct { old, new: style };
    let shown = GuestPtr::of(&mut shown);
    let _ = notify(Message::new(hwnd, wm::STYLECHANGING, which, LParam::at(shown)));
    if !hwnd.exists() {
        set_last(error::INVALID_WINDOW_HANDLE);
        return Ok(old);
    }
    let Some(new) = allowed(hwnd, index, shown.read().new) else { return Ok(0) };
    set_style(hwnd, index, new)?;
    if index == gwl::STYLE {
        // The style decides over the raised edge.
        let ex = hwnd.ex_style();
        let edged = with_edge(new, ex);
        if edged != ex {
            let _ = set_style(hwnd, gwl::EXSTYLE, edged);
        }
    }
    shown.write(StyleStruct { old, new });
    let _ = notify(Message::new(hwnd, wm::STYLECHANGED, which, LParam::at(shown)));
    Ok(old)
}

/// What the window gets when `asked` is asked for (native run D36): a top-level window
/// keeps WS_CLIPSIBLINGS, and which window is one its parent says, not its style;
/// WS_EX_TOPMOST is SetWindowPos's to change, and WS_EX_WINDOWEDGE goes by the frame. A child
/// does not become layered: `None`, nothing changes.
fn allowed(hwnd: Hwnd, index: i32, asked: u32) -> Option<u32> {
    let child = hwnd.has_parent_window();
    if index == gwl::STYLE {
        return Some(if child { asked } else { asked | ws::CLIPSIBLINGS });
    }
    let now = hwnd.ex_style();
    if child && asked & !now & ws_ex::LAYERED != 0 {
        return None;
    }
    Some(with_edge(hwnd.style(), asked & !ws_ex::TOPMOST | now & ws_ex::TOPMOST))
}

/// The extended style `ex` with WS_EX_WINDOWEDGE as the frame has it.
fn with_edge(style: u32, ex: u32) -> u32 {
    let raised = style & (ws::DLGFRAME | ws::THICKFRAME) != 0 || ex & ws_ex::DLGMODALFRAME != 0;
    ex & !ws_ex::WINDOWEDGE | if raised { ws_ex::WINDOWEDGE } else { 0 }
}

// The 32-bit user32 does not export the Ptr forms: its programs use the `Long` ones.
#[cfg(not(target_arch = "x86"))]
mod ptr_forms {
    use super::*;

    #[unsafe(no_mangle)]
    pub extern "system" fn GetWindowLongPtrW(hwnd: Hwnd, index: i32) -> LongPtr {
        window_long(hwnd, index, ptr_width(index), Charset::Unicode)
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn GetWindowLongPtrA(hwnd: Hwnd, index: i32) -> LongPtr {
        window_long(hwnd, index, ptr_width(index), Charset::Ansi)
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn SetWindowLongPtrW(hwnd: Hwnd, index: i32, value: LongPtr) -> LongPtr {
        set_window_long(hwnd, index, value, ptr_width(index), Charset::Unicode)
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn SetWindowLongPtrA(hwnd: Hwnd, index: i32, value: LongPtr) -> LongPtr {
        set_window_long(hwnd, index, value, ptr_width(index), Charset::Ansi)
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn GetClassLongPtrW(hwnd: Hwnd, index: i32) -> LongPtr {
        class_long(hwnd, index, ptr_width(index), Charset::Unicode)
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn GetClassLongPtrA(hwnd: Hwnd, index: i32) -> LongPtr {
        class_long(hwnd, index, ptr_width(index), Charset::Ansi)
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn SetClassLongPtrW(hwnd: Hwnd, index: i32, value: LongPtr) -> LongPtr {
        set_class_long::<u16>(hwnd, index, value, ptr_width(index))
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn SetClassLongPtrA(hwnd: Hwnd, index: i32, value: LongPtr) -> LongPtr {
        set_class_long::<u8>(hwnd, index, value, ptr_width(index))
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowLongW(hwnd: Hwnd, index: i32) -> u32 {
    window_long(hwnd, index, long_width(index), Charset::Unicode).low()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowLongA(hwnd: Hwnd, index: i32) -> u32 {
    window_long(hwnd, index, long_width(index), Charset::Ansi).low()
}

#[unsafe(no_mangle)]
pub extern "system" fn SetWindowLongW(hwnd: Hwnd, index: i32, value: u32) -> u32 {
    set_window_long(hwnd, index, LongPtr::short(value), long_width(index), Charset::Unicode).low()
}

#[unsafe(no_mangle)]
pub extern "system" fn SetWindowLongA(hwnd: Hwnd, index: i32, value: u32) -> u32 {
    set_window_long(hwnd, index, LongPtr::short(value), long_width(index), Charset::Ansi).low()
}

// ------------------------------------------------------------ classes

/// `GCLP_*`.
mod gclp {
    pub(super) const MENUNAME: i32 = -8;
    pub(super) const HCURSOR: i32 = -12;
    pub(super) const HICON: i32 = -14;
    pub(super) const HICONSM: i32 = -34;
}

/// The value at `index` of the window's class.
pub(crate) fn class_long(hwnd: Hwnd, index: i32, width: u32, set: Charset) -> LongPtr {
    const READ: bool = false;
    let value: LongPtr = ask(op::CLASS_LONG, (hwnd, index, READ, LongPtr::default(), width, set)).told();
    if index == gclp::MENUNAME { menu_name_for(value, set) } else { value }
}

/// The class's menu name `value` for a function of `set`.
fn menu_name_for(value: LongPtr, set: Charset) -> LongPtr {
    LongPtr(shown_menu_name(GuestPtr::new(value.0), set).addr())
}

/// Give the window's class `value` at `index`; the one before.
pub(crate) fn set_class_long<U: Unit>(hwnd: Hwnd, index: i32, value: LongPtr, width: u32) -> LongPtr {
    const WRITE: bool = true;
    let set = U::SET;
    // A cursor or icon index with a value that is no such object keeps the
    // class's value and answers it, with the error (M9 Task 26, run r3
    // cur-class-set-garbage 0x10005 1402, icon-class-set-garbage).
    // (A 32-bit setter of these pointer-sized indices is
    // ERROR_INVALID_INDEX first, run r1 cl-setw-cursor.)
    let image = matches!(index, gclp::HCURSOR | gclp::HICON | gclp::HICONSM);
    if width == 8 && image && value.0 != 0 && !crate::cursor::is_image(value.0) {
        const READ: bool = false;
        let old = ask(op::CLASS_LONG, (hwnd, index, READ, LongPtr::default(), width, set)).ok::<LongPtr>();
        set_last(match old {
            Err(e) => e,
            Ok(_) if index == gclp::HCURSOR => error::INVALID_CURSOR_HANDLE,
            Ok(_) => error::INVALID_ICON_HANDLE,
        });
        return old.unwrap_or_default();
    }
    if index != gclp::MENUNAME {
        return ask(op::CLASS_LONG, (hwnd, index, WRITE, value, width, set)).told();
    }
    let Some(name) = MenuName::of(GuestPtr::<U>::new(value.0)) else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    match ask(op::CLASS_LONG, (hwnd, index, WRITE, name.ptr(), width, set)).ok() {
        Ok(old) => {
            name.keep();
            menu_name_for(old, set)
        }
        Err(e) => fail(e),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassLongW(hwnd: Hwnd, index: i32) -> u32 {
    class_long(hwnd, index, long_width(index), Charset::Unicode).low()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassLongA(hwnd: Hwnd, index: i32) -> u32 {
    class_long(hwnd, index, long_width(index), Charset::Ansi).low()
}

#[unsafe(no_mangle)]
pub extern "system" fn SetClassLongW(hwnd: Hwnd, index: i32, value: u32) -> u32 {
    set_class_long::<u16>(hwnd, index, LongPtr::short(value), long_width(index)).low()
}

#[unsafe(no_mangle)]
pub extern "system" fn SetClassLongA(hwnd: Hwnd, index: i32, value: u32) -> u32 {
    set_class_long::<u8>(hwnd, index, LongPtr::short(value), long_width(index)).low()
}

// ------------------------------------------------------------ words

/// No word of the identifier behind -12 (native run r2, D1419), nor of the instance and
/// the parent, 16-bit Windows' other ones (inferred).
fn no_word(hwnd: Hwnd) -> u16 {
    fail(hwnd.checked().err().unwrap_or(error::INVALID_INDEX))
}

/// The bytes a word's functions move.
const WORD: u32 = 2;

/// `WORD GetWindowWord(HWND hWnd, int nIndex)`: 16 bits of the extra window memory at a
/// byte offset.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowWord(hwnd: Hwnd, index: i32) -> u16 {
    if index < 0 { no_word(hwnd) } else { window_long(hwnd, index, WORD, Charset::Unicode).low() as u16 }
}

/// `WORD SetWindowWord(HWND hWnd, int nIndex, WORD wNewWord)`: the value before.
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowWord(hwnd: Hwnd, index: i32, value: u16) -> u16 {
    if index < 0 {
        return no_word(hwnd);
    }
    set_window_long(hwnd, index, LongPtr::short(value.into()), WORD, Charset::Unicode).low() as u16
}

/// `WORD GetClassWord(HWND hWnd, int nIndex)`: 16 bits of the class's extra memory, or
/// its atom for GCW_ATOM (-32), the only other index (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetClassWord(hwnd: Hwnd, index: i32) -> u16 {
    const GCW_ATOM: i32 = -32;
    if index < 0 && index != GCW_ATOM {
        return no_word(hwnd);
    }
    let width = if index < 0 { ptr_width(index) } else { WORD };
    class_long(hwnd, index, width, Charset::Unicode).low() as u16
}

/// `WORD SetClassWord(HWND hWnd, int nIndex, WORD wNewWord)`: the value before; the extra
/// memory only (Learn: use GetClassWord for the atom).
#[unsafe(no_mangle)]
pub extern "system" fn SetClassWord(hwnd: Hwnd, index: i32, value: u16) -> u16 {
    if index < 0 {
        return no_word(hwnd);
    }
    set_class_long::<u16>(hwnd, index, LongPtr::short(value.into()), WORD).low() as u16
}
