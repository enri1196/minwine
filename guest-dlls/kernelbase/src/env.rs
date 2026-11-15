//! The environment and the command line, over the Rtl environment
//! functions.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::ptr::{self, addr_of, read_u16, read_u64};
use nt_types::NtStatus;
use nt_types::layout::process_parameters as pp;

use crate::base::{self, Block, FALSE, UnicodeString, Wide, bool_of, err, fail};
use crate::imports;

/// `DWORD GetEnvironmentVariableW(LPCWSTR lpName, LPWSTR lpBuffer, DWORD nSize)`: the
/// length without the NUL, or the size needed with it.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnvironmentVariableW(name: u64, buffer: u64, size: u32) -> u32 {
    let mut n = UnicodeString::of(name);
    let max = (size as u64 * 2).min(0xFFFE) as u16;
    let mut v = UnicodeString { len: 0, max, buf: buffer };
    let s = imports::RtlQueryEnvironmentVariable_U(0, n.addr(), v.addr());
    if s == NtStatus::BUFFER_TOO_SMALL.to_raw() {
        return v.len as u32 / 2 + 1;
    }
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    let len = v.len as u32 / 2;
    if len >= size {
        return len + 1;
    }
    ptr::write_u16(buffer + 2 * len as u64, 0);
    base::set_error(err::SUCCESS);
    len
}

/// `DWORD GetEnvironmentVariableA(LPCSTR lpName, LPSTR lpBuffer, DWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetEnvironmentVariableA(name: u64, buffer: u64, size: u32) -> u32 {
    let (Some(w), Some(b)) = (Wide::from_ansi(name), Block::new(2 * 32768)) else {
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    let n = GetEnvironmentVariableW(w.ptr(), b.0, 32768);
    if n == 0 || n >= 32768 {
        return n;
    }
    base::to_ansi(b.0, n as usize, buffer, size as usize) as u32
}

/// `BOOL SetEnvironmentVariableW(LPCWSTR lpName, LPCWSTR lpValue)`: NULL removes it.
#[unsafe(no_mangle)]
pub extern "system" fn SetEnvironmentVariableW(name: u64, value: u64) -> u32 {
    let mut n = UnicodeString::of(name);
    let mut v = UnicodeString::of(value);
    let vp = if value == 0 { 0 } else { v.addr() };
    bool_of(imports::RtlSetEnvironmentVariable(0, n.addr(), vp))
}

