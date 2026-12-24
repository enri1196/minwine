//! `RtlFormatMessage` and `RtlFormatMessageEx` (D183): `rtl::message`'s
//! text rules, with each insert's argument formatted by `crt::printf`.
//!
//! Undocumented NT interface. D187 records Windows 26100.33674 byte
//! lengths including NUL, overflow preserving the length, NULL length,
//! literal unsupported conversion letters, and native line wrapping.
//! Ex's insert ABI is unresolved: the probe's candidate calls faulted;
//! plain Ex text succeeded. The final argument remains a candidate.

use crt::printf::{self, Config, Env, LEGACY_WIDE_SPECIFIERS, Out};
use rtl::message::{self, Error, Insert, Options};

use crate::ptr::{GuestPtr, read_ptr, read_u8, read_u16, read_u64, write_u32};
use nt_types::Ptr;

const STATUS_BUFFER_OVERFLOW: u32 = 0x8000_0005;
const STATUS_INVALID_PARAMETER: u32 = 0xC000_000D;

/// The argument slots of one insert, read from its first slot on.
struct Slots {
    next: u64,
}

impl Env for Slots {
    const X86: bool = cfg!(target_arch = "x86");
    fn arg(&mut self) -> u64 {
        let v = read_ptr(self.next);
        self.next += crate::ptr::PTR_BYTES;
        v
    }
    fn arg64(&mut self) -> u64 {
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
        if crate::actctx::utf8_ansi() {
            // One UTF-8 character (D314); an invalid sequence is U+FFFD.
            let head = &bytes[..bytes.len().min(4)];
            let valid = match core::str::from_utf8(head) {
                Ok(s) => s,
                Err(e) => core::str::from_utf8(&head[..e.valid_up_to()]).unwrap_or(""),
            };
            let Some(c) = valid.chars().next() else {
                return (!bytes.is_empty()).then_some(([0xFFFD, 0], 1, 1));
            };
            let mut w = [0u16; 2];
            let n = c.encode_utf16(&mut w).len();
            return Some((w, n, c.len_utf8()));
        }
        bytes.first().map(|&b| ([rtl::cp1252::to_unicode(b), 0], 1, 1))
    }
    fn wide_to_mb(&self, c: u32) -> Option<([u8; 4], usize)> {
        if crate::actctx::utf8_ansi() {
            let mut b = [0u8; 4];
            let n = char::from_u32(c)?.encode_utf8(&mut b).len();
            return Some((b, n));
        }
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
    addr: GuestPtr<u16>,
    cap: u64,
    n: u64,
    insert_start: u64,
}

impl message::Out for Buffer {
    fn unit(&mut self, u: u16) {
        if self.n < self.cap {
            self.addr.add(self.n as usize).write(u);
        }
        self.n += 1;
    }
    fn begin_insert(&mut self) {
        self.insert_start = self.n;
    }
    fn end_insert(&mut self) {
        // Native SIZE x%1y bytes4..9: probe_rtlmessage-stdout.txt:81-86.
        // An insert that fills the available room terminates inside that room;
        // ordinary literal overflow never reserves a terminator.
        if self.insert_start < self.cap && self.n >= self.cap {
            self.addr.add(self.cap as usize - 1).write(0);
        }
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
    let base = if args == 0 || array != 0 { args } else { read_ptr(args) };
    let opts = Options { width, ignore_inserts: ignore_inserts != 0, array: array != 0, has_args: args != 0 };
    let cfg = Config {
        options: if ansi != 0 { 0 } else { LEGACY_WIDE_SPECIFIERS },
        mxcsr: 0,
        count_output: false,
        msvcrt_sizes: false,
        positional: false,
        t_size: false,
    };
    let mut out = Buffer { addr: GuestPtr::new(buffer), cap: u64::from(size / 2), n: 0, insert_start: 0 };
    let insert = |ins: &Insert, put: &mut dyn FnMut(u16)| -> Result<(), Error> {
        let spec = &ins.spec[..ins.len];
        if spec.is_empty() {
            return Ok(());
        }
        let conv = spec[spec.len() - 1];
        if matches!(u8::try_from(conv).unwrap_or(0), b'e' | b'E' | b'f' | b'F' | b'g' | b'G' | b'a' | b'A' | b'n') {
            // Native Windows emits the unsupported conversion letter;
            // in particular %n does not write through the argument (D187).
            put(conv);
            return Ok(());
        }
        // "%" + the spec + NUL, on our stack (guest memory).
        let mut f = [0u16; message::MAX_SPEC + 2];
        f[0] = u16::from(b'%');
        f[1..=spec.len()].copy_from_slice(spec);
        let mut env = Slots { next: base + crate::ptr::PTR_BYTES * ins.slot as u64 };
        printf::format::<u16, _, _>(f.as_ptr() as u64, &mut env, &mut Put { f: put }, &cfg)
            .map(|_| ())
            .map_err(|_| Error::Invalid)
    };
    let format = GuestPtr::<u16>::new(format);
    let at = |i: usize| format.add(i).read();
    if message::format(at, opts, &mut out, insert).is_err() {
        return STATUS_INVALID_PARAMETER;
    }
    let need = 2 * (out.n + 1);
    if need > u64::from(size) {
        return STATUS_BUFFER_OVERFLOW;
    }
    out.addr.add(out.n as usize).write(0);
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
    format: Ptr,
    width: u32,
    ignore_inserts: u8,
    ansi: u8,
    array: u8,
    args: Ptr,
    buffer: Ptr,
    size: u32,
    returned: Ptr,
) -> u32 {
    let format = nt_types::wide(format);
    let args = nt_types::wide(args);
    let buffer = nt_types::wide(buffer);
    let returned = nt_types::wide(returned);
    format_message(format, width, ignore_inserts, ansi, array, args, buffer, size, returned)
}

/// Candidate `RtlFormatMessageEx` adapter: the final argument is unused.
/// Its type and insert-context semantics remain unverified (D187/D188/D196);
/// the existing plain-text check does not establish the insert ABI. Keep
/// partial until independent Windows evidence resolves that argument.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlFormatMessageEx(
    format: Ptr,
    width: u32,
    ignore_inserts: u8,
    ansi: u8,
    array: u8,
    args: Ptr,
    buffer: Ptr,
    size: u32,
    returned: Ptr,
    _flags: u32,
) -> u32 {
    let (format, args, buffer, returned) =
        (nt_types::wide(format), nt_types::wide(args), nt_types::wide(buffer), nt_types::wide(returned));
    format_message(format, width, ignore_inserts, ansi, array, args, buffer, size, returned)
}

/// The caller's buffer of `_snwprintf_s`: at most `cap` units stored,
/// every one counted.
struct Capped {
    buf: GuestPtr<u16>,
    cap: u64,
    n: u64,
}

impl Out<u16> for Capped {
    fn put(&mut self, s: &[u16]) {
        for &u in s {
            if self.n < self.cap {
                self.buf.add(self.n as usize).write(u);
            }
            self.n += 1;
        }
    }
}

/// `_snwprintf_s` with its variadic arguments at `va` (the thunk in
/// `ptr.rs`, D984): the secure CRT's buffer rules (`_snwprintf_s`, Learn),
/// as ucrtbase's `common_vsnprintf_s` keeps them. A NULL format, a NULL
/// buffer with a size or count, and a zero size are -1; a zero count
/// empties the buffer and is -1; `_TRUNCATE` or a count below the size
/// stores what fits, terminated, and is -1 when something was cut; output
/// that does not fit otherwise empties the buffer and is -1. ntdll has no
/// invalid parameter handler or `errno` to report through (inferred: its
/// CRT is the kernel-mode one). `%s` is wide, as in every Windows wide
/// printf without `_CRT_STDIO_ISO_WIDE_SPECIFIERS`.
pub extern "C" fn snwprintf_s_va(buf: Ptr, size: Ptr, count: Ptr, format: Ptr, va: Ptr) -> i32 {
    let truncate = count == crt::secure::TRUNCATE as Ptr;
    let (buf, size, count) = (nt_types::wide(buf), nt_types::wide(size), nt_types::wide(count));
    let (format, va) = (nt_types::wide(format), nt_types::wide(va));
    if format == 0 {
        return -1;
    }
    if buf == 0 {
        return if size == 0 && count == 0 { 0 } else { -1 };
    }
    if size == 0 {
        return -1;
    }
    let b = GuestPtr::<u16>::new(buf);
    let terminate = |at: u64| b.add(at as usize).write(0);
    if count == 0 {
        terminate(0);
        return -1;
    }
    // What may be stored before the terminator.
    let cap = if truncate || count >= size { size - 1 } else { count };
    let cfg = Config {
        options: LEGACY_WIDE_SPECIFIERS,
        mxcsr: 0,
        count_output: false,
        msvcrt_sizes: false,
        positional: false,
        t_size: false,
    };
    let mut out = Capped { buf: b, cap, n: 0 };
    let len = match printf::format::<u16, _, _>(format, &mut Slots { next: va }, &mut out, &cfg) {
        Ok(n) => n as u64,
        Err(_) => {
            terminate(out.n.min(cap));
            return -1;
        }
    };
    if len <= cap {
        terminate(len);
        return len.min(i32::MAX as u64) as i32;
    }
    if truncate || count < size {
        terminate(cap);
        return -1;
    }
    terminate(0);
    -1
}
