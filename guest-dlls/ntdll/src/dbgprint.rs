//! `DbgPrint` and its family (D1326). There is no kernel debugger, so a text
//! is the exception `DBG_PRINTEXCEPTION_C` alone, for a debugger of the process
//! and the vectored handlers.
//!
//! Learn describes the functions for drivers. What user mode does is native
//! run 52106714478's answer (D1417): the text has 512 bytes with its NUL, a
//! longer one is cut and ends in a newline, and `DbgPrint` raises nothing
//! unless the PEB says that the process is debugged, while `DbgPrintEx` asks
//! the filters alone.

use nt_types::debug::PRINT_EXCEPTION;
use nt_types::{NtStatus, Ptr, narrow, wide};

use crate::crtfmt::_vsnprintf;
use crate::ntbase::profile::NtQueryDebugFilterState;
use crate::ptr::{GuestPtr, addr_of};

/// The components whose texts are shown whatever the filters say: `DbgPrint`'s
/// and `DPFLTR_DEFAULT_ID` (the same run).
const UNFILTERED: u32 = u32::MAX;
const DEFAULT: u32 = 101;
/// The characters of a text.
const BUFFER: usize = 511;

fn print(prefix: Ptr, component: u32, level: u32, format: Ptr, args: Ptr) -> u32 {
    let unfiltered = matches!(component, UNFILTERED | DEFAULT);
    if !unfiltered && NtQueryDebugFilterState(component, level) != 1 {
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
/// `DbgPrintReturnControlC`'s, which differs for a kernel debugger alone
/// (inferred).
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
pub(crate) extern "C" fn dbg_print(format: Ptr, args: Ptr) -> u32 {
    if !crate::debug::being_debugged() {
        return NtStatus::SUCCESS.0;
    }
    print(0, UNFILTERED, 0, format, args)
}

/// `ULONG __cdecl DbgPrintEx(ULONG ComponentId, ULONG Level, PCSTR Format,
/// ...)`'s body.
#[cfg_attr(not(windows), allow(dead_code))] // likewise
pub(crate) extern "C" fn dbg_print_ex(component: u32, level: u32, format: Ptr, args: Ptr) -> u32 {
    print(0, component, level, format, args)
}

/// `ULONG DbgPrompt(PCCH Prompt, PCH Response, ULONG Length)`: a breakpoint,
/// which without a kernel debugger ends a program that does not handle it
/// (native run 52106714478, D1417); then no characters (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn DbgPrompt(_prompt: Ptr, _response: Ptr, _length: u32) -> u32 {
    crate::ptr::breakpoint();
    0
}