/// `BOOL SetEnvironmentVariableA(LPCSTR lpName, LPCSTR lpValue)`
#[unsafe(no_mangle)]
pub extern "system" fn SetEnvironmentVariableA(name: u64, value: u64) -> u32 {
    match (Wide::from_ansi(name), Wide::from_ansi(value)) {
        (Some(n), Some(v)) => SetEnvironmentVariableW(n.ptr(), v.ptr()),
        _ => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// The process's block and its size in units, with the PEB lock held by
/// the caller.
pub(crate) fn block() -> (u64, usize) {
    let b = read_u64(base::params() + pp::ENVIRONMENT as u64);
    let mut i = 0usize;
    while read_u16(b + 2 * i as u64) != 0 || read_u16(b + 2 * i as u64 + 2) != 0 {
        i += 1;
    }
    (b, i + 2)
}

/// `LPWCH GetEnvironmentStringsW(void)`: a copy, freed with
/// `FreeEnvironmentStringsW`.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnvironmentStringsW() -> u64 {
    imports::RtlAcquirePebLock();
    let (b, n) = block();
    let copy = base::alloc(2 * n as u64);
    if copy != 0 {
        ptr::copy(copy, b, 2 * n as u64);
    }
    imports::RtlReleasePebLock();
    if copy == 0 {
        base::set_error(err::NOT_ENOUGH_MEMORY);
    }
    copy
}

/// `LPCH GetEnvironmentStringsA(void)` (also exported as
/// `GetEnvironmentStrings`): in the ANSI code page (D314).
#[unsafe(no_mangle)]
pub extern "system" fn GetEnvironmentStringsA() -> u64 {
    imports::RtlAcquirePebLock();
    let (b, n) = block();
    // In the ANSI code page (D314).
    let units = || (0..n as u64).map(|i| read_u16(b + 2 * i));
    let copy = base::alloc(crate::ansi::encode_len(units()) as u64);
    if copy != 0 {
        let mut at = copy;
        crate::ansi::encode(units(), |c| {
            ptr::write_u8(at, c);
            at += 1;
        });
    }
    imports::RtlReleasePebLock();
    if copy == 0 {
        base::set_error(err::NOT_ENOUGH_MEMORY);
    }
    copy
}

/// `BOOL FreeEnvironmentStringsW(LPWCH penv)`
#[unsafe(no_mangle)]
pub extern "system" fn FreeEnvironmentStringsW(p: u64) -> u32 {
    crate::memory::HeapFree(base::process_heap(), 0, p)
}

/// `BOOL FreeEnvironmentStringsA(LPCH penv)`
#[unsafe(no_mangle)]
pub extern "system" fn FreeEnvironmentStringsA(p: u64) -> u32 {
    crate::memory::HeapFree(base::process_heap(), 0, p)
}

/// `BOOL SetEnvironmentStringsW(LPWCH NewEnvironment)`: every variable of
/// the block, set one at a time over an emptied environment.
#[unsafe(no_mangle)]
pub extern "system" fn SetEnvironmentStringsW(new: u64) -> u32 {
    if new == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    // Remove what is there, then set each entry.
    let Some(names) = Block::new(2 * 65536) else { return fail(err::NOT_ENOUGH_MEMORY) };
    loop {
        imports::RtlAcquirePebLock();
        let (b, _) = block();
        let first = read_u16(b);
        let mut len = 0usize;
        if first != 0 {
            while len < 65535 {
                let c = read_u16(b + 2 * len as u64);
                if c == 0 || (c == b'=' as u16 && len > 0) {
                    break;
                }
                ptr::write_u16(names.0 + 2 * len as u64, c);
                len += 1;
            }
        }
        imports::RtlReleasePebLock();
        if first == 0 {
            break;
        }
        ptr::write_u16(names.0 + 2 * len as u64, 0);
        if SetEnvironmentVariableW(names.0, 0) == FALSE {
            return FALSE;
        }
    }
    let mut at = new;
    while read_u16(at) != 0 {
        let n = ptr::wcslen(at);
        let eq = (1..n).find(|&i| read_u16(at + 2 * i as u64) == b'=' as u16);
        let Some(eq) = eq else { return fail(err::INVALID_PARAMETER) };
        ptr::copy(names.0, at, 2 * eq as u64);
        ptr::write_u16(names.0 + 2 * eq as u64, 0);
        if SetEnvironmentVariableW(names.0, at + 2 * (eq as u64 + 1)) == FALSE {
            return FALSE;
        }
        at += 2 * (n as u64 + 1);
    }
    base::TRUE
}

/// `DWORD ExpandEnvironmentStringsW(LPCWSTR lpSrc, LPWSTR lpDst, DWORD nSize)`: the
/// units needed with the NUL, written or not.
#[unsafe(no_mangle)]
pub extern "system" fn ExpandEnvironmentStringsW(src: u64, dst: u64, size: u32) -> u32 {
    let mut s = UnicodeString::of(src);
    let max = (size as u64 * 2).min(0xFFFE) as u16;
    let mut d = UnicodeString { len: 0, max, buf: dst };
    let mut ret = 0u32;
    let st = imports::RtlExpandEnvironmentStrings_U(0, s.addr(), d.addr(), addr_of(&mut ret));
    if st != 0 && st != NtStatus::BUFFER_TOO_SMALL.to_raw() {
        base::nt_error(st);
        return 0;
    }
    ret / 2
}

/// `DWORD ExpandEnvironmentStringsA(LPCSTR lpSrc, LPSTR lpDst, DWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn ExpandEnvironmentStringsA(src: u64, dst: u64, size: u32) -> u32 {
    let (Some(w), Some(b)) = (Wide::from_ansi(src), Block::new(2 * 32768)) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let n = ExpandEnvironmentStringsW(w.ptr(), b.0, 32768);
    if n == 0 || n > 32768 {
        return n;
    }
    let r = base::to_ansi(b.0, n as usize - 1, dst, size as usize);
    if r < n as usize { r as u32 + 1 } else { n }
}

/// `LPWSTR GetCommandLineW(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCommandLineW() -> u64 {
    read_u64(base::params() + pp::COMMAND_LINE as u64 + 8)
}

static COMMAND_LINE_A: AtomicU64 = AtomicU64::new(0);

/// `LPSTR GetCommandLineA(void)`: made once, in code page 1252.
#[unsafe(no_mangle)]
pub extern "system" fn GetCommandLineA() -> u64 {
    let a = COMMAND_LINE_A.load(Ordering::Relaxed);
    if a != 0 {
        return a;
    }
    let w = GetCommandLineW();
    let n = ptr::wcslen(w);
    let a = base::alloc(n as u64 + 1);
    if a != 0 {
        base::to_ansi(w, n, a, n + 1);
        COMMAND_LINE_A.store(a, Ordering::Relaxed);
    }
    a
}
