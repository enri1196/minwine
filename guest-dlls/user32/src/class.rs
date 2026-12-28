//! Window classes: registering them, and what a program asks about them (M9 Tasks 23 and
//! 26).

use guest_common::field;
use nt_types::abi::{WndClassExW, WndClassW};
use nt_types::window::{self as op, class as sel};

use crate::bridge::{Win32, ask, error, fail};
use crate::handle::{HModule, Hwnd};
use crate::imports::HeapBlock;
use crate::message::Charset;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::strings::{Name, Text, Unit, Wide};
use crate::window::writable;

/// The A forms of the class structures have the W forms' layout: their names are pointers
/// too.
type Class = GuestPtr<WndClassExW>;
type ShortClass = GuestPtr<WndClassW>;

const CLASS_SIZE: u32 = size_of::<WndClassExW>() as u32;

// ------------------------------------------------------------ the menu's name

/// The value a class keeps for a menu name: a copy of a string (run r1 cl-get-menuname:
/// not the caller's pointer), a resource ordinal as it is. The copy has the string in
/// UTF-16 and, after its NUL, in ANSI, for the A functions ([`shown_menu_name`], D1103).
pub(crate) struct MenuName {
    name: GuestPtr<u16>,
    block: Option<HeapBlock>,
}

impl MenuName {
    /// `None` without memory.
    pub(crate) fn of<U: Unit>(name: GuestPtr<U>) -> Option<MenuName> {
        if name.addr() <= 0xFFFF {
            return Some(MenuName { name: name.cast(), block: None });
        }
        let own = Text::<U>::of(U::text(name))?;
        let other = Text::<U::Other>::converted(own.all())?;
        let (own, other) = (bytes(own.with_nul()), bytes(other.with_nul()));
        let (wide, narrow) = if U::SET.is_ansi() { (other, own) } else { (own, other) };
        let block = HeapBlock::new((wide.len() + narrow.len()) as u64)?;
        let at = block.start::<u8>();
        ptr::copy(at.addr(), wide.ptr().addr(), wide.len() as u64);
        ptr::copy(at.add(wide.len()).addr(), narrow.ptr().addr(), narrow.len() as u64);
        Some(MenuName { name: at.cast(), block: Some(block) })
    }

    pub(crate) fn ptr(&self) -> GuestPtr<u16> {
        self.name
    }

    /// The class has it now. Its copy lives as long as the process: a program may hold the
    /// pointer after the class is gone.
    pub(crate) fn keep(self) {
        self.block.map(HeapBlock::into_raw);
    }
}

/// The bytes of a text.
fn bytes<U: Unit>(text: GuestSlice<U>) -> GuestSlice<u8> {
    GuestSlice::new(text.ptr().cast(), text.byte_len())
}

/// A class's menu name, as [`MenuName`] made it, for a function of `set`.
pub(crate) fn shown_menu_name(name: GuestPtr<u16>, set: Charset) -> GuestPtr<u16> {
    if set.is_ansi() && name.addr() > 0xFFFF { name.add(ptr::wide_str(name).len() + 1) } else { name }
}

// ------------------------------------------------------------ registering

/// WNDCLASS to WNDCLASSEX: `cbSize` in front and no small icon.
fn extended(class: ShortClass) -> WndClassExW {
    let c = class.read();
    WndClassExW {
        cb_size: CLASS_SIZE,
        style: c.style,
        wnd_proc: c.wnd_proc,
        cls_extra: c.cls_extra,
        wnd_extra: c.wnd_extra,
        instance: c.instance,
        icon: c.icon,
        cursor: c.cursor,
        background: c.background,
        menu_name: c.menu_name,
        class_name: c.class_name,
        icon_sm: 0,
    }
}

/// How `op::REGISTER` takes a class, beside the two character sets.
const SYSTEM_CLASS: u32 = 2;

/// Register a class of user32's own, a system class, with a name in UTF-16.
pub(crate) fn register_system(mut class: WndClassExW) {
    let _ = ask(op::REGISTER, (GuestPtr::of(&mut class), SYSTEM_CLASS));
}

