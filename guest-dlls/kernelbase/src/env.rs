//! The environment and the command line, over the Rtl environment
//! functions.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice, addr_of, read_u16};
use nt_types::NtStatus;
use nt_types::abi::RtlUserProcessParameters;

use crate::base::{self, BuffPtr, FALSE, UnicodeString, Wide, bool_of, err, fail};
use crate::imports::{self, HeapBlock};
use nt_types::Ptr;

/// `DWORD GetEnvironmentVariableW(LPCWSTR lpName, LPWSTR lpBuffer, DWORD nSize)`: the
/// length without the NUL, or the size needed with it.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnvironmentVariableW(name: Ptr, buffer: Ptr, size: u32) -> u32 {
    let name = nt_types::wide(name);
    let buffer = nt_types::wide(buffer);
    let mut n = base::unicode_string(name);
    let max = (size as u64 * 2).min(0xFFFE) as u16;
    let mut v = UnicodeString { length: 0, maximum_length: max, buffer: BuffPtr::new(buffer) };
    let s = imports::RtlQueryEnvironmentVariable_U(0, addr_of(&mut n), addr_of(&mut v));
    if s == NtStatus::BUFFER_TOO_SMALL.to_raw() {
        return v.length as u32 / 2 + 1;
    }
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    let len = v.length as u32 / 2;
    if len >= size {
        return len + 1;
    }
    GuestPtr::<u16>::new(buffer).add(len as usize).write(0);
    base::set_error(err::SUCCESS);
    len
}

/// `DWORD GetEnvironmentVariableA(LPCSTR lpName, LPSTR lpBuffer, DWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetEnvironmentVariableA(name: Ptr, buffer: Ptr, size: u32) -> u32 {
    let name = nt_types::wide(name);
    let buffer = nt_types::wide(buffer);
    let (Some(w), Some(b)) = (Wide::from_ansi(name), HeapBlock::new(2 * 32768)) else {
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    let n = GetEnvironmentVariableW(nt_types::narrow(w.ptr()), nt_types::narrow(b.addr()), 32768);
    if n == 0 || n >= 32768 {
        return n;
    }
    base::to_ansi(b.addr(), n as usize, buffer, size as usize) as u32
}

/// `BOOL SetEnvironmentVariableW(LPCWSTR lpName, LPCWSTR lpValue)`: NULL removes it.
#[unsafe(no_mangle)]
pub extern "system" fn SetEnvironmentVariableW(name: Ptr, value: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let value = nt_types::wide(value);
    let mut n = base::unicode_string(name);
    let mut v = base::unicode_string(value);
    let vp = if value == 0 { 0 } else { addr_of(&mut v) };
    bool_of(imports::RtlSetEnvironmentVariable(0, addr_of(&mut n), vp))
}

