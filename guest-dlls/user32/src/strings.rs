//! Texts in user32's own memory, and their way from one character set to the
//! other (D1499). What a program shows is measured and copied once: another thread
//! that writes there meanwhile changes the text, never its end.

use core::marker::PhantomData;

use crate::imports::{self as k, HeapBlock};
use crate::message::Charset;
use crate::ptr::{self, GuestPtr, GuestSlice, Pod, start_of, start_of_mut, wide_str};

/// The process's ANSI code page (`CP_ACP`), of the texts.
const ACP: u32 = 0;
/// The system's ANSI code page: character messages and the keyboard functions' A
/// forms convert through it, not through the process's (M9 Task 27, D408: a
/// manifest's `activeCodePage` does not change it).
pub(crate) const SYSTEM_CP: u32 = 1252;

/// A unit of a text: a byte of an ANSI one, a word of a UTF-16 one.
pub(crate) trait Unit: Pod + Copy + PartialEq + Default + From<u8> {
    const SET: Charset;
    type Other: Unit<Other = Self>;

    /// The text at `p`, up to its NUL.
    fn text(p: GuestPtr<Self>) -> GuestSlice<Self>;

    /// Convert `from` into `to`: how many units of `to` it took; for an empty
    /// `to`, how many it takes.
    fn convert(from: GuestSlice<Self>, to: GuestSlice<Self::Other>) -> usize;
}

impl Unit for u8 {
    const SET: Charset = Charset::Ansi;
    type Other = u16;

    fn text(p: GuestPtr<u8>) -> GuestSlice<u8> {
        GuestSlice::new(p, ptr::strlen(p.addr()))
    }

    fn convert(from: GuestSlice<u8>, to: GuestSlice<u16>) -> usize {
        let (n, room) = (from.len() as i32, to.len() as i32);
        k::MultiByteToWideChar(ACP, 0, from.ptr(), n, to.ptr(), room).max(0) as usize
    }
}

impl Unit for u16 {
    const SET: Charset = Charset::Unicode;
    type Other = u8;

    fn text(p: GuestPtr<u16>) -> GuestSlice<u16> {
        wide_str(p)
    }

    /// `?` for what the code page lacks (run r1 aw-create-w-of-a).
    fn convert(from: GuestSlice<u16>, to: GuestSlice<u8>) -> usize {
        let (n, room) = (from.len() as i32, to.len() as i32);
        k::WideCharToMultiByte(ACP, 0, from.ptr(), n, to.ptr(), room, GuestPtr::null(), GuestPtr::null()).max(0)
            as usize
    }
}

/// How many units of the other set `text` takes.
pub(crate) fn converted_len<U: Unit>(text: GuestSlice<U>) -> usize {
    if text.is_empty() { 0 } else { U::convert(text, GuestSlice::new(GuestPtr::null(), 0)) }
}

/// A text of user32's own, with a NUL at its end.
pub(crate) struct Text<U: Unit> {
    block: HeapBlock,
    len: usize,
    unit: PhantomData<U>,
}

/// One in UTF-16.
pub(crate) type Wide = Text<u16>;

impl<U: Unit> Text<U> {
    /// Room for `len` units and the NUL, all zero; `None` without memory.
    pub(crate) fn room(len: usize) -> Option<Text<U>> {
        let bytes = len.checked_add(1)?.checked_mul(size_of::<U>())?;
        Some(Text { block: HeapBlock::new_zeroed(bytes.max(2) as u64)?, len, unit: PhantomData })
    }

    /// A copy of `text`, which ends at a NUL that it has.
    pub(crate) fn of(text: GuestSlice<U>) -> Option<Text<U>> {
        let mut copy = Text::room(text.len())?;
        ptr::copy(copy.ptr().addr(), text.ptr().addr(), text.byte_len() as u64);
        copy.cut();
        Some(copy)
    }

    /// `text`, converted.
    pub(crate) fn converted(text: GuestSlice<U::Other>) -> Option<Text<U>> {
        let need = converted_len(text);
        let mut made = Text::<U>::room(need)?;
        if need != 0 {
            <U::Other as Unit>::convert(text, made.all());
        }
        made.cut();
        Some(made)
    }

