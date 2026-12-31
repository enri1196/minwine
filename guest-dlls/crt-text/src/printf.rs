//! `printf` into the caller's buffer: `crt::printf` over guest memory (D106).

use crt::printf::{self, Config, Env, Error, LEGACY_VSPRINTF_NULL_TERMINATION, Out, STANDARD_SNPRINTF_BEHAVIOR};
use crt::secure;
use guest_common::ptr::{self, GuestPtr, PTR_BYTES, VaList, start_of};

use crate::errno::{self, EILSEQ, ERANGE};
use crate::unit::Unit;
use crate::{Crt, invalid, locale};

/// What a `va_list` points to: the arguments' slots, each of a pointer's size or
/// two of them (D1150), whose types only the format knows.
pub enum VaSlot {}

/// A `va_list`.
pub type VaPtr = GuestPtr<VaSlot>;

/// The arguments of a `printf` call at a `va_list`.
pub struct GuestEnv<S: Crt> {
    args: VaList,
    /// The `va_list`'s first slot, for positional parameters (D182).
    base: VaPtr,
    /// The CRT state whose locale converts `%ls`, `%S` and `%C` (D888, D890).
    st: S,
}

impl<S: Crt> GuestEnv<S> {
    /// The arguments at `va`, converted in CRT state `st`'s locale.
    pub fn new_in(st: S, va: VaPtr) -> GuestEnv<S> {
        GuestEnv { args: VaList::new(va.addr()), base: va, st }
    }
}

impl<S: Crt> Env for GuestEnv<S> {
    fn seek(&mut self, slot: usize) {
        self.args = VaList::new(self.base.addr() + PTR_BYTES * slot as u64);
    }
    // A `va_list` slot is a pointer's size (D1150).
    const X86: bool = cfg!(target_arch = "x86");
    const COUNTS_UNITS: bool = true;

    fn arg(&mut self) -> u64 {
        self.args.arg()
    }
    fn arg64(&mut self) -> u64 {
        self.args.arg64()
    }
    fn byte(&self, addr: u64) -> u8 {
        ptr::read_u8(addr)
    }
    fn unit(&self, addr: u64) -> u16 {
        ptr::read_u16(addr)
    }
    fn store(&mut self, addr: u64, value: u64, size: usize) {
        match size {
            1 => ptr::write_u8(addr, value as u8),
            2 => ptr::write_u16(addr, value as u16),
            4 => ptr::write_u32(addr, value as u32),
            _ => ptr::write_u64(addr, value),
        }
    }
    fn mb_to_wide(&self, bytes: &[u8]) -> Option<([u16; 2], usize, usize)> {
        locale::mb_to_wide_in(self.st, bytes)
    }
    fn wide_to_mb(&self, c: u32) -> Option<([u8; 4], usize)> {
        locale::wide_to_mb_in(self.st, c)
    }
    fn left_out(&self) -> bool {
        errno::set_in(self.st, EILSEQ);
        true
    }
    /// They clear `errno` (native run C34).
    fn converts(&self) {
        errno::set_in(self.st, 0);
    }
}

/// Copy `from`, which is not there yet, to `to`. A few bytes go unit by unit, as
/// they were just written: a wider read, `memcpy`'s too, has to wait for those
/// writes.
#[inline]
pub fn copy_text<C: Unit>(to: GuestPtr<C>, from: &[C]) {
    if size_of_val(from) > 32 {
        return ptr::copy(to.addr(), start_of(from).addr(), size_of_val(from) as u64);
    }
    for (i, &c) in from.iter().enumerate() {
        to.add(i).write(c);
    }
}

/// Output to a caller's buffer of `cap` units, counting everything.
pub struct BufOut<C> {
    buf: GuestPtr<C>,
    cap: usize,
    n: usize,
    /// Whether what does not fit is counted.
    counts: bool,
}

impl<C: Unit> BufOut<C> {
    pub fn new(buf: GuestPtr<C>, cap: usize) -> BufOut<C> {
        BufOut { buf, cap, n: 0, counts: buf.is_null() }
    }
}

impl<C: Unit> Out<C> for BufOut<C> {
    fn put(&mut self, s: &[C]) {
        let k = s.len().min(self.cap.saturating_sub(self.n));
        if k > 0 {
            copy_text(self.buf.add(self.n), &s[..k]);
        }
        self.n += s.len();
    }
    fn at_once(&self) -> bool {
        true
    }
    fn room(&self) -> usize {
        if self.counts { usize::MAX } else { self.cap }
    }
}

