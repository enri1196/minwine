//! `RtlFormatMessage` and `RtlFormatMessageEx` (D183): `rtl::message`'s
//! text rules, with each insert's argument formatted by `crt::printf`.
//!
//! Undocumented NT interface. The signature and the choices below come
//! from FormatMessage's Learn contract and the Wine oracle, and are
//! unverified on Windows: the buffer size and the returned length are
//! bytes, the length including the terminator; a buffer too small gives
//! STATUS_BUFFER_OVERFLOW with the units that fit written and the length
//! untouched; `ansi_args` makes `%s` inserts ANSI (CP1252, D48) and `%S`
//! wide; floating-point conversions (not supported, Learn) and `%n` are
//! STATUS_INVALID_PARAMETER; `RtlFormatMessageEx`'s flags are ignored; a
//! NULL returned-length pointer is allowed.

use crt::printf::{self, Config, Env, LEGACY_WIDE_SPECIFIERS, Out};
use rtl::message::{self, Error, Insert, Options};

use crate::ptr::{read_u8, read_u16, read_u64, write_u16, write_u32};

const STATUS_BUFFER_OVERFLOW: u32 = 0x8000_0005;
const STATUS_INVALID_PARAMETER: u32 = 0xC000_000D;

/// The argument slots of one insert, read from its first slot on.
struct Slots {
    next: u64,
}

impl Env for Slots {
    fn arg(&mut self) -> u64 {
        let v = read_u64(self.next);
        self.next += 8;
        v
    }
    fn byte(&self, addr: u64) -> u8 {
        read_u8(addr)
    }
    fn unit(&self, addr: u64) -> u16 {
        read_u16(addr)
    }
    fn store(&mut self, _addr: u64, _value: u64, _size: usize) {}
    fn mb_to_wide(&self, bytes: &[u8]) -> Option<([u16; 2], usize, usize)> {
        bytes.first().map(|&b| ([rtl::cp1252::to_unicode(b), 0], 1, 1))
    }
    fn wide_to_mb(&self, c: u32) -> Option<([u8; 4], usize)> {
        Some(([rtl::cp1252::from_unicode(u16::try_from(c).ok()?)?, 0, 0, 0], 1))
    }
}

struct Put<'a> {
    f: &'a mut dyn FnMut(u16),
}

impl Out<u16> for Put<'_> {
    fn put(&mut self, s: &[u16]) {
        s.iter().for_each(|&u| (self.f)(u));
    }
}

/// The caller's buffer: `cap` units, everything counted.
struct Buffer {
    addr: u64,
    cap: u64,
    n: u64,
}

impl message::Out for Buffer {
    fn unit(&mut self, u: u16) {
        if self.n < self.cap {
            write_u16(self.addr + 2 * self.n, u);
        }
        self.n += 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn format_message(
    format: u64,
    width: u32,
    ignore_inserts: u8,
    ansi: u8,
    array: u8,
    args: u64,
    buffer: u64,
    size: u32,
    returned: u64,
) -> u32 {
    if format == 0 || (buffer == 0 && size != 0) {
        return STATUS_INVALID_PARAMETER;
    }
    // A va_list is a pointer to the slots; an array is the slots.
    let base = if args == 0 || array != 0 { args } else { read_u64(args) };
    let opts = Options { width, ignore_inserts: ignore_inserts != 0, array: array != 0, has_args: args != 0 };
    let cfg = Config {
        options: if ansi != 0 { 0 } else { LEGACY_WIDE_SPECIFIERS },
        mxcsr: 0,
        count_output: false,
        msvcrt_sizes: false,
        positional: false,
    };
    let mut out = Buffer { addr: buffer, cap: u64::from(size / 2), n: 0 };
    let insert = |ins: &Insert, put: &mut dyn FnMut(u16)| -> Result<(), Error> {
        let spec = &ins.spec[..ins.len];
        if spec.is_empty() {
            return Ok(());
        }
        let conv = spec[spec.len() - 1];
        if matches!(u8::try_from(conv).unwrap_or(0), b'e' | b'E' | b'f' | b'F' | b'g' | b'G' | b'a' | b'A' | b'n') {
            return Err(Error::Invalid);
        }
        // "%" + the spec + NUL, on our stack (guest memory).
        let mut f = [0u16; message::MAX_SPEC + 2];
        f[0] = u16::from(b'%');
        f[1..=spec.len()].copy_from_slice(spec);
        let mut env = Slots { next: base + 8 * ins.slot as u64 };
        printf::format::<u16, _, _>(f.as_ptr() as u64, &mut env, &mut Put { f: put }, &cfg)
            .map(|_| ())
            .map_err(|_| Error::Invalid)
    };
    let at = |i: usize| read_u16(format + 2 * i as u64);
    if message::format(at, opts, &mut out, insert).is_err() {
        return STATUS_INVALID_PARAMETER;
    }
    let need = 2 * (out.n + 1);
    if need > u64::from(size) {
        return STATUS_BUFFER_OVERFLOW;
    }
    write_u16(buffer + 2 * out.n, 0);
    if returned != 0 {
        write_u32(returned, need as u32);
    }
    0
}

/// `NTSTATUS RtlFormatMessage(PCWSTR format, ULONG width, BOOLEAN
/// ignore_inserts, BOOLEAN ansi_args, BOOLEAN args_are_array, va_list
/// *args, PWSTR buffer, ULONG size, PULONG returned)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlFormatMessage(
    format: u64,
    width: u32,
    ignore_inserts: u8,
    ansi: u8,
    array: u8,
    args: u64,
    buffer: u64,
    size: u32,
    returned: u64,
) -> u32 {
    format_message(format, width, ignore_inserts, ansi, array, args, buffer, size, returned)
}

/// `NTSTATUS RtlFormatMessageEx(..., PULONG returned, ULONG flags)`: the
/// same, the flags ignored (as the oracle).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlFormatMessageEx(
    format: u64,
    width: u32,
    ignore_inserts: u8,
    ansi: u8,
    array: u8,
    args: u64,
    buffer: u64,
    size: u32,
    returned: u64,
    _flags: u32,
) -> u32 {
    format_message(format, width, ignore_inserts, ansi, array, args, buffer, size, returned)
}
