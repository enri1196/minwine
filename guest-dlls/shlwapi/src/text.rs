//! ANSI and UTF-16 texts of the program's, and those that shlwapi makes (M11, D1324,
//! D1467).
//!
//! A text of the program's is measured before it is copied, and the copy goes by that
//! length: another thread may write to it meanwhile. Whoever takes two of them measures
//! both first, so that a bad address faults before there is a copy to lose.

use alloc::vec::Vec;

use com::hr;
use shell::text::{TextMut, cut};

use crate::handle::Win32;
use crate::imports::{self as k, CoTaskBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice, Pod, keeping, start_of, start_of_mut};

const CP_ACP: u32 = 0;
const CP_UTF8: u32 = 65001;

/// The process heap has no block for a text.
#[derive(Clone, Copy, Debug)]
pub struct NoMemory;

/// As an `HRESULT`.
impl From<NoMemory> for u32 {
    fn from(_: NoMemory) -> u32 {
        hr::E_OUTOFMEMORY
    }
}

impl From<NoMemory> for Win32 {
    fn from(_: NoMemory) -> Win32 {
        Win32::NOT_ENOUGH_MEMORY
    }
}

/// `n` zeros on the process heap.
pub fn zeros<T: Copy + Default>(n: usize) -> Result<Vec<T, ProcessHeap>, NoMemory> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).map_err(|_| NoMemory)?;
    v.resize(n, T::default());
    Ok(v)
}

/// UTF-16 text on the process heap with a NUL after it: no units at all, or the NUL is
/// the last of them.
pub struct Text(Vec<u16, ProcessHeap>);

impl Text {
    pub fn new() -> Text {
        Text(Vec::new_in(ProcessHeap::new()))
    }

    /// `units` in a text of their own.
    pub fn of(units: impl IntoIterator<Item = u16>) -> Result<Text, NoMemory> {
        let mut text = Text::new();
        text.push(units)?;
        Ok(text)
    }

    /// The text that `fill` writes into its argument, `room` units and one behind them. It
    /// answers how many there are without a NUL.
    pub fn filled(room: usize, fill: impl FnOnce(GuestSlice<u16>) -> usize) -> Result<Text, NoMemory> {
        let mut units = zeros(room + 1)?;
        let n = fill(GuestSlice::new(start_of_mut(&mut units), room)).min(room);
        units[n] = 0;
        units.truncate(n + 1);
        Ok(Text(units))
    }

    /// Append `units`.
    pub fn push(&mut self, units: impl IntoIterator<Item = u16>) -> Result<(), NoMemory> {
        let units = units.into_iter();
        self.0.try_reserve(units.size_hint().0 + 1).map_err(|_| NoMemory)?;
        self.0.pop();
        for u in units {
            if self.0.try_reserve(2).is_err() {
                self.0.push(0);
                return Err(NoMemory);
            }
            self.0.push(u);
        }
        self.0.push(0);
        Ok(())
    }

    /// The units, without the NUL.
    pub fn units(&self) -> &[u16] {
        self.0.split_last().map_or(&[], |(_, units)| units)
    }

    pub fn is_empty(&self) -> bool {
        self.units().is_empty()
    }

    /// Where the text is, for a function that does not write to it.
    pub fn ptr(&self) -> GuestPtr<u16> {
        self.from(0)
    }

    /// Where the text after its first `n` units is.
    pub fn from(&self, n: usize) -> GuestPtr<u16> {
        self.0.get(n..).filter(|rest| !rest.is_empty()).map_or_else(|| start_of(&[0u16]), start_of)
    }

    /// The bytes with the NUL.
    pub fn byte_len(&self) -> usize {
        2 * (self.units().len() + 1)
    }

    /// What is before the first NUL in it.
    pub fn up_to_nul(mut self) -> Text {
        let n = self.units().iter().position(|&u| u == 0);
        if let Some(n) = n {
            self.0.truncate(n + 1);
        }
        self
    }
}

/// For the crate `shell`, which looks at texts by unit.
impl shell::text::Text for Text {
    fn at(&self, i: usize) -> u16 {
        self.0.get(i).copied().unwrap_or(0)
    }

    fn len(&self) -> usize {
        self.units().len()
    }
}

/// What came of writing a text for the program.
#[derive(Clone, Copy, Debug)]
pub struct Put {
    /// The units there, without the NUL.
    pub len: usize,
    /// The units that the whole text has, without the NUL.
    pub all: usize,
}

impl Put {
    pub fn is_whole(&self) -> bool {
        self.len == self.all
    }
}