/// The result of a format in `st`: a refused `%n` or bad format reaches
/// `st`'s invalid-parameter handler (r1 `printf-plain-count-off
/// app-handler=1`, `printf-twin-count-off os-handler=1`, D888).
pub fn to_result(st: impl Crt, r: Result<usize, Error>) -> i32 {
    match r {
        Ok(n) => n.min(i32::MAX as usize) as i32,
        Err(Error::Invalid) => invalid::fail_late(st, -1),
        Err(Error::Encoding) => {
            errno::set_in(st, EILSEQ);
            -1
        }
    }
}

/// How the text in a buffer ends.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ending {
    /// `_snprintf`'s: a NUL if there is room for it.
    IfRoom,
    /// C's `snprintf`: always a NUL, and the length that the whole output has.
    Always,
    /// Always a NUL, and [`CUT`] when the text and the NUL do not fit.
    Cut,
}

impl Ending {
    /// What the options word asks for.
    fn of(cfg: &Config) -> Ending {
        if cfg.options & LEGACY_VSPRINTF_NULL_TERMINATION != 0 {
            Ending::IfRoom
        } else if cfg.options & STANDARD_SNPRINTF_BEHAVIOR != 0 {
            Ending::Always
        } else {
            Ending::Cut
        }
    }
}

/// The output and its NUL do not fit.
const CUT: i32 = -2;

/// Format to the `count` units at `buf`: the length, -1 after an error, or [`CUT`]. Without
/// a buffer it is the length alone. Unless `STANDARD_SNPRINTF_BEHAVIOR` is set the first
/// unit that does not fit ends the output, and a bad format behind it is not found (native
/// runs C18 and C19).
fn format_into<C: Unit, S: Crt>(
    st: S,
    cfg: &Config,
    ending: Ending,
    buf: GuestPtr<C>,
    count: usize,
    format: GuestPtr<C>,
    va: VaPtr,
) -> i32 {
    let terminate = |at: usize| buf.add(at).write(C::NUL);
    let whole = buf.is_null() || cfg.options & STANDARD_SNPRINTF_BEHAVIOR != 0;
    let mut out = BufOut { counts: whole, ..BufOut::new(buf, count) };
    let r = printf::format::<C, _, _>(format.addr(), &mut GuestEnv::new_in(st, va), &mut out, cfg);
    let n = out.n;
    let result = if n > count && !whole && r != Err(Error::Encoding) { -1 } else { to_result(st, r) };
    if buf.is_null() {
        return result;
    }
    // Also when all that is missing is the room for the NUL (native run C24).
    if cfg.msvcrt && n >= count && (ending == Ending::IfRoom || cfg.positional && r.is_ok()) {
        errno::set_in(st, ERANGE);
    }
    match ending {
        Ending::Always => {
            if count > 0 {
                terminate(if r.is_err() { 0 } else { n.min(count - 1) });
            }
            result
        }
        // msvcrt's `_p` functions leave what they had written then, and no NUL (native run C32).
        _ if n < count && cfg.msvcrt && cfg.positional && r == Err(Error::Invalid) => result,
        _ if n < count => {
            // msvcrt empties the buffer after a bad format (native run C16).
            terminate(if S::LEGACY_TEXT && r == Err(Error::Invalid) { 0 } else { n });
            result
        }
        Ending::Cut if count > 0 => {
            terminate(count - 1);
            CUT
        }
        Ending::IfRoom if n == count => result,
        _ => -1,
    }
}

/// The options word says how the text ends ([`Ending`]).
pub fn common_vsprintf_with<C: Unit>(
    st: impl Crt,
    cfg: &Config,
    buf: GuestPtr<C>,
    count: usize,
    format: GuestPtr<C>,
    va: VaPtr,
) -> i32 {
    if format.is_null() || (buf.is_null() && count != 0) {
        return invalid::fail_late(st, -1);
    }
    let ending = match Ending::of(cfg) {
        Ending::Cut if cfg.msvcrt && !cfg.positional => Ending::IfRoom,
        ending => ending,
    };
    format_into(st, cfg, ending, buf, count, format, va)
}

/// The `_s` buffer functions: the buffer and format must be given and the
/// count non-zero; output that does not fit with its terminator leaves an
/// empty string, reports an invalid parameter and gives -1 with `ERANGE`
/// ("sprintf_s", Microsoft Learn). The rest of the buffer then holds the cut
/// text with its terminator, and without a format nothing is written: msvcrt's
/// in native run 51923981536, inferred for ucrtbase. A character that the locale has not
/// leaves an empty string too, with a terminator behind the text (C16).
pub fn common_vsprintf_s<C: Unit, S: Crt>(
    st: S,
    cfg: &Config,
    buf: GuestPtr<C>,
    count: usize,
    format: GuestPtr<C>,
    va: VaPtr,
) -> i32 {
    if format.is_null() || buf.is_null() || count == 0 {
        return invalid::fail_late(st, -1);
    }
    if cfg.msvcrt {
        return match old_format_s(st, cfg, buf, count, format, va) {
            Old::Fits(n) => n,
            Old::Cut(_) => emptied(st, buf, CUT),
            Old::Failed => emptied(st, buf, -1),
        };
    }
    emptied(st, buf, format_into(st, cfg, Ending::of(cfg), buf, count, format, va))
}

