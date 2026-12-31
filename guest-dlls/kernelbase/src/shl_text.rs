//! The program's texts as shlwapi's functions use them (M11, D1450). Their rules are the
//! crate `shell`'s and look at a text by unit: a byte of an A form is a unit as it is, so
//! that both forms of a function are one.
//!
//! A text that is only looked at, or that is changed where it is, is [`InPlace`]. Of one
//! that something new is made of there is a copy: another thread may write to it
//! meanwhile. Whoever copies two of them measures both first, so that a bad address faults
//! before there is a copy to lose, and what is held while the program's memory is written
//! is given back by [`keeping`] when that faults.

use shell::hr;
use shell::text::{NUL, Text, TextMut};

use crate::ansi;
use crate::answer::*;
use crate::nls::Compared;
use crate::ptr::{GuestPtr, GuestSlice, keeping};
use crate::text::{Char, Units, answer, copy_in, put, with_room};

pub(crate) const FALSE: u32 = 0;

/// `widths! { /// doc  fn NameA/NameW(text: GuestPtr<T>, …) -> … { … } … }`: the two
/// exports of a function that takes texts, with `T` as the unit of each.
macro_rules! widths {
    ($(
        $(#[$doc:meta])*
        fn $a:ident/$w:ident($($arg:ident: $ty:ty),* $(,)?) $(-> $ret:ty)? $body:block
    )*) => { $(
        const _: () = {
            type T = u8;
            $(#[$doc])*
            #[unsafe(no_mangle)]
            pub extern "system" fn $a($($arg: $ty),*) $(-> $ret)? $body
        };
        const _: () = {
            type T = u16;
            $(#[$doc])*
            #[unsafe(no_mangle)]
            pub extern "system" fn $w($($arg: $ty),*) $(-> $ret)? $body
        };
    )* };
}
pub(crate) use widths;

impl HResult {
    /// `E_OUTOFMEMORY`: a copy fails with nothing else.
    pub(crate) fn no_memory(_: Win32) -> HResult {
        HResult(hr::E_OUTOFMEMORY)
    }
}

/// A unit of a text: a byte of an ANSI one, or 16 bits.
pub(crate) trait Unit: Compared + Into<u16> {
    const WIDE: bool;
    /// `c`, which fits: ASCII, or what [`Text::at`] gave of such a text.
    fn of(c: u16) -> Self;
    /// The units of `text` as they are, up to the first NUL that is in it by now.
    fn copied(text: GuestSlice<Self>) -> R<Units>;
    /// The units that `text`, which is [`characters`], has in this form.
    fn encoded(text: Units) -> R<Units>;
    /// `units`, each of which fits, to `to`.
    fn store(units: &[u16], to: GuestPtr<Self>);
}

impl Unit for u8 {
    const WIDE: bool = false;

    fn of(c: u16) -> u8 {
        c as u8
    }

    fn copied(text: GuestSlice<u8>) -> R<Units> {
        let mut units = with_room(text.len())?;
        units.extend(text.iter().map(u16::from).take_while(|&c| c != NUL));
        Ok(units)
    }

    fn encoded(text: Units) -> R<Units> {
        let mut units = with_room(u8::count(&text))?;
        ansi::encode(text.iter().copied(), |b| units.push(b.into()));
        Ok(units)
    }

    fn store(units: &[u16], to: GuestPtr<u8>) {
        units.iter().enumerate().for_each(|(i, &c)| to.add(i).write(c as u8));
    }
}

impl Unit for u16 {
    const WIDE: bool = true;

    fn of(c: u16) -> u16 {
        c
    }

    fn copied(text: GuestSlice<u16>) -> R<Units> {
        copy_in(text, 0).map(up_to_nul)
    }

    fn encoded(text: Units) -> R<Units> {
        Ok(text)
    }

    fn store(units: &[u16], to: GuestPtr<u16>) {
        put(to, units);
    }
}

fn up_to_nul(mut units: Units) -> Units {
    let n = units.iter().position(|&c| c == NUL);
    units.truncate(n.unwrap_or(units.len()));
    units
}

/// The text of the program's at an address, by unit, where it is.
#[derive(Clone, Copy)]
pub(crate) struct InPlace<T>(pub GuestPtr<T>);

impl<T: Unit> Text for InPlace<T> {
    fn at(&self, i: usize) -> u16 {
        self.0.add(i).read().into()
    }
}

impl<T: Unit> TextMut for InPlace<T> {
    fn put(&mut self, i: usize, c: u16) {
        self.0.add(i).write(T::of(c));
    }
}

/// The place of the unit `i` of the text at `at`, NULL for none.
pub(crate) fn place<T>(at: GuestPtr<T>, i: Option<usize>) -> GuestPtr<T> {
    i.map_or(GuestPtr::null(), |i| at.add(i))
}

/// The units of the text at `at`, which is not NULL, without its NUL.
pub(crate) fn measured<T: Char>(at: GuestPtr<T>) -> GuestSlice<T> {
    GuestSlice::new(at, T::length(at))
}

/// [`measured`], `None` for NULL.
pub(crate) fn optional<T: Char>(at: GuestPtr<T>) -> Option<GuestSlice<T>> {
    (!at.is_null()).then(|| measured(at))
}

/// A copy of the text at `at`, which is not NULL.
pub(crate) fn copy_of<T: Unit>(at: GuestPtr<T>) -> R<Units> {
    T::copied(measured(at))
}

/// Copies of two texts, `None` for NULL.
pub(crate) fn copies_of<T: Unit>(a: GuestPtr<T>, b: GuestPtr<T>) -> R<(Option<Units>, Option<Units>)> {
    let (a, b) = (optional(a), optional(b));
    Ok((a.map(T::copied).transpose()?, b.map(T::copied).transpose()?))
}

/// A copy of `text` in UTF-16, whose characters an A form with a UTF-8 flag needs.
pub(crate) fn characters<T: Unit>(text: GuestSlice<T>) -> R<Units> {
    T::read(text).map(up_to_nul)
}

/// Where a text goes whose size the program is told: Learn's protocol, for all functions of
/// URLs. With room for the text and its NUL, `S_OK` and the count without it; else
/// `E_POINTER` and the count with it, and no text is written.
#[derive(Clone, Copy)]
pub(crate) struct SizedRoom<T> {
    room: GuestSlice<T>,
    count: GuestPtr<u32>,
}

impl<T: Unit> SizedRoom<T> {
    /// The room at `to` that the program says it has at `count`: none at NULL.
    pub(crate) fn new(to: GuestPtr<T>, count: GuestPtr<u32>) -> SizedRoom<T> {
        let room = if to.is_null() { 0 } else { count.read() as usize };
        SizedRoom { room: GuestSlice::new(to, room), count }
    }

    /// The room that `text` takes, for what becomes no longer.
    pub(crate) fn over(text: GuestSlice<T>) -> SizedRoom<T> {
        SizedRoom { room: GuestSlice::new(text.ptr(), text.len() + 1), count: GuestPtr::null() }
    }

    pub(crate) fn is_empty(self) -> bool {
        self.room.is_empty()
    }

    fn told(self, n: usize, answer: u32) -> HResult {
        if !self.count.is_null() {
            self.count.write(n as u32);
        }
        HResult(answer)
    }

    /// `text`, whose units are the form's.
    pub(crate) fn give(self, text: Units) -> HResult {
        let n = text.len();
        if n >= self.room.len() {
            drop(text);
            return self.told(n + 1, hr::E_POINTER);
        }
        keeping(text, |text| {
            T::store(text, self.room.ptr());
            self.room.set(n, T::default());
            self.told(n, hr::S_OK)
        })
        .1
    }

    /// `text`, which is [`characters`].
    pub(crate) fn give_characters(self, text: Units) -> HResult {
        match T::encoded(text) {
            Ok(units) => self.give(units),
            Err(e) => HResult::no_memory(e),
        }
    }
}

/// `text` in the form's characters and a NUL to `room`, if they fit there; else nothing is
/// written.
pub(crate) fn give_whole<T: Char>(text: Units, room: GuestSlice<T>) -> bool {
    let n = keeping(text, |text| answer(text, room)).1;
    n.is_ok_and(|n| (n as usize) < room.len())
}
