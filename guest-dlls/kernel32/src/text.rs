//! The program's texts, and answers in one of its two characters (D1443): one
//! function serves both forms of an export, `T` being the character.
//!
//! A bad pointer faults here as on Windows (D14), and what the function holds at
//! that moment is lost. So a function that takes several texts, or a text and room
//! for an answer, touches all of them ([`touch!`](crate::touch), [`touch_room`])
//! before it copies or opens the first thing. A text is measured and copied once,
//! and what is made of it is made of the copy: another thread may change it.

use alloc::vec::Vec;

use crate::error::*;
use crate::imports::{self, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice, Pod};

/// Bytes and UTF-16 units of kernel32's own.
pub type Bytes = Vec<u8, ProcessHeap>;
pub type Units = Vec<u16, ProcessHeap>;

/// `CP_ACP` and `CP_UTF8`.
pub const ACP: u32 = 0;
pub const UTF8: u32 = 65001;

pub fn empty<T>() -> Vec<T, ProcessHeap> {
    Vec::new_in(ProcessHeap::new())
}

/// `n` zeros.
pub fn zeroed<T: Copy + Default>(n: usize) -> R<Vec<T, ProcessHeap>> {
    let mut v = empty();
    v.try_reserve_exact(n).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    v.resize(n, T::default());
    Ok(v)
}

/// `from`, copied, with room for `more` behind it.
pub fn copied<T: Copy>(from: &[T], more: usize) -> R<Vec<T, ProcessHeap>> {
    let mut v = empty();
    v.try_reserve_exact(from.len() + more).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    v.extend_from_slice(from);
    Ok(v)
}

/// The program's elements at `from`, copied, with room for `more` behind them.
pub fn copy_in<T: Pod + Default>(from: GuestSlice<T>, more: usize) -> R<Vec<T, ProcessHeap>> {
    let mut v = empty();
    v.try_reserve_exact(from.len() + more).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    v.resize(from.len(), T::default());
    from.read_into(&mut v);
    Ok(v)
}

/// A number of characters for a function that counts them in an `int`. There a
/// negative one means "to the NUL", and our copies have none.
pub fn count(n: usize) -> R<i32> {
    i32::try_from(n).map_err(|_| Win32::INVALID_PARAMETER)
}

/// How many characters a conversion of some made.
fn made(n: i32) -> R<i32> {
    if n > 0 { Ok(n) } else { Err(last()) }
}

/// `b` in code page `cp` as UTF-16.
pub fn widen(cp: u32, b: &[u8], more: usize) -> R<Units> {
    if b.is_empty() {
        return copied(&[], more);
    }
    let (from, len) = (ptr::start_of(b), count(b.len())?);
    let n = made(imports::MultiByteToWideChar(cp, 0, from, len, GuestPtr::null(), 0))?;
    let mut u = empty();
    u.try_reserve_exact(n as usize + more).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    u.resize(n as usize, 0);
    made(imports::MultiByteToWideChar(cp, 0, from, len, ptr::start_of_mut(&mut u), n))?;
    Ok(u)
}

/// `u` in code page `cp`, its default character for one that it has not.
pub fn narrowed(cp: u32, u: &[u16]) -> R<Bytes> {
    if u.is_empty() {
        return Ok(empty());
    }
    let (from, len) = (ptr::start_of(u), count(u.len())?);
    let null = GuestPtr::null();
    let n = made(imports::WideCharToMultiByte(cp, 0, from, len, null, 0, null, GuestPtr::null()))?;
    let mut b = zeroed(n as usize)?;
    made(imports::WideCharToMultiByte(cp, 0, from, len, ptr::start_of_mut(&mut b), n, null, GuestPtr::null()))?;
    Ok(b)
}

/// `u` in the ANSI code page with a NUL, `None` if the page has not all of it. In
/// UTF-8 that is a half of a pair alone; there no default character may be asked
/// for.
pub fn narrowed_exactly(u: &[u16]) -> R<Option<Bytes>> {
    const WC_ERR_INVALID_CHARS: u32 = 0x80;
    const NO_UNICODE_TRANSLATION: Win32 = Win32(1113);
    if u.is_empty() {
        return zeroed(1).map(Some);
    }
    let (from, len, null) = (ptr::start_of(u), count(u.len())?, GuestPtr::null());
    let mut lost = 0u32;
    let utf8 = imports::GetACP() == UTF8;
    let flags = if utf8 { WC_ERR_INVALID_CHARS } else { 0 };
    let convert = |to, room, lost: &mut u32| {
        let lost = if utf8 { GuestPtr::null() } else { GuestPtr::of(lost) };
        made(imports::WideCharToMultiByte(ACP, flags, from, len, to, room, null, lost))
    };
    let n = match convert(null, 0, &mut lost) {
        Err(NO_UNICODE_TRANSLATION) => return Ok(None),
        n => n?,
    };
    let mut b = zeroed(n as usize + 1)?;
    convert(ptr::start_of_mut(&mut b), n, &mut lost)?;
    Ok((lost == 0).then_some(b))
}