/// What became of a text that msvcrt's `_s` functions format.
enum Old {
    Fits(i32),
    /// It, or only its NUL, does not fit.
    Cut(Lost),
    /// A bad format, or a character that the locale has not, came first.
    Failed,
}

#[derive(PartialEq, Eq)]
enum Lost {
    Text,
    Nul,
}

/// msvcrt's `_s` functions write to the `room` units at `buf`, whose last is NUL whatever
/// happens; a text that ends early after an error has no other (native runs C18 and C20). The
/// characters behind a cut in a `%ls` can still set `errno`.
fn old_format_s<C: Unit>(
    st: impl Crt,
    cfg: &Config,
    buf: GuestPtr<C>,
    room: usize,
    format: GuestPtr<C>,
    va: VaPtr,
) -> Old {
    let mut out = BufOut::new(buf, room);
    let format = format.addr(); // raw-address: `crt::printf` reads the format by number
    let r = printf::format::<C, _, _>(format, &mut GuestEnv::new_in(st, va), &mut out, cfg);
    let n = out.n;
    if r.is_ok() && n < room {
        buf.add(n).write(C::NUL);
    }
    buf.add(room - 1).write(C::NUL);
    if n > room {
        errno::set_in(st, if r == Err(Error::Encoding) { EILSEQ } else { ERANGE });
        return Old::Cut(Lost::Text);
    }
    match r {
        Ok(_) if n < room => Old::Fits(n as i32),
        Ok(_) => {
            errno::set_in(st, ERANGE);
            Old::Cut(Lost::Nul)
        }
        Err(_) => {
            to_result(st, r);
            Old::Failed
        }
    }
}

/// The result `n` of an `_s` function: after an error `buf` is empty, and output that did
/// not fit is one.
fn emptied<C: Unit>(st: impl Crt, buf: GuestPtr<C>, n: i32) -> i32 {
    if n < 0 {
        buf.write(C::NUL);
    }
    if n == CUT { invalid::fail_late_with(st, ERANGE, -1) } else { n }
}

/// Learn's `_vsnprintf_s` behaviour summary: `count` limits the
/// characters written, `_TRUNCATE` writes what fits; output that does not
/// fit the buffer without `_TRUNCATE` empties it (as [`common_vsprintf_s`]
/// does), runs the handler and is -1 with `ERANGE`. msvcrt sets `ERANGE` for a
/// text cut by `_TRUNCATE` or `count` too, but not where units of a wide text are lost
/// (native runs 51923981536 and C18). A `count` that is no less than
/// `size` puts a NUL at the buffer's last place too, whatever the text's length is (native
/// run C18).
pub fn common_vsnprintf_s<C: Unit>(
    st: impl Crt,
    cfg: &Config,
    buf: GuestPtr<C>,
    size: usize,
    count: usize,
    format: GuestPtr<C>,
    va: VaPtr,
) -> i32 {
    if format.is_null() {
        return invalid::fail_late(st, -1);
    }
    if buf.is_null() {
        return if size == 0 && count == 0 { 0 } else { invalid::fail_late(st, -1) };
    }
    if size == 0 {
        return invalid::fail_late(st, -1);
    }
    // ucrtbase's goes on: an empty text fits (native run C19).
    if count == 0 && cfg.msvcrt {
        buf.write(C::NUL);
        return -1;
    }
    let truncate = count == secure::TRUNCATE as usize;
    let limited = !truncate && size > count;
    let room = if limited { count + 1 } else { size };
    if cfg.msvcrt {
        let before = errno::get_in(st);
        return match old_format_s(st, cfg, buf, room, format, va) {
            Old::Fits(n) => n,
            Old::Cut(lost) if truncate || limited => {
                if C::WIDE && lost == Lost::Text && errno::get_in(st) == ERANGE {
                    errno::set_in(st, before);
                }
                -1
            }
            Old::Cut(_) => emptied(st, buf, CUT),
            Old::Failed => emptied(st, buf, -1),
        };
    }
    let n = format_into(st, cfg, Ending::of(cfg), buf, room, format, va);
    if !limited {
        buf.add(size - 1).write(C::NUL);
    }
    if n == CUT && (truncate || limited) {
        return -1;
    }
    emptied(st, buf, n)
}
