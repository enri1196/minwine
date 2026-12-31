//! `scanf` from the caller's string: `crt::scanf` over guest memory (D106,
//! D183).

use core::cell::Cell;

use crt::locale::Locale;
use crt::scanf::{self, Config, EOF, Scan};
use guest_common::ptr::{self, GuestPtr, GuestSlice, VaList};

use crate::block::Block;
use crate::printf::VaPtr;
use crate::unit::{Unit, length_within};
use crate::{Crt, errno, invalid, locale};

/// The `va_list` and the stores, shared by every input.
pub struct Args {
    pub va: VaList,
}

impl Args {
    pub fn new(va: VaPtr) -> Args {
        Args { va: VaList::new(va.addr()) }
    }

    pub fn arg(&mut self) -> u64 {
        self.va.arg()
    }
}

pub fn store(addr: u64, value: u64, size: usize) {
    match size {
        1 => ptr::write_u8(addr, value as u8),
        2 => ptr::write_u16(addr, value as u16),
        4 => ptr::write_u32(addr, value as u32),
        _ => ptr::write_u64(addr, value),
    }
}

/// [`mb_to_wide`] in CRT state `st`'s locale (D890). ucrtbase's scanner converts the
/// character, unlike `mbtowc`, but stores its first byte as a signed `char`, with `EILSEQ`
/// when it is none; a lead byte of UTF-8 takes the byte after it along (native runs C15
/// and C16).
pub fn mb_to_wide_in<S: Crt>(st: S, bytes: &[u8]) -> Option<(u16, usize)> {
    let ctype = locale::state_in(st).get(2);
    if !S::LEGACY_TEXT {
        let &byte = bytes.first()?;
        let taken = if ctype == Locale::Utf8 && matches!(byte, 0xc2..=0xf4) { bytes.len().min(2) } else { 1 };
        if locale::mb_to_wide_at(ctype, &bytes[..taken]).is_none() {
            errno::set_in(st, errno::EILSEQ);
        }
        return Some((byte as i8 as u16, taken));
    }
    // A character outside the BMP is not one `wchar_t`.
    match locale::mb_to_wide_at(ctype, bytes)? {
        (u, 1, used) => Some((u[0], used)),
        _ => None,
    }
}

/// [`wide_to_mb`] in CRT state `st`'s locale (D890).
pub fn wide_to_mb_in(st: impl Crt, c: u16) -> Option<([u8; 4], usize)> {
    locale::wide_to_mb_in(st, u32::from(c))
}

/// What stays of a character that the locale has not, with `EILSEQ`. In "C" Windows
/// writes five bytes 0 (`MB_LEN_MAX`) and here it is one: the others can lie past the
/// program's variable.
fn substitute_in(st: impl Crt) -> Option<u8> {
    errno::set_in(st, errno::EILSEQ);
    Some(locale::substitute(locale::state_in(st).get(2)).unwrap_or(0))
}

/// A text of either width, so that the DLL has the scanner once and not for each.
#[derive(Clone, Copy)]
enum Text {
    Narrow(GuestPtr<u8>),
    Wide(GuestPtr<u16>),
}

impl Text {
    fn new<U: Unit>(text: GuestPtr<U>) -> Text {
        if U::WIDE { Text::Wide(text.cast()) } else { Text::Narrow(text.cast()) }
    }

    /// Unit `i`.
    fn unit(self, i: usize) -> u32 {
        match self {
            Text::Narrow(text) => text.add(i).read().into(),
            Text::Wide(text) => text.add(i).read().into(),
        }
    }

    fn is_wide(self) -> bool {
        matches!(self, Text::Wide(_))
    }
}

/// The format of a scan.
struct Format {
    text: Text,
    /// Where its NUL is, once that was read: nothing past it is.
    end: Cell<usize>,
}

impl Format {
    fn new(text: Text) -> Format {
        Format { text, end: Cell::new(usize::MAX) }
    }

    fn unit(&self, i: usize) -> u32 {
        if i >= self.end.get() {
            return 0;
        }
        let c = self.text.unit(i);
        if c == 0 {
            self.end.set(i);
        }
        c
    }
}

/// A string input of `len` units (or NUL-terminated), converted in `st`'s
/// locale. `nul_counts`: a NUL among the `len` is the last character, not the end.
struct StrScan<S: Crt> {
    st: S,
    format: Format,
    input: Text,
    len: Cell<usize>,
    nul_counts: bool,
    args: Args,
}

impl<S: Crt> Scan for StrScan<S> {
    const X86: bool = cfg!(target_arch = "x86");
    const OLD_FLOATS: bool = S::LEGACY_FLOATS;
    const MSVCRT: bool = S::LEGACY_FLOATS;

