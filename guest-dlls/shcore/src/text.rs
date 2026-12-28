//! ANSI and UTF-16 texts of the program's (M11, D1324, D1466).
//!
//! A text is measured before it is copied, and the copy goes by that length: another
//! thread may write to it meanwhile. Whoever copies two of them measures both first,
//! so that a bad address faults before there is a copy to lose.

use com::hr;
use guest_common::heap::{Block, Family, Process};
use shell::text::cut;

use crate::imports::{self as k, CoTaskBlock, CoTaskMem, HeapBlock, HeapImports};
use crate::ptr::{self, GuestPtr, GuestSlice, Pod, keeping};
use crate::widths;

const CP_ACP: u32 = 0;
const CP_UTF8: u32 = 65001;

/// A unit of a text: a byte of an ANSI one, or 16 bits.
pub trait Unit: Pod + PartialEq {
    const NUL: Self;
    /// The units of the text at `p`, without the NUL. NULL faults.
    fn measure(p: GuestPtr<Self>) -> GuestSlice<Self>;
    /// The text in UTF-16; `None` without memory.
    fn copied<F: Family>(text: GuestSlice<Self>) -> Option<Text<F>>;
    /// How many of the units of `text` fit into `room` without cutting a character.
    fn fitting(text: GuestSlice<Self>, room: usize) -> usize;
}

/// The text at `p`, unless it is NULL.
pub fn optional<T: Unit>(p: GuestPtr<T>) -> Option<GuestSlice<T>> {
    (!p.is_null()).then(|| T::measure(p))
}

/// A UTF-16 text of shcore's own, or for the program, in a block of `F`.
pub struct Text<F: Family = Process<HeapImports>> {
    block: Block<F>,
    /// The units before the NUL.
    len: usize,
}

impl<F: Family> Text<F> {
    /// The text of `len` units, at most, that `fill` puts into its argument; it
    /// answers how many there are.
    fn new(len: usize, fill: impl FnOnce(GuestSlice<u16>) -> usize) -> Option<Text<F>> {
        let block = Block::<F>::new(2 * (len as u64 + 1))?;
        let len = fill(GuestSlice::new(block.ptr(), len)).min(len);
        block.ptr::<u16>().add(len).write(0);
        Some(Text { block, len })
    }

    pub fn ptr(&self) -> GuestPtr<u16> {
        self.block.ptr()
    }

    /// The units, without the NUL.
    pub fn units(&self) -> GuestSlice<u16> {
        GuestSlice::new(self.ptr(), self.len)
    }

    /// With the NUL.
    pub fn byte_len(&self) -> usize {
        2 * (self.len + 1)
    }

    /// Hand the block to the program, which frees it.
    pub fn into_ptr(self) -> GuestPtr<u16> {
        self.block.into_ptr()
    }
}

/// For the crate `shell`, which looks at texts by unit.
impl<F: Family> shell::text::Text for Text<F> {
    fn at(&self, i: usize) -> u16 {
        if i < self.len { self.units().get(i) } else { 0 }
    }
}

/// The address of a text that need not be.
pub fn at(text: &Option<Text>) -> GuestPtr<u16> {
    text.as_ref().map_or(GuestPtr::null(), Text::ptr)
}

/// A copy of a text that need not be; `Err` without memory.
pub fn copied<T: Unit>(text: Option<GuestSlice<T>>) -> Result<Option<Text>, NoMemory> {
    text.map(|t| T::copied(t).ok_or(NoMemory)).transpose()
}

pub struct NoMemory;

impl Unit for u16 {
    const NUL: u16 = 0;

    fn measure(p: GuestPtr<u16>) -> GuestSlice<u16> {
        ptr::wide_str(p)
    }

    fn copied<F: Family>(text: GuestSlice<u16>) -> Option<Text<F>> {
        Text::new(text.len(), |to| {
            ptr::put(to.ptr(), text);
            text.len()
        })
    }

    fn fitting(text: GuestSlice<u16>, room: usize) -> usize {
        text.len().min(room)
    }
}

impl Unit for u8 {
    const NUL: u8 = 0;

    fn measure(p: GuestPtr<u8>) -> GuestSlice<u8> {
        ptr::ansi_str(p)
    }

    fn copied<F: Family>(text: GuestSlice<u8>) -> Option<Text<F>> {
        // No byte becomes more than one unit.
        let len = i32::try_from(text.len()).ok()?;
        Text::new(text.len(), |to| match len {
            0 => 0,
            _ => k::MultiByteToWideChar(CP_ACP, 0, text.ptr(), len, to.ptr(), len).max(0) as usize,
        })
    }

    fn fitting(text: GuestSlice<u8>, room: usize) -> usize {
        if text.len() <= room {
            return text.len();
        }
        let utf8 = k::GetACP() == CP_UTF8;
        let width = |b: u8| match b {
            0..0x80 => 1,
            _ if utf8 => match b {
                0xF0.. => 4,
                0xE0.. => 3,
                0xC0.. => 2,
                _ => 1,
            },
            _ => 1 + usize::from(k::IsDBCSLeadByte(b) != 0),
        };
        cut(|i| text.get(i), text.len(), room, width)
    }
}