    /// The text at `p`, a program's, from the other character set.
    pub(crate) fn from_other(p: GuestPtr<U::Other>) -> Option<Text<U>> {
        Text::converted(<U::Other as Unit>::text(p))
    }

    /// End the text at its first NUL: what was written there may be shorter than
    /// the room.
    pub(crate) fn cut(&mut self) {
        self.len = U::text(self.ptr()).len();
    }

    /// End the text at its unit `n`, if it is not shorter.
    pub(crate) fn end_at(&mut self, n: usize) {
        self.ptr().add(n.min(self.len)).write(U::default());
        self.cut();
    }

    pub(crate) fn ptr(&self) -> GuestPtr<U> {
        self.block.start()
    }

    /// Its units without the NUL.
    pub(crate) fn all(&self) -> GuestSlice<U> {
        GuestSlice::new(self.ptr(), self.len)
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// Its units and the NUL.
    pub(crate) fn with_nul(&self) -> GuestSlice<U> {
        GuestSlice::new(self.ptr(), self.len + 1)
    }

    /// Give the program as much of the text as fits into its buffer `to` with a NUL after
    /// it; the units given. A bad buffer costs nothing.
    pub(crate) fn give(self, to: GuestSlice<U>) -> usize {
        ptr::keeping(self, |text| text.copy_to(to)).1
    }

    /// Copy as much of the text as fits into `to` with a NUL after it; the units
    /// copied. `to` has room for the NUL.
    pub(crate) fn copy_to(&self, to: GuestSlice<U>) -> usize {
        let n = self.len.min(to.len() - 1);
        ptr::copy(to.ptr().addr(), self.ptr().addr(), (n * size_of::<U>()) as u64);
        to.set(n, U::default());
        n
    }

    /// The block, with the text in it.
    pub(crate) fn into_block(self) -> HeapBlock {
        self.block
    }
}

/// A name as a program passes it, for the host: a string in UTF-16, or a number (an
/// atom, an ordinal, 0 for none) in its place.
pub(crate) enum Name {
    /// As it was passed.
    Same(GuestPtr<u16>),
    /// The converted copy of an ANSI one.
    Copy(Wide),
}

impl Name {
    /// The class or property name `p`; `None` without memory for its copy.
    pub(crate) fn of<U: Unit>(p: GuestPtr<U>) -> Option<Name> {
        if p.addr() <= 0xFFFF { Some(Name::Same(p.cast())) } else { Name::text(p) }
    }

    /// The text `p`, or NULL.
    pub(crate) fn text<U: Unit>(p: GuestPtr<U>) -> Option<Name> {
        if p.is_null() || !U::SET.is_ansi() {
            return Some(Name::Same(p.cast()));
        }
        Wide::from_other(p.cast()).map(Name::Copy)
    }

    pub(crate) fn ptr(&self) -> GuestPtr<u16> {
        match self {
            Name::Same(p) => *p,
            Name::Copy(t) => t.ptr(),
        }
    }
}

/// One byte of the system code page as a UTF-16 unit.
pub(crate) fn byte_to_w(b: u8) -> u16 {
    let mut w = [0u16; 2];
    let n = k::MultiByteToWideChar(SYSTEM_CP, 0, start_of(&[b]), 1, start_of_mut(&mut w), 2);
    if n > 0 { w[0] } else { u16::from(b) }
}

/// One UTF-16 unit as a byte of the system code page, with its best fit,
/// `?` for a character it lacks (D408: U+3042 and each surrogate are `?`).
pub(crate) fn w_to_byte(u: u16) -> u8 {
    let mut b = [0u8; 4];
    let none = GuestPtr::null();
    let n = k::WideCharToMultiByte(SYSTEM_CP, 0, start_of(&[u]), 1, start_of_mut(&mut b), 4, none, none.cast());
    if n > 0 { b[0] } else { b'?' }
}

/// The most bytes a character of the process's ANSI code page takes.
pub(crate) fn max_char_size() -> u32 {
    let mut info = nt_types::abi::CpInfo::default();
    k::GetCPInfo(ACP, GuestPtr::of(&mut info));
    info.max_char_size
}
