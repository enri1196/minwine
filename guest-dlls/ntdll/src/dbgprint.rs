//! `DbgPrint` and its family (D1326). There is no kernel debugger, so only a
//! debugger of the process gets the text, as the exception
//! `DBG_PRINTEXCEPTION_C`; without one the text goes nowhere, as on Windows.
//!
//! Learn describes the functions for drivers. What user mode does is
//! inferred: the text has 512 bytes with its prefix, a longer one is cut and
//! ends in a newline, and `DbgPrint` is not filtered.

use nt_types::debug::PRINT_EXCEPTION;
use nt_types::{NtStatus, Ptr, narrow, wide};

use crate::crtfmt::_vsnprintf;
use crate::ntbase::profile::NtQueryDebugFilterState;
use crate::ptr::{GuestPtr, addr_of};

/// The component of a text that is shown whatever the filters say (inferred).
const UNFILTERED: u32 = u32::MAX;
const BUFFER: usize = 512;

fn print(prefix: Ptr, component: u32, level: u32, format: Ptr, args: Ptr) -> u32 {
    let hidden = || component != UNFILTERED && NtQueryDebugFilterState(component, level) != 1;
    if !crate::debug::debugged() || hidden() {
        return NtStatus::SUCCESS.0;
    }
    let mut text = [0u8; BUFFER + 1];
    let mut n = 0;
    if prefix != 0 {
        while n < BUFFER {
            match GuestPtr::<u8>::new(wide(prefix)).add(n).read() {
                0 => break,
                b => text[n] = b,
            }
            n += 1;
        }
    }
    let at = narrow(addr_of(&mut text) + n as u64);
    n = match _vsnprintf(at, narrow((BUFFER - n) as u64), format, args) {
        cut if cut < 0 => {
            text[BUFFER - 1] = b'\n';
            BUFFER
        }
        more => n + more as usize,
    };
    crate::debug::tell(PRINT_EXCEPTION, &[n as u64 + 1, addr_of(&mut text)]);
    NtStatus::SUCCESS.0
}

/// `ULONG vDbgPrintEx(ULONG ComponentId, ULONG Level, PCCH Format, va_list
/// arglist)`
#[unsafe(no_mangle)]
pub extern "system" fn vDbgPrintEx(component: u32, level: u32, format: Ptr, args: Ptr) -> u32 {
    print(0, component, level, format, args)
}

/// `ULONG vDbgPrintExWithPrefix(PCCH Prefix, ULONG ComponentId, ULONG Level,
/// PCCH Format, va_list arglist)`
#[unsafe(no_mangle)]
pub extern "system" fn vDbgPrintExWithPrefix(prefix: Ptr, component: u32, level: u32, format: Ptr, args: Ptr) -> u32 {
    print(prefix, component, level, format, args)
}

/// `ULONG __cdecl DbgPrint(PCSTR Format, ...)`'s body, and
/// `DbgPrintReturnControlC`'s, which differs for a kernel debugger alone.
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
pub(crate) extern "C" fn dbg_print(format: Ptr, args: Ptr) -> u32 {
    print(0, UNFILTERED, 0, format, args)
}

/// `ULONG __cdecl DbgPrintEx(ULONG ComponentId, ULONG Level, PCSTR Format,
/// ...)`'s body.
#[cfg_attr(not(windows), allow(dead_code))] // likewise
pub(crate) extern "C" fn dbg_print_ex(component: u32, level: u32, format: Ptr, args: Ptr) -> u32 {
    print(0, component, level, format, args)
}

/// `ULONG DbgPrompt(PCCH Prompt, PCH Response, ULONG Length)`: the characters
/// a kernel debugger answered with. There is none, so 0 of them (inferred)
/// and `Response` left alone.
#[unsafe(no_mangle)]
pub extern "system" fn DbgPrompt(_prompt: Ptr, _response: Ptr, _length: u32) -> u32 {
    0
}