/// A unit of a text: a byte of an ANSI one, or 16 bits.
pub trait Unit: Pod + PartialEq + Into<u16> {
    const NUL: Self;
    const WIDE: bool;
    /// `c`, which fits: ASCII, or what [`shell::text::Text::at`] gave of such a text.
    fn of(c: u16) -> Self;
    /// The units of the text at `p`, without the NUL. NULL faults.
    fn measure(p: GuestPtr<Self>) -> GuestSlice<Self>;
    /// The text in UTF-16.
    fn copied(text: GuestSlice<Self>) -> Result<Text, NoMemory>;
    /// `text` in this width: `f` gets it.
    fn made<R>(text: &[u16], f: impl FnOnce(&[Self]) -> R) -> Result<R, NoMemory>;
    /// How many of the units of `text` fit into `room` without cutting a character.
    fn fitting(text: &[Self], room: usize) -> usize;
}

/// The text at `p`, unless it is NULL.
pub fn optional<T: Unit>(p: GuestPtr<T>) -> Option<GuestSlice<T>> {
    (!p.is_null()).then(|| T::measure(p))
}

/// The units of a text as they are, a byte as a number.
pub fn numbers<T: Unit>(text: GuestSlice<T>) -> impl Iterator<Item = u16> {
    text.iter().map(Into::into)
}

/// A copy of a text that need not be.
pub fn copied<T: Unit>(text: Option<GuestSlice<T>>) -> Result<Option<Text>, NoMemory> {
    text.map(T::copied).transpose()
}

/// The address of a text that need not be.
pub fn at(text: &Option<Text>) -> GuestPtr<u16> {
    text.as_ref().map_or(GuestPtr::null(), Text::ptr)
}

/// `text` with a NUL at `to`, cut to its `room` units, of which there is at least one.
pub fn put<T: Unit>(text: &[u16], to: GuestPtr<T>, room: usize) -> Result<Put, NoMemory> {
    T::made(text, |units| {
        let len = T::fitting(units, room - 1);
        GuestSlice::new(to, len).copy_from(&units[..len]);
        to.add(len).write(T::NUL);
        Put { len, all: units.len() }
    })
}

/// [`put`] of a text that is not needed after it, also when `to` is bad.
pub fn put_last<T: Unit>(text: Text, to: GuestPtr<T>, room: usize) -> Result<Put, NoMemory> {
    keeping(text, |text| put(text.units(), to, room)).1
}

/// `text` in COM task memory, in the wanted width.
pub fn task_text<T: Unit>(text: &[u16]) -> Result<CoTaskBlock, NoMemory> {
    T::made(text, |units| {
        let block = CoTaskBlock::new((size_of::<T>() * (units.len() + 1)) as u64).ok_or(NoMemory)?;
        let to = block.ptr::<T>();
        GuestSlice::new(to, units.len()).copy_from(units);
        to.add(units.len()).write(T::NUL);
        Ok(block)
    })?
}

impl Unit for u16 {
    const NUL: u16 = 0;
    const WIDE: bool = true;

    fn of(c: u16) -> u16 {
        c
    }

    fn measure(p: GuestPtr<u16>) -> GuestSlice<u16> {
        ptr::wide_str(p)
    }

    fn copied(text: GuestSlice<u16>) -> Result<Text, NoMemory> {
        Text::filled(text.len(), |to| {
            ptr::put(to.ptr(), text);
            text.len()
        })
    }

    fn made<R>(text: &[u16], f: impl FnOnce(&[u16]) -> R) -> Result<R, NoMemory> {
        Ok(f(text))
    }

    fn fitting(text: &[u16], room: usize) -> usize {
        text.len().min(room)
    }
}

/// The bytes that need no memory of the heap.
const SHORT: usize = 128;

impl Unit for u8 {
    const NUL: u8 = 0;
    const WIDE: bool = false;

    fn of(c: u16) -> u8 {
        c as u8
    }

    fn measure(p: GuestPtr<u8>) -> GuestSlice<u8> {
        ptr::ansi_str(p)
    }

    fn copied(text: GuestSlice<u8>) -> Result<Text, NoMemory> {
        // No byte becomes more than one unit.
        let len = i32::try_from(text.len()).map_err(|_| NoMemory)?;
        Text::filled(text.len(), |to| match len {
            0 => 0,
            _ => k::MultiByteToWideChar(CP_ACP, 0, text.ptr(), len, to.ptr(), len).max(0) as usize,
        })
    }

