//! The program's texts, and answers in one of its two characters (D1444, as
//! kernel32's of D1443): one function serves both forms of an export, `T` being
//! the character.
//!
//! A bad pointer faults here as on Windows (D14), and what the function holds at
//! that moment is lost. So a function that takes several texts, or a text and room
//! for an answer, touches all of them ([`touch!`](crate::touch), [`touch_room`])
//! before it copies or opens the first thing. A text is measured and copied once,
//! and what is made of it is made of the copy: another thread may change it.

use alloc::vec::Vec;

use nt_types::NtStatus;

use crate::ansi;
use crate::answer::*;
use crate::imports::ProcessHeap;
use crate::nt::NtPath;
use crate::ptr::{self, GuestPtr, GuestSlice, Pod};

/// Bytes and UTF-16 units of kernelbase's own.
pub type Bytes = Vec<u8, ProcessHeap>;
pub type Units = Vec<u16, ProcessHeap>;

/// `n` zeros.
pub fn zeroed<T: Copy + Default>(n: usize) -> R<Vec<T, ProcessHeap>> {
    with_room(n).map(|mut v| {
        v.resize(n, T::default());
        v
    })
}

/// An empty one with room for `n`.
pub fn with_room<T>(n: usize) -> R<Vec<T, ProcessHeap>> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    Ok(v)
}

/// The program's elements at `from`, copied, with room for `more` behind them.
pub fn copy_in<T: Pod + Default>(from: GuestSlice<T>, more: usize) -> R<Vec<T, ProcessHeap>> {
    let mut v = with_room(from.len() + more)?;
    v.resize(from.len(), T::default());
    from.read_into(&mut v);
    Ok(v)
}

/// `units`, with room for `more` behind them.
pub fn units_with(units: &[u16], more: usize) -> R<Units> {
    let mut v = with_room(units.len() + more)?;
    v.extend_from_slice(units);
    Ok(v)
}

/// A copy of `units`.
pub fn units_of(units: &[u16]) -> R<Units> {
    units_with(units, 0)
}

/// `bytes` in the ANSI code page as UTF-16, with room for `more` behind it.
pub fn widened(bytes: &[u8], more: usize) -> R<Units> {
    // No character has more units than bytes, and an invalid one is one unit.
    let mut units = with_room(bytes.len() + more)?;
    ansi::widen(bytes, |u| units.push(u));
    Ok(units)
}

/// `units` in the ANSI code page.
pub fn narrowed(units: &[u16]) -> R<Bytes> {
    let mut bytes = with_room(ansi::encode_len(units.iter().copied()))?;
    ansi::encode(units.iter().copied(), |b| bytes.push(b));
    Ok(bytes)
}

/// A character of an export's text: a byte in the ANSI code page or a UTF-16 unit.
pub trait Char: Pod + Default + PartialEq {
    /// The characters of the NUL-terminated text at `at`.
    fn length(at: GuestPtr<Self>) -> usize;
    /// The program's text `from` as UTF-16, with room for a NUL.
    fn read(from: GuestSlice<Self>) -> R<Units>;
    /// How many characters `text` has in this form.
    fn count(text: &[u16]) -> usize;
    /// The start of `text` that has at most `most` characters in this form, none of them
    /// cut in two.
    fn start_of(text: &[u16], most: usize) -> &[u16];
    /// `text` in this form to `to`, which has room for it.
    fn put(text: &[u16], to: GuestPtr<Self>) -> R<()>;
    /// The NT path of the DOS path at `at`.
    fn path(at: GuestPtr<Self>) -> R<NtPath>;
}

impl Char for u8 {
    fn length(at: GuestPtr<u8>) -> usize {
        ptr::strlen(at.addr())
    }

    fn read(from: GuestSlice<u8>) -> R<Units> {
        widened(&copy_in(from, 0)?, 1)
    }

    fn count(text: &[u16]) -> usize {
        ansi::encode_len(text.iter().copied())
    }

