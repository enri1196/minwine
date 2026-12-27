//! `LookupPrivilegeNameA/W` and `LookupPrivilegeDisplayNameA/W` (M11,
//! D1281), over `rtl::privilege`'s table. The LSA of another computer is
//! not reached: a name that is not this computer's is
//! `RPC_S_SERVER_UNAVAILABLE`, as `LookupPrivilegeValueW`'s (D798).

use guest_common::ptr::{GuestPtr, read_u32, wcslen, write_u32};
use nt_types::{Ptr, wide};

use crate::ansi::fail;
use crate::old::Wide;

const NOT_ENOUGH_MEMORY: u32 = 8;
const INVALID_PARAMETER: u32 = 87;
const INSUFFICIENT_BUFFER: u32 = 122;
const NO_SUCH_PRIVILEGE: u32 = 1313;
const RPC_S_SERVER_UNAVAILABLE: u32 = 1722;
/// The display names' language, US English.
const LANG_EN_US: u32 = 0x0409;

/// `text`, which is ASCII, in the caller's buffer of `*size` characters.
/// Learn: a short buffer gets the size with the NUL, a success the length
/// without it.
fn put(text: &str, out: u64, size: u64, unicode: bool) -> u32 {
    let len = text.len() as u32;
    let room = read_u32(size);
    if out == 0 || room <= len {
        write_u32(size, len + 1);
        return fail(INSUFFICIENT_BUFFER);
    }
    for (i, b) in text.bytes().chain([0]).enumerate() {
        if unicode {
            GuestPtr::<u16>::new(out).add(i).write(b.into());
        } else {
            GuestPtr::<u8>::new(out).add(i).write(b);
        }
    }
    write_u32(size, len);
    1
}

/// A LUID that is no privilege's is `ERROR_NO_SUCH_PRIVILEGE`; a NULL LUID
/// or size is `ERROR_INVALID_PARAMETER` (inferred).
fn name(system: u64, luid: Ptr, out: Ptr, size: Ptr, unicode: bool) -> u32 {
    if luid == 0 || size == 0 {
        return fail(INVALID_PARAMETER);
    }
    if !crate::old::local(system) {
        return fail(RPC_S_SERVER_UNAVAILABLE);
    }
    let luid = GuestPtr::<u32>::new(wide(luid));
    match rtl::privilege::name(luid.read(), luid.add(1).read() as i32) {
        Some(n) => put(n, wide(out), wide(size), unicode),
        None => fail(NO_SUCH_PRIVILEGE),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn LookupPrivilegeNameW(system: Ptr, luid: Ptr, out: Ptr, size: Ptr) -> u32 {
    name(wide(system), luid, out, size, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn LookupPrivilegeNameA(system: Ptr, luid: Ptr, out: Ptr, size: Ptr) -> u32 {
    let Some(system) = Wide::from_ansi(wide(system)) else { return fail(NOT_ENOUGH_MEMORY) };
    name(system.ptr(), luid, out, size, false)
}

/// The name in English, whatever the thread's language. Learn has no name
/// for a user right that is no privilege: `ERROR_NO_SUCH_PRIVILEGE`.
fn display(system: u64, name: u64, out: Ptr, size: Ptr, language: Ptr, unicode: bool) -> u32 {
    if name == 0 || size == 0 {
        return fail(INVALID_PARAMETER);
    }
    if !crate::old::local(system) {
        return fail(RPC_S_SERVER_UNAVAILABLE);
    }
    let units = GuestPtr::<u16>::new(name);
    let Some(text) = rtl::privilege::display((0..wcslen(name)).map(|i| units.add(i).read())) else {
        return fail(NO_SUCH_PRIVILEGE);
    };
    let ok = put(text, wide(out), wide(size), unicode);
    if ok != 0 && language != 0 {
        write_u32(wide(language), LANG_EN_US);
    }
    ok
}

#[unsafe(no_mangle)]
pub extern "system" fn LookupPrivilegeDisplayNameW(system: Ptr, name: Ptr, out: Ptr, size: Ptr, language: Ptr) -> u32 {
    display(wide(system), wide(name), out, size, language, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn LookupPrivilegeDisplayNameA(system: Ptr, name: Ptr, out: Ptr, size: Ptr, language: Ptr) -> u32 {
    let (Some(system), Some(name)) = (Wide::from_ansi(wide(system)), Wide::from_ansi(wide(name))) else {
        return fail(NOT_ENOUGH_MEMORY);
    };
    display(system.ptr(), name.ptr(), out, size, language, false)
}
