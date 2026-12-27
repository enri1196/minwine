//! `printf` into the caller's buffer: `crt::printf` over guest memory (D106).

use crt::printf::{self, Config, Env, Error, Out, STANDARD_SNPRINTF_BEHAVIOR};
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
}

impl<C: Unit> BufOut<C> {
    pub fn new(buf: GuestPtr<C>, cap: usize) -> BufOut<C> {
        BufOut { buf, cap, n: 0 }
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

/// After a character that the locale has not, what was written stays, terminated; a
/// bad format empties the buffer (native run C16).
pub fn common_vsprintf_with<C: Unit>(
    st: impl Crt,
    cfg: &Config,
    buf: GuestPtr<C>,
    count: usize,
    format: GuestPtr<C>,
    va: VaPtr,
) -> i32 {
    let options = cfg.options;
    if format.is_null() || (buf.is_null() && count != 0) {
        return invalid::fail_late(st, -1);
    }
    let terminate = |at: usize| buf.add(at).write(C::NUL);
    let mut out = BufOut::new(buf, count);
    let len = match printf::format::<C, _, _>(format.addr(), &mut GuestEnv::new_in(st, va), &mut out, cfg) {
        Ok(len) => len,
        Err(e) => {
            if count > 0 {
                terminate(if e == Error::Encoding { out.n.min(count - 1) } else { 0 });
            }
            return to_result(st, Err(e));
        }
    };
    if options & STANDARD_SNPRINTF_BEHAVIOR != 0 {
        if count > 0 {
            terminate(len.min(count - 1));
        }
        return len.min(i32::MAX as usize) as i32;
    }
    if len < count {
        terminate(len);
        len as i32
    } else if len == count {
        len as i32
    } else {
        -1
    }
}

/// The `_s` buffer functions: the buffer and format must be given and the
/// count non-zero; output that does not fit with its terminator leaves an
/// empty string, reports an invalid parameter and gives -1 with `ERANGE`
/// ("sprintf_s", Microsoft Learn). The rest of the buffer then holds the cut
/// text with its terminator, and without a format nothing is written: msvcrt's
/// in native run 51923981536, inferred for ucrtbase. A character that the locale has not
/// leaves an empty string too, in ucrtbase with a terminator behind the text (C16).
pub fn common_vsprintf_s<C: Unit, S: Crt>(
    st: S,
    cfg: &Config,
    buf: GuestPtr<C>,
    count: usize,
    format: GuestPtr<C>,
    va: VaPtr,
) -> i32 {
    let terminate = |at: usize| buf.add(at).write(C::NUL);
    if format.is_null() || buf.is_null() || count == 0 {
        return invalid::fail_late(st, -1);
    }
    let mut out = BufOut::new(buf, count - 1);
    match printf::format::<C, _, _>(format.addr(), &mut GuestEnv::new_in(st, va), &mut out, cfg) {
        Ok(n) if n < count => {
            terminate(n);
            n as i32
        }
        Ok(_) => {
            terminate(count - 1);
            terminate(0);
            invalid::fail_late_with(st, ERANGE, -1)
        }
        Err(e) => {
            if e == Error::Encoding && !S::LEGACY_TEXT {
                terminate(out.n.min(count - 1));
            }
            terminate(0);
            to_result(st, Err(e))
        }
    }
}

/// Learn's `_vsnprintf_s` behaviour summary: `count` limits the
/// characters written, `_TRUNCATE` writes what fits; output that does not
/// fit the buffer without `_TRUNCATE` empties it (as [`common_vsprintf_s`]
/// does), runs the handler and is -1 with `ERANGE`. msvcrt sets `ERANGE` for a
/// text cut by `_TRUNCATE` too (native run 51923981536).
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
    let terminate = |at: usize| buf.add(at).write(C::NUL);
    if count == 0 {
        terminate(0);
        return -1;
    }
    let truncate = count == crt::secure::TRUNCATE as usize;
    // What may be stored before the terminator.
    let cap = if truncate || count >= size { size - 1 } else { count };
    let mut out = BufOut { buf, cap, n: 0 };
    let len = match printf::format::<C, _, _>(format.addr(), &mut GuestEnv::new_in(st, va), &mut out, cfg) {
        Ok(len) => len,
        Err(e) => {
            terminate(out.n.min(cap));
            return to_result(st, Err(e));
        }
    };
    if len <= cap {
        terminate(len);
        return len.min(i32::MAX as usize) as i32;
    }
    if truncate || count < size {
        terminate(cap);
        if truncate && cfg.msvcrt {
            errno::set_in(st, ERANGE);
        }
        return -1;
    }
    terminate(cap);
    terminate(0);
    invalid::fail_late_with(st, ERANGE, -1)
}