/// `BOOL SetEnvironmentVariableA(LPCSTR lpName, LPCSTR lpValue)`
#[unsafe(no_mangle)]
pub extern "system" fn SetEnvironmentVariableA(name: Ptr, value: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let value = nt_types::wide(value);
    match (Wide::from_ansi(name), Wide::from_ansi(value)) {
        (Some(n), Some(v)) => SetEnvironmentVariableW(nt_types::narrow(n.ptr()), nt_types::narrow(v.ptr())),
        _ => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// The process's block and its size in units, with the PEB lock held by
/// the caller.
pub(crate) fn block() -> (u64, usize) {
    let b = field!(base::params(), RtlUserProcessParameters.environment).read();
    let mut i = 0usize;
    let units = GuestPtr::<u16>::new(nt_types::wide(b));
    while units.add(i).read() != 0 || units.add(i + 1).read() != 0 {
        i += 1;
    }
    (nt_types::wide(b), i + 2)
}

/// `LPWCH GetEnvironmentStringsW(void)`: a copy, freed with
/// `FreeEnvironmentStringsW`.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnvironmentStringsW() -> u64 {
    imports::RtlAcquirePebLock();
    let (b, n) = block();
    let copy = HeapBlock::new(2 * n as u64);
    if let Some(c) = &copy {
        ptr::copy(c.addr(), b, 2 * n as u64);
    }
    imports::RtlReleasePebLock();
    if copy.is_none() {
        base::set_error(err::NOT_ENOUGH_MEMORY);
    }
    // The program's, for `FreeEnvironmentStringsW`.
    copy.map_or(0, HeapBlock::into_raw)
}

/// `LPCH GetEnvironmentStringsA(void)` (also exported as
/// `GetEnvironmentStrings`): in the ANSI code page (D314).
#[unsafe(no_mangle)]
pub extern "system" fn GetEnvironmentStringsA() -> u64 {
    imports::RtlAcquirePebLock();
    let (b, n) = block();
    // In the ANSI code page (D314).
    let units = || GuestSlice::new(GuestPtr::<u16>::new(b), n).iter();
    let copy = HeapBlock::new(crate::ansi::encode_len(units()) as u64);
    if let Some(c) = &copy {
        let mut at = c.addr();
        crate::ansi::encode(units(), |c| {
            ptr::write_u8(at, c);
            at += 1;
        });
    }
    imports::RtlReleasePebLock();
    if copy.is_none() {
        base::set_error(err::NOT_ENOUGH_MEMORY);
    }
    // The program's, for `FreeEnvironmentStringsA`.
    copy.map_or(0, HeapBlock::into_raw)
}

/// `BOOL SetEnvironmentStringsW(LPWCH NewEnvironment)`: every variable of
/// the block, set one at a time over an emptied environment.
#[unsafe(no_mangle)]
pub extern "system" fn SetEnvironmentStringsW(new: Ptr) -> u32 {
    let new = nt_types::wide(new);
    if new == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    // Remove what is there, then set each entry.
    let Some(names) = HeapBlock::new(2 * 65536) else { return fail(err::NOT_ENOUGH_MEMORY) };
    loop {
        imports::RtlAcquirePebLock();
        let (b, _) = block();
        let first = read_u16(b);
        let mut len = 0usize;
        if first != 0 {
            while len < 65535 {
                let c = GuestPtr::<u16>::new(b).add(len).read();
                if c == 0 || (c == b'=' as u16 && len > 0) {
                    break;
                }
                GuestPtr::<u16>::new(names.addr()).add(len).write(c);
                len += 1;
            }
        }
        imports::RtlReleasePebLock();
        if first == 0 {
            break;
        }
        GuestPtr::<u16>::new(names.addr()).add(len).write(0);
        if SetEnvironmentVariableW(nt_types::narrow(names.addr()), 0) == FALSE {
            return FALSE;
        }
    }
    let mut at = new;
    while read_u16(at) != 0 {
        let n = ptr::wcslen(at);
        let eq = (1..n).find(|&i| GuestPtr::<u16>::new(at).add(i).read() == b'=' as u16);
        let Some(eq) = eq else { return fail(err::INVALID_PARAMETER) };
        ptr::copy(names.addr(), at, 2 * eq as u64);
        GuestPtr::<u16>::new(names.addr()).add(eq).write(0);
        if SetEnvironmentVariableW(nt_types::narrow(names.addr()), nt_types::narrow(at + 2 * (eq as u64 + 1))) == FALSE
        {
            return FALSE;
        }
        at += 2 * (n as u64 + 1);
    }
    base::TRUE
}

/// `DWORD ExpandEnvironmentStringsW(LPCWSTR lpSrc, LPWSTR lpDst, DWORD nSize)`: the
/// units needed with the NUL, written or not.
#[unsafe(no_mangle)]
pub extern "system" fn ExpandEnvironmentStringsW(src: Ptr, dst: Ptr, size: u32) -> u32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    let mut s = base::unicode_string(src);
    let max = (size as u64 * 2).min(0xFFFE) as u16;
    let mut d = UnicodeString { length: 0, maximum_length: max, buffer: BuffPtr::new(dst) };
    let mut ret = 0u32;
    let st = imports::RtlExpandEnvironmentStrings_U(0, addr_of(&mut s), addr_of(&mut d), addr_of(&mut ret));
    if st != 0 && st != NtStatus::BUFFER_TOO_SMALL.to_raw() {
        base::nt_error(st);
        return 0;
    }
    ret / 2
}

/// `DWORD ExpandEnvironmentStringsA(LPCSTR lpSrc, LPSTR lpDst, DWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn ExpandEnvironmentStringsA(src: Ptr, dst: Ptr, size: u32) -> u32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    let (Some(w), Some(b)) = (Wide::from_ansi(src), HeapBlock::new(2 * 32768)) else {
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    let n = ExpandEnvironmentStringsW(nt_types::narrow(w.ptr()), nt_types::narrow(b.addr()), 32768);
    if n == 0 || n > 32768 {
        return n;
    }
    let r = base::to_ansi(b.addr(), n as usize - 1, dst, size as usize);
    if r < n as usize { r as u32 + 1 } else { n }
}

/// `LPWSTR GetCommandLineW(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCommandLineW() -> u64 {
    field!(field!(base::params(), RtlUserProcessParameters.command_line), UnicodeString.buffer).read().addr()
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
    let Some(a) = HeapBlock::new(n as u64 + 1) else { return 0 };
    base::to_ansi(w, n, a.addr(), n + 1);
    // Kept for the rest of the process.
    let a = a.into_raw();
    COMMAND_LINE_A.store(a, Ordering::Relaxed);
    a
}
