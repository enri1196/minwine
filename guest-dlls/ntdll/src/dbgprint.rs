//! `DbgPrint` and its family (D1326). There is no kernel debugger, so a text
//! is the exception `DBG_PRINTEXCEPTION_C` alone, for a debugger of the process
//! and the vectored handlers.
//!
//! Learn describes the functions for drivers. What user mode does is native
//! run 52106714478's answer (D1417): the text has 512 bytes with its NUL, a
//! longer one is cut and ends in a newline, and `DbgPrint` raises nothing
//! unless the PEB says that the process is debugged, while `DbgPrintEx` asks
//! the filters alone.

use core::ffi::{c_char, c_void};

use nt_types::debug::PRINT_EXCEPTION;
use nt_types::{NtStatus, Ptr};

use crate::crtfmt::_vsnprintf;
use crate::ntbase::profile::NtQueryDebugFilterState;
use crate::ptr::{GuestPtr, LoadSize, try_load};

/// The components whose texts are shown whatever the filters say: `DbgPrint`'s
/// and `DPFLTR_DEFAULT_ID` (the same run).
const UNFILTERED: u32 = u32::MAX;
const DEFAULT: u32 = 101;
/// The characters of a text.
const BUFFER: usize = 511;

/// The program's text at `text`, which is read a byte at a time.
type Chars = GuestPtr<c_char>;
/// A `va_list`: where the arguments are.
type Arguments = GuestPtr<c_void>;

/// Can the text at `text` be read to its end?
fn is_readable(text: Chars) -> bool {
    let byte = |i| try_load(text.cast::<u8>().add(i), LoadSize::One);
    (0..).map(byte).find(|b| matches!(b, None | Some(0))).flatten().is_some()
}

/// A format that cannot be read is `STATUS_ACCESS_VIOLATION` (native run A31); NULL is
/// a text of its own.
fn print(prefix: Chars, component: u32, level: u32, format: Chars, args: Arguments) -> NtStatus {
    let unfiltered = matches!(component, UNFILTERED | DEFAULT);
    if !unfiltered && NtQueryDebugFilterState(component, level) != NtStatus(1) {
        return NtStatus::SUCCESS;
    }
    if !format.is_null() && !is_readable(format) {
        return NtStatus::ACCESS_VIOLATION;
    }
    let mut room = [0u8; BUFFER + 1];
    let text = GuestPtr::of(&mut room).cast::<u8>();
    let mut n = 0;
    if !prefix.is_null() {
        while n < BUFFER {
            match prefix.cast::<u8>().add(n).read() {
                0 => break,
                b => text.add(n).write(b),
            }
            n += 1;
        }
    }
    let room = (BUFFER - n) as Ptr; // raw-address: a size, as wide as a pointer
    n = match _vsnprintf(text.add(n).arg(), room, format.arg(), args.arg()) {
        cut if cut < 0 => {
            text.add(BUFFER - 1).write(b'\n');
            BUFFER
        }
        more => n + more as usize,
    };
    crate::debug::tell(PRINT_EXCEPTION, &[n as u64 + 1, text.addr()]); // raw-address: a parameter of the exception
    NtStatus::SUCCESS
}

/// `ULONG vDbgPrintEx(ULONG ComponentId, ULONG Level, PCCH Format, va_list
/// arglist)`
#[unsafe(no_mangle)]
pub extern "system" fn vDbgPrintEx(component: u32, level: u32, format: Chars, args: Arguments) -> NtStatus {
    print(GuestPtr::null(), component, level, format, args)
}

/// `ULONG vDbgPrintExWithPrefix(PCCH Prefix, ULONG ComponentId, ULONG Level,
/// PCCH Format, va_list arglist)`
#[unsafe(no_mangle)]
pub extern "system" fn vDbgPrintExWithPrefix(
    prefix: Chars,
    component: u32,
    level: u32,
    format: Chars,
    args: Arguments,
) -> NtStatus {
    print(prefix, component, level, format, args)
}

/// `ULONG __cdecl DbgPrint(PCSTR Format, ...)`'s body.
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
pub(crate) extern "C" fn dbg_print(format: Chars, args: Arguments) -> NtStatus {
    if crate::debug::being_debugged() { dbg_print_control_c(format, args) } else { NtStatus::SUCCESS }
}

/// `ULONG __cdecl DbgPrintReturnControlC(PCSTR Format, ...)`'s body, which does not
/// ask the PEB (native run A31).
#[cfg_attr(not(windows), allow(dead_code))] // likewise
pub(crate) extern "C" fn dbg_print_control_c(format: Chars, args: Arguments) -> NtStatus {
    print(GuestPtr::null(), UNFILTERED, 0, format, args)
}

/// `ULONG __cdecl DbgPrintEx(ULONG ComponentId, ULONG Level, PCSTR Format,
/// ...)`'s body.
#[cfg_attr(not(windows), allow(dead_code))] // likewise
pub(crate) extern "C" fn dbg_print_ex(component: u32, level: u32, format: Chars, args: Arguments) -> NtStatus {
    print(GuestPtr::null(), component, level, format, args)
}

/// `ULONG DbgPrompt(PCCH Prompt, PCH Response, ULONG Length)`: a breakpoint,
/// which without a kernel debugger ends a program that does not handle it
/// (native run 52106714478, D1417); then no characters (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn DbgPrompt(_prompt: Chars, _response: Chars, _length: u32) -> u32 {
    crate::ptr::breakpoint();
    0
}