    fn made<R>(text: &[u16], f: impl FnOnce(&[u8]) -> R) -> Result<R, NoMemory> {
        // ASCII is the same in every code page of a process.
        if text.len() <= SHORT && text.iter().all(|&c| c < 0x80) {
            let mut bytes = [0u8; SHORT];
            bytes.iter_mut().zip(text).for_each(|(b, &c)| *b = c as u8);
            return Ok(f(&bytes[..text.len()]));
        }
        let bytes = narrowed(text)?;
        Ok(keeping(bytes, |bytes| f(bytes)).1)
    }

    fn fitting(text: &[u8], room: usize) -> usize {
        if text.len() <= room {
            return text.len();
        }
        cut(|i| text[i], text.len(), room, char_len)
    }
}

/// The bytes of the character that begins with `b` in the ANSI code page.
pub fn char_len(b: u8) -> usize {
    match b {
        0..0x80 => 1,
        _ if k::GetACP() == CP_UTF8 => match b {
            0xF0.. => 4,
            0xE0.. => 3,
            0xC0.. => 2,
            _ => 1,
        },
        _ => 1 + usize::from(k::IsDBCSLeadByte(b) != 0),
    }
}

/// `text` in the ANSI code page, without a NUL.
pub fn narrowed(text: &[u16]) -> Result<Vec<u8, ProcessHeap>, NoMemory> {
    let len = i32::try_from(text.len()).map_err(|_| NoMemory)?;
    let none = GuestPtr::null();
    let convert = |to: GuestPtr<u8>, room: i32| match len {
        0 => 0,
        _ => k::WideCharToMultiByte(CP_ACP, 0, start_of(text), len, to, room, none, none.cast()).max(0),
    };
    let need = convert(none, 0);
    let mut bytes = zeros(need as usize)?;
    convert(start_of_mut(&mut bytes), need);
    Ok(bytes)
}

/// The bytes of a character of one or two units, and how many there are.
pub fn narrow_char(units: &[u16]) -> ([u8; 8], usize) {
    let mut bytes = [0; 8];
    let none = GuestPtr::null();
    let (from, len) = (start_of(units), units.len() as i32);
    let n = k::WideCharToMultiByte(CP_ACP, 0, from, len, start_of_mut(&mut bytes), 8, none, none.cast());
    (bytes, n.max(0) as usize)
}

/// The units of a character of up to four bytes, and how many there are: one for each byte
/// when they are no character.
pub fn widened(bytes: &[u8]) -> ([u16; 4], usize) {
    let mut units = [0; 4];
    let (to, room) = (start_of_mut(&mut units), units.len() as i32);
    let n = k::MultiByteToWideChar(CP_ACP, 0, start_of(bytes), bytes.len() as i32, to, room);
    (units, n.max(0) as usize)
}

/// A NUL-terminated text of the program's that a function changes where it is.
pub struct InPlace<T>(pub GuestPtr<T>);

impl<T: Unit> shell::text::Text for InPlace<T> {
    fn at(&self, i: usize) -> u16 {
        self.0.add(i).read().into()
    }
}

impl<T: Unit> TextMut for InPlace<T> {
    fn put(&mut self, i: usize, c: u16) {
        self.0.add(i).write(T::of(c));
    }
}

/// The system's tables of single letters: a final sigma, a micro sign and a dotless i
/// have no other case in them (run C44).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    Upper,
    Lower,
}

/// The letter `c` in `case`.
pub fn letter(c: u16, case: Case) -> u16 {
    if let Ok(b @ 0..0x80) = u8::try_from(c) {
        return u16::from(match case {
            Case::Upper => b.to_ascii_uppercase(),
            Case::Lower => b.to_ascii_lowercase(),
        });
    }
    match case {
        Case::Upper => k::RtlUpcaseUnicodeChar(c),
        Case::Lower => k::RtlDowncaseUnicodeChar(c),
    }
}

/// A unit of a text of `T`s in `case`: a byte's through its character in the code page,
/// and as it is when that has no such byte.
pub fn mapped<T: Unit>(case: Case) -> impl Fn(u16) -> u16 {
    move |c| {
        if T::WIDE || c < 0x80 {
            return letter(c, case);
        }
        let ([unit, ..], 1) = widened(&[c as u8]) else { return c };
        let changed = letter(unit, case);
        // `?` stands for a character that the code page lacks.
        match narrow_char(&[changed]) {
            (bytes, 1) if bytes[0] != b'?' => bytes[0].into(),
            _ => c,
        }
    }
}
