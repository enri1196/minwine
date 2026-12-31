//! `RtlFormatMessage` and `RtlFormatMessageEx` (D183): `rtl::message`'s
//! text rules, with each insert's argument formatted by `crt::printf`.
//!
//! Undocumented NT interface. D187 records Windows 26100.33674 byte
//! lengths including NUL, overflow preserving the length, NULL length,
//! literal unsupported conversion letters, and native line wrapping.
//! Ex's last argument is phnt's `PARSE_MESSAGE_CONTEXT`, in which Windows notes how far a
//! short buffer took it, to go on from there in the next call (run A35). minwine writes the
//! whole text in every call and leaves the context as it is (D1428).

use crt::printf::{self, Config, Env, LEGACY_WIDE_SPECIFIERS, Out};
use rtl::message::{self, Error, Insert, Options};

use core::ffi::c_void;

use nt_types::NtStatus;

use crate::ptr::{self, GuestPtr, read_ptr, read_u8, read_u16, read_u64};

/// The argument slots of one insert, or a `va_list` (`crate::crtfmt`), read
/// from the first slot on.
pub(crate) struct Slots {
    next: u64,
}

impl Slots {
    pub(crate) fn new(next: u64) -> Slots {
        Slots { next }
    }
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
    start: GuestPtr<u16>,
    cap: usize,
    n: usize,
    insert_start: usize,
}

impl message::Out for Buffer {
    fn unit(&mut self, u: u16) {
        if self.n < self.cap {
            self.start.add(self.n).write(u);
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
            self.start.add(self.cap - 1).write(0);
        }
    }
}

/// What both functions are asked for.
struct Request {
    format: GuestPtr<u16>,
    options: Options,
    ansi: bool,
    /// The slots of the arguments, or with `options.array` unset the address of a `va_list`,
    /// a pointer to them.
    args: GuestPtr<c_void>,
}

/// Format into the `size` bytes at `buffer`, and write the bytes of the text with its NUL to
/// `returned`.
fn format_message(request: Request, buffer: GuestPtr<u16>, size: u32, returned: GuestPtr<u32>) -> NtStatus {
    let Request { format, options, ansi, args } = request;
    let slots = if args.is_null() || options.array { args } else { args.cast::<GuestPtr<c_void>>().read() };
    let cfg = Config {
        options: if ansi { 0 } else { LEGACY_WIDE_SPECIFIERS },
        mxcsr: 0,
        count_output: false,
        msvcrt: false,
        lenient: false,
        positional: false,
        t_size: false,
    };
    let mut out = Buffer { start: buffer, cap: size as usize / 2, n: 0, insert_start: 0 };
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
        // The values of the format, one after the other, as `printf` takes them.
        let mut values = [GuestPtr::<c_void>::null(); 3];
        let slot = |i: usize| slots.cast::<GuestPtr<c_void>>().add(i).read();
        for (value, &i) in values.iter_mut().zip(&ins.slots[..=ins.stars]) {
            *value = slot(i);
        }
        if ins.double {
            values[1] = slot(ins.slots[0] + 1);
        }
        let mut env = Slots { next: ptr::start_of(&values).addr() }; // raw-address: `crt::printf` has numbers
        let f = ptr::start_of(&f).addr(); // raw-address: as above
        printf::format::<u16, _, _>(f, &mut env, &mut Put { f: put }, &cfg).map(|_| ()).map_err(|_| Error::Invalid)
    };
    let at = |i: usize| format.add(i).read();
    if message::format(at, options, &mut out, insert).is_err() {
        return NtStatus::INVALID_PARAMETER;
    }
    let need = 2 * (out.n + 1);
    if need > size as usize {
        return NtStatus::BUFFER_OVERFLOW;
    }
    out.start.add(out.n).write(0);
    if !returned.is_null() {
        returned.write(need as u32);
    }
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlFormatMessage(PCWSTR format, ULONG width, BOOLEAN
/// ignore_inserts, BOOLEAN ansi_args, BOOLEAN args_are_array, va_list
/// *args, PWSTR buffer, ULONG size, PULONG returned)`: a NULL format, or a NULL buffer that is
/// said to have room, is an access violation (run A35).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlFormatMessage(
    format: GuestPtr<u16>,
    width: u32,
    ignore_inserts: u8,
    ansi: u8,
    array: u8,
    args: GuestPtr<c_void>,
    buffer: GuestPtr<u16>,
    size: u32,
    returned: GuestPtr<u32>,
) -> NtStatus {
    let (array, has_args) = (array != 0, !args.is_null());
    let narrow = cfg!(target_arch = "x86");
    let options = Options { width, ignore_inserts: ignore_inserts != 0, array, has_args, narrow };
    format_message(Request { format, options, ansi: ansi != 0, args }, buffer, size, returned)
}

/// `NTSTATUS RtlFormatMessageEx(..., PPARSE_MESSAGE_CONTEXT ParseContext)` (phnt), which the
/// file's comment is about.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlFormatMessageEx(
    format: GuestPtr<u16>,
    width: u32,
    ignore_inserts: u8,
    ansi: u8,
    array: u8,
    args: GuestPtr<c_void>,
    buffer: GuestPtr<u16>,
    size: u32,
    returned: GuestPtr<u32>,
    _context: GuestPtr<ParseMessageContext>,
) -> NtStatus {
    RtlFormatMessage(format, width, ignore_inserts, ansi, array, args, buffer, size, returned)
}

/// `PARSE_MESSAGE_CONTEXT` (phnt).
#[repr(C)]
pub struct ParseMessageContext {
    flags: u32,
    saved_column: u32,
    source: usize,
    written: usize,
    room: usize,
    arguments: GuestPtr<c_void>,
}