    fn start_of(text: &[u16], most: usize) -> &[u16] {
        let (mut taken, mut bytes) = (0, 0);
        for c in char::decode_utf16(text.iter().copied()) {
            let next = taken + c.map_or(1, char::len_utf16);
            bytes += Self::count(&text[taken..next]);
            if bytes > most {
                break;
            }
            taken = next;
        }
        &text[..taken]
    }

    fn put(text: &[u16], to: GuestPtr<u8>) -> R<()> {
        // Not all of `to` has been touched: the bytes go when the end of it is nowhere.
        ptr::keeping(narrowed(text)?, |bytes| put(to, bytes));
        Ok(())
    }

    fn path(at: GuestPtr<u8>) -> R<NtPath> {
        u16::path(ptr_of(&Text::optional(at)?))
    }
}

impl Char for u16 {
    fn length(at: GuestPtr<u16>) -> usize {
        ptr::wide_str(at).len()
    }

    fn read(from: GuestSlice<u16>) -> R<Units> {
        copy_in(from, 1)
    }

    fn count(text: &[u16]) -> usize {
        text.len()
    }

    fn start_of(text: &[u16], most: usize) -> &[u16] {
        &text[..text.len().min(most)]
    }

    fn put(text: &[u16], to: GuestPtr<u16>) -> R<()> {
        put(to, text);
        Ok(())
    }

    fn path(at: GuestPtr<u16>) -> R<NtPath> {
        named(at)?;
        // A name that can be none, like one of spaces alone (runs A28 and C35).
        NtPath::new(at).map_err(|status| match status {
            NtStatus::OBJECT_NAME_INVALID => Win32::PATH_NOT_FOUND,
            status => of_status(status),
        })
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

    /// `units` and a NUL.
    pub fn ended(mut units: Units) -> Text {
        units.push(0);
        Text(units)
    }

    /// Without the NUL behind it.
    pub fn units(&self) -> &[u16] {
        &self.0[..self.0.len() - 1]
    }

    /// Where the text is, for a function that takes one.
    pub fn ptr(&self) -> GuestPtr<u16> {
        ptr::start_of(&self.0)
    }
}

/// `ERROR_PATH_NOT_FOUND` for no name and for an empty one (run B27).
pub fn named<T: Char>(name: GuestPtr<T>) -> R<()> {
    if name.is_null() || name.read() == T::default() { Err(Win32::PATH_NOT_FOUND) } else { Ok(()) }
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

/// The room of `size` elements at `at`; NULL is none.
pub fn room_at<T: Pod>(at: GuestPtr<T>, size: u32) -> GuestSlice<T> {
    GuestSlice::new(at, if at.is_null() { 0 } else { size as usize })
}

/// Fault now if the first element of `room` cannot be written. The rest may be
/// missing: programs say more than they have, and it is only a fault when the
/// answer is as long.
pub fn touch_room<T: Pod>(room: GuestSlice<T>) {
    if !room.is_empty() {
        touch_out(room.ptr());
    }
}

/// Fault now if the value at `out` cannot be written; NULL is none.
pub fn touch_out<T: Pod>(out: GuestPtr<T>) {
    if !out.is_null() {
        out.probe_write();
    }
}

/// Write `text` at `to`.
pub fn put<T: Pod>(to: GuestPtr<T>, text: &[T]) {
    GuestSlice::new(to, text.len()).copy_from(text);
}

/// `text` and a NUL to `room`, if they fit there: the characters without the NUL.
/// Else nothing is written, and it is how many there must be room for, the NUL
/// among them.
pub fn answer<T: Char>(text: &[u16], room: GuestSlice<T>) -> R<u32> {
    let n = T::count(text);
    if n >= room.len() {
        return Ok(n as u32 + 1);
    }
    T::put(text, room.ptr())?;
    room.set(n, T::default());
    Ok(n as u32)
}