/// A character of an export's text: a byte in the ANSI code page or a UTF-16 unit.
pub trait Char: Pod + Default {
    /// The characters of the NUL-terminated text at `at`.
    fn length(at: GuestPtr<Self>) -> usize;
    /// The program's text `from` as UTF-16, with room for a NUL.
    fn read(from: GuestSlice<Self>) -> R<Units>;
    /// `text` in this character.
    fn of(text: &[u16]) -> R<Vec<Self, ProcessHeap>>;
    /// How many characters of `text` go where there is room for `room`. As an
    /// error: of those that do not all fit in UTF-8, the whole ones.
    fn fitting(text: &[Self], room: usize) -> Result<usize, usize>;
}

impl Char for u8 {
    fn length(at: GuestPtr<u8>) -> usize {
        ptr::strlen(at.addr())
    }

    fn read(from: GuestSlice<u8>) -> R<Units> {
        widen(ACP, &copy_in(from, 0)?, 1)
    }

    fn of(text: &[u16]) -> R<Bytes> {
        narrowed(ACP, text)
    }

    fn fitting(text: &[u8], room: usize) -> Result<usize, usize> {
        match text.get(room) {
            None => Ok(text.len()),
            Some(_) if imports::GetACP() != UTF8 => Ok(room),
            Some(_) => Err((0..=room).rev().find(|&i| text[i] & 0xC0 != 0x80).unwrap_or(0)),
        }
    }
}

impl Char for u16 {
    fn length(at: GuestPtr<u16>) -> usize {
        ptr::wide_str(at).len()
    }

    fn read(from: GuestSlice<u16>) -> R<Units> {
        copy_in(from, 1)
    }

    fn of(text: &[u16]) -> R<Units> {
        copied(text, 0)
    }

    fn fitting(text: &[u16], room: usize) -> Result<usize, usize> {
        Ok(text.len().min(room))
    }
}

/// A text of the program's as UTF-16, copied, with a NUL behind it.
pub struct Text(Units);

impl Text {
    /// The text at `at`, which is not NULL.
    pub fn new<T: Char>(at: GuestPtr<T>) -> R<Text> {
        Text::counted(GuestSlice::new(at, T::length(at)))
    }

    /// The characters `from`; a NUL among them is one of them.
    pub fn counted<T: Char>(from: GuestSlice<T>) -> R<Text> {
        Ok(Text::ended(T::read(from)?))
    }

    /// The text at `at`, `None` for NULL.
    pub fn optional<T: Char>(at: GuestPtr<T>) -> R<Option<Text>> {
        if at.is_null() { Ok(None) } else { Text::new(at).map(Some) }
    }

    /// The text at `at` in code page `cp`, `None` for NULL.
    pub fn in_page(cp: u32, at: GuestPtr<u8>) -> R<Option<Text>> {
        if at.is_null() {
            return Ok(None);
        }
        let text = copy_in(GuestSlice::new(at, u8::length(at)), 0)?;
        Ok(Some(Text::ended(widen(cp, &text, 1)?)))
    }

    /// `units` and a NUL, for which they have room.
    pub fn ended(mut units: Units) -> Text {
        units.push(0);
        Text(units)
    }

    /// Without the NUL behind it.
    pub fn units(&self) -> &[u16] {
        &self.0[..self.0.len() - 1]
    }

    /// Where the text is, for the functions of kernelbase.
    pub fn ptr(&self) -> GuestPtr<u16> {
        ptr::start_of(&self.0)
    }
}

/// Where a text is, NULL for none.
pub fn ptr_of(text: &Option<Text>) -> GuestPtr<u16> {
    text.as_ref().map_or(GuestPtr::null(), Text::ptr)
}

/// Read a text to its end; NULL is none.
pub fn touch<T: Char>(at: GuestPtr<T>) {
    if !at.is_null() {
        T::length(at);
    }
}

/// `touch!(a, b)`: read the texts to their ends, before the first is copied.
#[macro_export]
macro_rules! touch {
    ($($at:expr),+ $(,)?) => { $($crate::text::touch($at);)+ };
}

/// Fault now if the first element of `room` cannot be written. The rest may be
/// missing: programs say more than they have, and it is only a fault when the
/// answer is as long.
pub fn touch_room<T: Pod>(room: GuestSlice<T>) {
    if !room.is_null() && !room.is_empty() {
        room.ptr().probe_write();
    }
}

/// Read every page of `from`, before what another call holds is held.
pub fn touch_data<T: Pod>(from: GuestSlice<T>) {
    const PAGE: usize = 4096;
    if let Some(last) = from.byte_len().checked_sub(1) {
        let at = from.ptr().cast::<u8>();
        (0..last).step_by(PAGE).chain([last]).for_each(|i| {
            at.add(i).read_once();
        });
    }
}

/// Read the structure at `at`, which another DLL reads again; NULL is none.
pub fn touch_struct<T: Pod>(at: GuestPtr<T>) {
    if !at.is_null() {
        at.read_once();
    }
}

/// Write `text` at `to`.
pub fn put<T: Pod>(to: GuestPtr<T>, text: &[T]) {
    GuestSlice::new(to, text.len()).copy_from(text);
}