/// The atom of the class, or 0.
fn register<U: Unit>(mut class: WndClassExW) -> u16 {
    let Some(name) = Name::of(GuestPtr::<U>::new(nt_types::wide(class.class_name))) else {
        return fail(Win32::NOT_ENOUGH_MEMORY);
    };
    let (name, menu) = ptr::keeping(name, |_| MenuName::of(GuestPtr::<U>::new(nt_types::wide(class.menu_name))));
    let Some(menu) = menu else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    (class.class_name, class.menu_name) = (name.ptr().arg(), menu.ptr().arg());
    let atom: u16 = ask(op::REGISTER, (GuestPtr::of(&mut class), U::SET)).told();
    if atom != 0 {
        menu.keep();
    }
    atom
}

fn register_ex<U: Unit>(class: Class) -> u16 {
    if class.is_null() || field!(class, WndClassExW.cb_size).read() != CLASS_SIZE {
        // The host answers with the error for the W form.
        return match U::SET {
            Charset::Ansi => fail(Win32::INVALID_PARAMETER),
            Charset::Unicode => ask(op::REGISTER, (class, U::SET)).told(),
        };
    }
    register::<U>(class.read())
}

fn register_short<U: Unit>(class: ShortClass) -> u16 {
    if class.is_null() { fail(error::NOACCESS) } else { register::<U>(extended(class)) }
}

#[unsafe(no_mangle)]
pub extern "system" fn RegisterClassExW(class: GuestPtr<WndClassExW>) -> u16 {
    register_ex::<u16>(class)
}

#[unsafe(no_mangle)]
pub extern "system" fn RegisterClassExA(class: GuestPtr<WndClassExW>) -> u16 {
    register_ex::<u8>(class)
}

#[unsafe(no_mangle)]
pub extern "system" fn RegisterClassW(class: GuestPtr<WndClassW>) -> u16 {
    register_short::<u16>(class)
}

#[unsafe(no_mangle)]
pub extern "system" fn RegisterClassA(class: GuestPtr<WndClassW>) -> u16 {
    register_short::<u8>(class)
}

