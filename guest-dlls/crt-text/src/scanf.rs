//! `scanf` from the caller's string: `crt::scanf` over guest memory (D106,
//! D183).

use core::cell::Cell;

use crt::scanf::{self, Config, EOF, Scan};
use guest_common::ptr::{self, GuestPtr, GuestSlice, VaList};

use crate::{Crt, invalid, locale};

/// The `va_list` and the stores, shared by every input.
pub struct Args {
    pub va: VaList,
}

impl Args {
    pub fn new(va: u64) -> Args {
        Args { va: VaList::new(va) }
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

/// [`mb_to_wide`] in CRT state `st`'s locale (D890).
pub fn mb_to_wide_in(st: impl Crt, bytes: &[u8]) -> Option<(u16, usize)> {
    // A character outside the BMP is not one `wchar_t`.
    match locale::mb_to_wide_in(st, bytes)? {
        (u, 1, used) => Some((u[0], used)),
        _ => None,
    }
}

/// [`wide_to_mb`] in CRT state `st`'s locale (D890).
pub fn wide_to_mb_in(st: impl Crt, c: u16) -> Option<([u8; 4], usize)> {
    locale::wide_to_mb_in(st, u32::from(c))
}

/// A format string in guest memory: `wide` units or bytes, read no
/// further than the NUL.
pub struct Format {
    pub addr: u64,
    pub wide: bool,
}

impl Format {
    pub fn at(&self, i: usize) -> u32 {
        if self.wide {
            u32::from(GuestPtr::<u16>::new(self.addr).add(i).read())
        } else {
            u32::from(GuestPtr::<u8>::new(self.addr).add(i).read())
        }
    }
}

/// A string input of `len` units (or NUL-terminated), converted in `st`'s
/// locale. `nul_counts`: a NUL among the `len` is the last character, not the end.
pub struct StrScan<S: Crt> {
    st: S,
    fmt: Format,
    fmt_end: Cell<usize>,
    input: u64,
    len: Cell<usize>,
    nul_counts: bool,
    args: Args,
}

impl<S: Crt> StrScan<S> {
    fn unit(&self, i: usize) -> u32 {
        if self.fmt.wide {
            u32::from(GuestPtr::<u16>::new(self.input).add(i).read())
        } else {
            u32::from(GuestPtr::<u8>::new(self.input).add(i).read())
        }
    }
}

/// The format unit at `i`, remembering where the NUL is so nothing past
/// it is read.
pub fn fmt_at(fmt: &Format, end: &Cell<usize>, i: usize) -> u32 {
    if i >= end.get() {
        return 0;
    }
    let c = fmt.at(i);
    if c == 0 {
        end.set(i);
    }
    c
}

impl<S: Crt> Scan for StrScan<S> {
    const X86: bool = cfg!(target_arch = "x86");
    const OLD_FLOATS: bool = S::LEGACY_FLOATS;
    const MSVCRT: bool = S::LEGACY_FLOATS;

    fn fmt(&self, i: usize) -> u32 {
        fmt_at(&self.fmt, &self.fmt_end, i)
    }
    fn input(&self, i: usize) -> Option<u32> {
        if i >= self.len.get() {
            return None;
        }
        match self.unit(i) {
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
    fn mb_to_wide(&self, bytes: &[u8]) -> Option<(u16, usize)> {
        mb_to_wide_in(self.st, bytes)
    }
    fn wide_to_mb(&self, c: u16) -> Option<([u8; 4], usize)> {
        wide_to_mb_in(self.st, c)
    }
}

/// msvcrt's functions with a count take the NUL for a character when the count
/// includes it (native run 52106714478, D1418); that they read nothing after it is
/// ours.
pub fn common_vsscanf<S: Crt>(st: S, cfg: Config, input: u64, count: u64, format: u64, va: u64) -> i32 {
    if input == 0 || format == 0 || count == 0 {
        return invalid::fail_in(st, EOF);
    }
    let mut s = StrScan {
        st,
        fmt: Format { addr: format, wide: cfg.wide },
        fmt_end: Cell::new(usize::MAX),
        input,
        len: Cell::new(usize::try_from(count).unwrap_or(usize::MAX)),
        nul_counts: S::LEGACY_TEXT && count != u64::MAX,
        args: Args::new(va),
    };
    scanf::scan_with(&mut s, cfg).result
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
    fn give_back(&self, reads: impl DoubleEndedIterator<Item = Read>);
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
    /// The block, 0 for none, and the words it has room for.
    block: Cell<u64>,
    capacity: Cell<usize>,
    len: Cell<usize>,
}

impl<S: Crt> Window<S> {
    fn new(st: S) -> Window<S> {
        Window {
            st,
            inline: [const { Cell::new(0) }; INLINE],
            block: Cell::new(0),
            capacity: Cell::new(INLINE),
            len: Cell::new(0),
        }
    }

    fn words(&self) -> GuestSlice<u64> {
        GuestSlice::new(GuestPtr::new(self.block.get()), self.capacity.get())
    }

    fn get(&self, i: usize) -> Read {
        Read::unpack(if self.block.get() == 0 { self.inline[i].get() } else { self.words().get(i) })
    }

    /// Room for one more; false without memory.
    fn reserve(&self) -> bool {
        let (len, cap) = (self.len.get(), self.capacity.get());
        if len < cap {
            return true;
        }
        let Some(size) = cap.checked_mul(4 * size_of::<u64>()) else { return false };
        let new = self.st.alloc(size as u64, false);
        if new == 0 {
            return false;
        }
        let words = GuestSlice::<u64>::new(GuestPtr::new(new), 4 * cap);
        for i in 0..len {
            words.set(i, self.get(i).pack());
        }
        self.release();
        self.block.set(new);
        self.capacity.set(4 * cap);
        true
    }

    /// Append `read`; [`Window::reserve`] made the room.
    fn push(&self, read: Read) {
        self.set(self.len.get(), read);
        self.len.set(self.len.get() + 1);
    }

    fn set(&self, i: usize, read: Read) {
        if self.block.get() == 0 {
            self.inline[i].set(read.pack());
        } else {
            self.words().set(i, read.pack());
        }
    }

    fn release(&self) {
        let block = self.block.replace(0);
        if block != 0 {
            self.st.free(block);
        }
    }
}

impl<S: Crt> Drop for Window<S> {
    fn drop(&mut self) {
        self.release();
    }
}

/// A scan of a source. `window` holds the characters from absolute index
/// `start`.
struct SourceScan<'a, S: Crt, I: Source> {
    st: S,
    fmt: Format,
    fmt_end: Cell<usize>,
    source: &'a I,
    args: Args,
    window: Window<S>,
    start: usize,
    ended: Cell<bool>,
}

impl<S: Crt, I: Source> SourceScan<'_, S, I> {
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

impl<S: Crt, I: Source> Scan for SourceScan<'_, S, I> {
    const X86: bool = cfg!(target_arch = "x86");
    const OLD_FLOATS: bool = S::LEGACY_FLOATS;
    const MSVCRT: bool = S::LEGACY_FLOATS;

    fn fmt(&self, i: usize) -> u32 {
        fmt_at(&self.fmt, &self.fmt_end, i)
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
    fn mb_to_wide(&self, bytes: &[u8]) -> Option<(u16, usize)> {
        mb_to_wide_in(self.st, bytes)
    }
    fn wide_to_mb(&self, c: u16) -> Option<([u8; 4], usize)> {
        wide_to_mb_in(self.st, c)
    }
}

/// Scan `source` by `format` (`cfg.wide` units) into the arguments at `va`,
/// in `st`'s locale, and give back what was not consumed.
pub fn scan_source<S: Crt, I: Source>(st: S, cfg: Config, source: &I, format: u64, va: u64) -> i32 {
    let mut s = SourceScan {
        st,
        fmt: Format { addr: format, wide: cfg.wide },
        fmt_end: Cell::new(usize::MAX),
        source,
        args: Args::new(va),
        window: Window::new(st),
        start: 0,
        ended: Cell::new(false),
    };
    let r = crt::scanf::scan_with(&mut s, cfg);
    let len = s.window.len.get();
    let keep = r.consumed.saturating_sub(s.start).min(len);
    source.give_back((keep..len).map(|i| s.window.get(i)));
    r.result
}