    fn fmt(&self, i: usize) -> u32 {
        self.format.unit(i)
    }
    fn input(&self, i: usize) -> Option<u32> {
        if i >= self.len.get() {
            return None;
        }
        match self.input.unit(i) {
            0 if self.nul_counts => {
                self.len.set(i + 1);
                Some(0)
            }
            0 => None,
            u => Some(u),
        }
    }
    fn arg(&mut self) -> u64 {
        self.args.arg()
    }
    fn store(&mut self, addr: u64, value: u64, size: usize) {
        store(addr, value, size)
    }
    fn no_room(&mut self) {
        errno::set_in(self.st, errno::ENOMEM);
    }
    fn out_of_range(&mut self) {
        errno::set_in(self.st, errno::ERANGE);
    }
    fn mb_to_wide(&self, bytes: &[u8]) -> Option<(u16, usize)> {
        mb_to_wide_in(self.st, bytes)
    }
    fn wide_to_mb(&self, c: u16) -> Option<([u8; 4], usize)> {
        wide_to_mb_in(self.st, c)
    }
    fn substitute(&self) -> Option<u8> {
        substitute_in(self.st)
    }
}

/// msvcrt's functions with a count take the NUL for a character when the count
/// includes it (native run 52106714478, D1418); that they read nothing after it is
/// ours.
pub fn common_vsscanf<S: Crt, U: Unit>(
    st: S,
    cfg: Config,
    input: GuestPtr<U>,
    count: usize,
    format: GuestPtr<U>,
    va: VaPtr,
) -> i32 {
    if input.is_null() || format.is_null() {
        return invalid::fail_in(st, EOF);
    }
    if count == 0 {
        // No invalid parameter (native run C13).
        return EOF;
    }
    let nul_counts = S::LEGACY_TEXT && count != usize::MAX;
    let count = if count == usize::MAX { length_ahead(input) } else { count };
    scan_text(st, cfg, Text::new(input), count, nul_counts, Text::new(format), va)
}

/// The most units of a text whose end is looked for before a scan.
const LOOKED_AT: usize = 256;

/// The length of `text`, which Windows takes before it scans: a text without an end raises with
/// nothing stored (native run E5). It takes that of the whole text, so that a long one that a
/// program reads piece by piece takes the square of its length; here the end is looked for near
/// the start only, and found by the scan if it is further away (`usize::MAX`, D1646). Within one
/// page no end can be missing.
fn length_ahead<U: Unit>(text: GuestPtr<U>) -> usize {
    let place = text.addr() % 0x1000; // raw-address: where in its page the text begins
    if place + (LOOKED_AT * size_of::<U>()) as u64 <= 0x1000 {
        return usize::MAX;
    }
    Some(length_within(text, LOOKED_AT)).filter(|&n| n < LOOKED_AT).unwrap_or(usize::MAX)
}

fn scan_text<S: Crt>(st: S, cfg: Config, input: Text, count: usize, nul_counts: bool, format: Text, va: VaPtr) -> i32 {
    let mut s =
        StrScan { st, format: Format::new(format), input, len: Cell::new(count), nul_counts, args: Args::new(va) };
    scanf::scan_with(&mut s, Config { wide: input.is_wide(), ..cfg }).result
}

/// One character of a [`Source`]: the unit the scanner sees and the bytes it
/// was read from, to give them back.
#[derive(Clone, Copy, Default)]
pub struct Read {
    pub unit: u32,
    pub bytes: [u8; 4],
    pub len: u8,
}

/// Input that is read one character at a time: a stream, or the console.
pub trait Source {
    /// The next character; `None` ends the input for this scan.
    fn next(&self) -> Option<Read>;
    /// Take back characters that were read but not consumed, in the order
    /// they were read.
    fn give_back(&self, reads: &mut dyn DoubleEndedIterator<Item = Read>);
}

impl Read {
    /// In one word: `unit` is a byte or a UTF-16 unit.
    fn pack(self) -> u64 {
        u64::from(u32::from_le_bytes(self.bytes)) | u64::from(self.unit as u16) << 32 | u64::from(self.len) << 48
    }
    fn unpack(v: u64) -> Read {
        Read { unit: u32::from((v >> 32) as u16), bytes: (v as u32).to_le_bytes(), len: (v >> 48) as u8 }
    }
}

/// The characters a [`Window`] has room for without the heap.
const INLINE: usize = 32;

/// The characters read and not yet committed, as [`Read::pack`]'s words. They
/// are as many as the longest number, or, in a secure function, the longest
/// text, so the window grows: past [`INLINE`] into a block of `st`'s heap.
struct Window<S: Crt> {
    st: S,
    inline: [Cell<u64>; INLINE],
    /// The block, NULL for none, and the words it has room for.
    block: Cell<GuestPtr<u64>>,
    capacity: Cell<usize>,
    len: Cell<usize>,
}

impl<S: Crt> Window<S> {
    fn new(st: S) -> Window<S> {
        Window {
            st,
            inline: [const { Cell::new(0) }; INLINE],
            block: Cell::new(GuestPtr::null()),
            capacity: Cell::new(INLINE),
            len: Cell::new(0),
        }
    }