fn unregister<U: Unit>(name: GuestPtr<U>, instance: HModule) -> u32 {
    let Some(name) = Name::of(name) else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    ask(op::UNREGISTER, (name.ptr(), instance)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn UnregisterClassW(name: GuestPtr<u16>, instance: HModule) -> u32 {
    unregister(name, instance)
}

#[unsafe(no_mangle)]
pub extern "system" fn UnregisterClassA(name: GuestPtr<u8>, instance: HModule) -> u32 {
    unregister(name, instance)
}

// ------------------------------------------------------------ what is asked about them

/// GetClassInfo's and GetClassInfoEx's common part (D366, D1103): the class's atom, or 0
/// with ERROR_CLASS_DOES_NOT_EXIST for a class unknown or of another instance, and its
/// fields. lpszClassName is the caller's name (run r3 own-classinfo-name same),
/// lpfnWndProc one for the caller's character set, hInstance the one asked for, NULL for
/// user32's own.
fn info<U: Unit>(instance: HModule, name: GuestPtr<U>) -> Option<(u32, WndClassExW)> {
    let Some(copy) = Name::of(name) else {
        fail::<u32>(Win32::NOT_ENOUGH_MEMORY);
        return None;
    };
    let mut class = WndClassExW { cb_size: CLASS_SIZE, ..WndClassExW::default() };
    let flags = if U::SET.is_ansi() { sel::INFO_ANSI } else { 0 };
    let atom: u32 = ask(op::CLASS, (sel::INFO, instance, copy.ptr(), GuestPtr::of(&mut class), flags)).told();
    if atom == 0 {
        return None;
    }
    class.class_name = name.arg();
    class.menu_name = shown_menu_name(GuestPtr::new(nt_types::wide(class.menu_name)), U::SET).arg();
    if instance == crate::state::module() {
        class.instance = 0;
    }
    Some((atom, class))
}

/// cbSize is neither read nor written.
fn info_ex<U: Unit>(instance: HModule, name: GuestPtr<U>, out: Class) -> u32 {
    let bytes = out.cast::<u8>();
    if !writable(bytes, CLASS_SIZE as usize) {
        return fail(error::NOACCESS);
    }
    let Some((atom, mut class)) = info(instance, name) else { return 0 };
    let from = GuestPtr::of(&mut class).cast::<u8>();
    let rest = size_of::<u32>();
    ptr::copy(bytes.add(rest).addr(), from.add(rest).addr(), u64::from(CLASS_SIZE) - rest as u64);
    atom
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassInfoExW(instance: HModule, name: GuestPtr<u16>, out: GuestPtr<WndClassExW>) -> u32 {
    info_ex(instance, name, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassInfoExA(instance: HModule, name: GuestPtr<u8>, out: GuestPtr<WndClassExW>) -> u32 {
    info_ex(instance, name, out)
}

/// GetClassInfo: [`info`] in a WNDCLASS, which has no cbSize and no small icon. A failure
/// leaves the caller's alone; a bad pointer is an access violation, not an error as
/// GetClassInfoEx's (D1103).
fn info_short<U: Unit>(instance: HModule, name: GuestPtr<U>, out: ShortClass) -> u32 {
    let Some((atom, c)) = info(instance, name) else { return 0 };
    out.write(WndClassW {
        style: c.style,
        wnd_proc: c.wnd_proc,
        cls_extra: c.cls_extra,
        wnd_extra: c.wnd_extra,
        instance: c.instance,
        icon: c.icon,
        cursor: c.cursor,
        background: c.background,
        menu_name: c.menu_name,
        class_name: c.class_name,
        ..WndClassW::default()
    });
    atom
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassInfoW(instance: HModule, name: GuestPtr<u16>, out: GuestPtr<WndClassW>) -> u32 {
    info_short(instance, name, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassInfoA(instance: HModule, name: GuestPtr<u8>, out: GuestPtr<WndClassW>) -> u32 {
    info_short(instance, name, out)
}

/// The most characters of a class's name, and its NUL.
const LONGEST_NAME: usize = 257;

/// GetClassName: at most `count - 1` characters and a NUL; a count of 0 is
/// ERROR_INSUFFICIENT_BUFFER (run r3 own-classname-*).
pub(crate) fn class_name_w(hwnd: Hwnd, buf: GuestPtr<u16>, count: i32) -> i32 {
    // The buffer is longer than the memory there is (native run D36).
    let Ok(count) = u32::try_from(count) else { return fail(error::NOACCESS) };
    ask(op::CLASS, (sel::NAME, hwnd, buf, count)).told()
}

/// The A form counts bytes, and a count of 0 is no error (native run D36).
pub(crate) fn class_name_a(hwnd: Hwnd, buf: GuestPtr<u8>, count: i32) -> i32 {
    let Ok(count) = usize::try_from(count) else { return fail(error::NOACCESS) };
    let Some(mut name) = Wide::room(LONGEST_NAME - 1) else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    let n: i32 = ask(op::CLASS, (sel::NAME, hwnd, name.ptr(), LONGEST_NAME as u32)).told();
    if n == 0 || count == 0 {
        return 0;
    }
    name.cut();
    let own = Text::<u8>::converted(name.all());
    drop(name);
    let Some(own) = own else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    own.give(GuestSlice::new(buf, count)) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassNameW(hwnd: Hwnd, buf: GuestPtr<u16>, count: i32) -> i32 {
    class_name_w(hwnd, buf, count)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassNameA(hwnd: Hwnd, buf: GuestPtr<u8>, count: i32) -> i32 {
    class_name_a(hwnd, buf, count)
}

fn find<U: Unit>(parent: Hwnd, after: Hwnd, class: GuestPtr<U>, title: GuestPtr<U>) -> Hwnd {
    let class = Name::of(class);
    let (class, title) = ptr::keeping(class, |_| Name::text(title));
    let (Some(class), Some(title)) = (class, title) else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    ask(op::CLASS, (sel::FIND, parent, after, class.ptr(), title.ptr())).told()
}

/// FindWindow: the top-level windows by class and title (case-insensitive, D366).
#[unsafe(no_mangle)]
pub extern "system" fn FindWindowW(class: GuestPtr<u16>, title: GuestPtr<u16>) -> Hwnd {
    find(Hwnd::NULL, Hwnd::NULL, class, title)
}

#[unsafe(no_mangle)]
pub extern "system" fn FindWindowA(class: GuestPtr<u8>, title: GuestPtr<u8>) -> Hwnd {
    find(Hwnd::NULL, Hwnd::NULL, class, title)
}

/// FindWindowEx: a parent's direct children after `after`.
#[unsafe(no_mangle)]
pub extern "system" fn FindWindowExW(parent: Hwnd, after: Hwnd, class: GuestPtr<u16>, title: GuestPtr<u16>) -> Hwnd {
    find(parent, after, class, title)
}

#[unsafe(no_mangle)]
pub extern "system" fn FindWindowExA(parent: Hwnd, after: Hwnd, class: GuestPtr<u8>, title: GuestPtr<u8>) -> Hwnd {
    find(parent, after, class, title)
}