/// `text` in ANSI, without a NUL: the block and the bytes in it.
fn narrowed(text: GuestSlice<u16>) -> Option<(HeapBlock, GuestSlice<u8>)> {
    // No code page has more than three bytes for a unit.
    let room = text.len().checked_mul(3)?;
    let (len, most) = (text.len() as i32, i32::try_from(room).ok()?);
    let block = HeapBlock::new(room as u64)?;
    let n = match len {
        0 => 0,
        _ => {
            let none = GuestPtr::null();
            k::WideCharToMultiByte(CP_ACP, 0, text.ptr(), len, block.ptr(), most, none, none.cast())
        }
    };
    let bytes = GuestSlice::new(block.ptr(), n.max(0) as usize);
    Some((block, bytes))
}

/// As much of `text` as `room` units hold with a NUL, and the NUL: the units
/// written.
fn fit<T: Unit>(text: GuestSlice<T>, to: GuestPtr<T>, room: usize) -> i32 {
    let n = T::fitting(text, room - 1);
    ptr::put(to, GuestSlice::new(text.ptr(), n));
    to.add(n).write(T::NUL);
    n as i32 + 1
}

/// The room at `to` as a number of units, unless it has none. Less than none leaves an
/// empty text there (run C40).
fn room_at<T: Unit>(to: GuestPtr<T>, room: i32) -> Option<usize> {
    if room < 0 {
        to.write(T::NUL);
    }
    usize::try_from(room).ok().filter(|&n| n != 0)
}

/// `SHAnsiToAnsi` and `SHUnicodeToUnicode` (runs C37 and C38): a text that is cut is
/// there and the answer is 0, and what is missing faults. No more of the text is
/// read than there is room for.
fn same_width<T: Unit>(from: GuestPtr<T>, to: GuestPtr<T>, room: i32) -> i32 {
    let Some(room) = room_at(to, room) else { return 0 };
    match (0..room).find(|&i| from.add(i).read_once() == T::NUL) {
        Some(len) => fit(GuestSlice::new(from, len), to, room),
        None => {
            fit(GuestSlice::new(from, room), to, room);
            0
        }
    }
}

/// `SHAnsiToUnicode` and `SHUnicodeToAnsi` (the same runs): a text that is cut
/// answers what is there, no text is an empty one, and without a target there is
/// nothing to do. `convert` makes the text and says where it is.
fn other_width<S: Unit, T: Unit, O>(
    from: GuestPtr<S>,
    to: GuestPtr<T>,
    room: i32,
    convert: impl FnOnce(GuestSlice<S>) -> Option<(O, GuestSlice<T>)>,
) -> i32 {
    if to.is_null() {
        return 0;
    }
    let Some(room) = room_at(to, room) else { return 0 };
    let Some(from) = optional(from) else {
        to.write(T::NUL);
        return 1;
    };
    let Some((made, text)) = convert(from) else { return 0 };
    keeping(made, |_| fit(text, to, room)).1
}

/// `int SHAnsiToAnsi(PCSTR pszSrc, PSTR pszDst, int cchBuf)`
#[unsafe(no_mangle)]
pub extern "system" fn SHAnsiToAnsi(from: GuestPtr<u8>, to: GuestPtr<u8>, room: i32) -> i32 {
    same_width(from, to, room)
}

/// `int SHUnicodeToUnicode(PCWSTR pwzSrc, PWSTR pwzDst, int cwchBuf)`
#[unsafe(no_mangle)]
pub extern "system" fn SHUnicodeToUnicode(from: GuestPtr<u16>, to: GuestPtr<u16>, room: i32) -> i32 {
    same_width(from, to, room)
}

/// `int SHAnsiToUnicode(PCSTR pszSrc, PWSTR pwszDst, int cwchBuf)`
#[unsafe(no_mangle)]
pub extern "system" fn SHAnsiToUnicode(from: GuestPtr<u8>, to: GuestPtr<u16>, room: i32) -> i32 {
    other_width(from, to, room, |text| {
        let wide: Text = u8::copied(text)?;
        let units = wide.units();
        Some((wide, units))
    })
}

/// `int SHUnicodeToAnsi(PCWSTR pwszSrc, PSTR pszDst, int cchBuf)`
#[unsafe(no_mangle)]
pub extern "system" fn SHUnicodeToAnsi(from: GuestPtr<u16>, to: GuestPtr<u8>, room: i32) -> i32 {
    other_width(from, to, room, narrowed)
}

/// `text` in the task memory of COM, for the program.
fn duplicate<T: Unit>(text: GuestPtr<T>, out: GuestPtr<GuestPtr<u16>>) -> u32 {
    out.write(GuestPtr::null());
    let Some(text) = optional(text) else { return hr::E_INVALIDARG };
    let Some(copy) = T::copied::<CoTaskMem>(text) else { return hr::E_OUTOFMEMORY };
    let copy = copy.into_ptr();
    ptr::give(out, copy, || drop(CoTaskBlock::from_ptr(copy)));
    hr::S_OK
}

widths! {
    /// `HRESULT SHStrDup(PCTSTR psz, PWSTR *ppwsz)`: no string is `E_INVALIDARG`
    /// (run C37).
    fn SHStrDupA/SHStrDupW(text: GuestPtr<T>, out: GuestPtr<GuestPtr<u16>>) -> u32 {
        duplicate(text, out)
    }
}