    fn words(&self) -> GuestSlice<u64> {
        GuestSlice::new(self.block.get(), self.capacity.get())
    }

    fn get(&self, i: usize) -> Read {
        Read::unpack(if self.block.get().is_null() { self.inline[i].get() } else { self.words().get(i) })
    }

    /// Room for one more; false without memory.
    fn reserve(&self) -> bool {
        let (len, cap) = (self.len.get(), self.capacity.get());
        if len < cap {
            return true;
        }
        let Some(new) = Block::new(self.st, 4 * cap) else { return false };
        let words = GuestSlice::new(new.ptr(), 4 * cap);
        for i in 0..len {
            words.set(i, self.get(i).pack());
        }
        self.release();
        self.block.set(new.into_raw());
        self.capacity.set(4 * cap);
        true
    }

    /// Append `read`; [`Window::reserve`] made the room.
    fn push(&self, read: Read) {
        self.set(self.len.get(), read);
        self.len.set(self.len.get() + 1);
    }

    fn set(&self, i: usize, read: Read) {
        if self.block.get().is_null() {
            self.inline[i].set(read.pack());
        } else {
            self.words().set(i, read.pack());
        }
    }

    fn release(&self) {
        self.st.free(self.block.replace(GuestPtr::null()).cast());
    }
}

impl<S: Crt> Drop for Window<S> {
    fn drop(&mut self) {
        self.release();
    }
}

/// A scan of a source. `window` holds the characters from absolute index
/// `start`.
struct SourceScan<'a, S: Crt> {
    st: S,
    format: Format,
    source: &'a dyn Source,
    args: Args,
    window: Window<S>,
    start: usize,
    ended: Cell<bool>,
}

impl<S: Crt> SourceScan<'_, S> {
    /// One more character in `window`; false at the end of the input, and,
    /// with `ENOMEM`, when the heap has no room for it.
    fn fill(&self) -> bool {
        if self.ended.get() {
            return false;
        }
        if !self.window.reserve() {
            self.ended.set(true);
            return false;
        }
        let Some(read) = self.source.next() else {
            self.ended.set(true);
            return false;
        };
        self.window.push(read);
        true
    }
}

impl<S: Crt> Scan for SourceScan<'_, S> {
    const X86: bool = cfg!(target_arch = "x86");
    const OLD_FLOATS: bool = S::LEGACY_FLOATS;
    const MSVCRT: bool = S::LEGACY_FLOATS;

    fn fmt(&self, i: usize) -> u32 {
        self.format.unit(i)
    }
    fn input(&self, i: usize) -> Option<u32> {
        let k = i.checked_sub(self.start)?;
        while k >= self.window.len.get() {
            if !self.fill() {
                return None;
            }
        }
        Some(self.window.get(k).unit)
    }
    fn arg(&mut self) -> u64 {
        self.args.arg()
    }
    fn store(&mut self, addr: u64, value: u64, size: usize) {
        store(addr, value, size)
    }
    fn commit(&mut self, i: usize) {
        // Usual: nothing is read ahead, and all the room is free again.
        // Otherwise the committed characters go once they are as many as the
        // others, so that moving those costs no more than reading them did.
        let len = self.window.len.get();
        let used = i.saturating_sub(self.start).min(len);
        if used == len || used >= (len - used).max(INLINE / 2) {
            for k in used..len {
                self.window.set(k - used, self.window.get(k));
            }
            self.window.len.set(len - used);
            self.start += used;
        }
    }
    fn no_room(&mut self) {
        errno::set_in(self.st, errno::ENOMEM);
    }
    fn out_of_range(&mut self) {
        errno::set_in(self.st, errno::ERANGE);
    }
    fn mb_to_wide(&self, bytes: &[u8]) -> Option<(u16, usize)> {
        mb_to_wide_in(self.st, bytes)
    }
    fn wide_to_mb(&self, c: u16) -> Option<([u8; 4], usize)> {
        wide_to_mb_in(self.st, c)
    }
    fn substitute(&self) -> Option<u8> {
        substitute_in(self.st)
    }
}

/// Scan `source` by `format` into the arguments at `va`,
/// in `st`'s locale, and give back what was not consumed.
pub fn scan_source<U: Unit>(st: impl Crt, cfg: Config, source: &dyn Source, format: GuestPtr<U>, va: VaPtr) -> i32 {
    scan_input(st, cfg, source, Text::new(format), va)
}

fn scan_input<S: Crt>(st: S, cfg: Config, source: &dyn Source, format: Text, va: VaPtr) -> i32 {
    let mut s = SourceScan {
        st,
        format: Format::new(format),
        source,
        args: Args::new(va),
        window: Window::new(st),
        start: 0,
        ended: Cell::new(false),
    };
    let r = scanf::scan_with(&mut s, Config { wide: format.is_wide(), ..cfg });
    let len = s.window.len.get();
    let keep = r.consumed.saturating_sub(s.start).min(len);
    source.give_back(&mut (keep..len).map(|i| s.window.get(i)));
    r.result
}
