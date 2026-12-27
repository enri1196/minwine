//! Private namespaces (D1300): boundary descriptors, and the aliases a
//! process knows its namespaces by.
//!
//! A namespace is an NT object directory without a name, found by its
//! boundary descriptor. `CreatePrivateNamespace` and `OpenPrivateNamespace`
//! give this process an alias for it, and the object functions take
//! `alias\name` for an object in it (Learn, "Object Namespaces"): such a name
//! is opened with the namespace's handle as the root directory ([`root_of`]).

use guest_common::ptr::{self, GuestPtr, addr_of};
use guest_common::sync::SpinLock;
use nt_types::{NtStatus, Ptr, SPtr, narrow, wide, wide_s};

use crate::base::{self, BuffPtr, FALSE, TRUE, UnicodeString, err};
use crate::imports::{self, HeapBlock};

/// `DIRECTORY_ALL_ACCESS`.
const ALL_ACCESS: u32 = 0xF_000F;
/// `PRIVATE_NAMESPACE_FLAG_DESTROY`.
const DESTROY: u32 = 1;

/// One alias: the next one's address, the namespace's handle and how many
/// characters the alias has, which follow in the same heap block.
type Alias = [u64; 3];

const HEAD: u64 = size_of::<Alias>() as u64;

/// The first of the process's aliases.
static ALIASES: SpinLock<u64> = SpinLock::new(0);

/// The alias at `at` that `matches`, with the address of the link to it.
fn find(first: &mut u64, matches: impl Fn(&Alias, u64) -> bool) -> Option<(u64, u64, Alias)> {
    let (mut link, mut at) = (addr_of(first), *first);
    while at != 0 {
        let a = GuestPtr::<Alias>::new(at).read();
        if matches(&a, at + HEAD) {
            return Some((link, at, a));
        }
        (link, at) = (at, a[0]);
    }
    None
}

fn same(a: u64, b: u64, units: usize) -> bool {
    ptr::bytes(a, 2 * units) == ptr::bytes(b, 2 * units)
}

/// The namespace that the name of `n` characters at `name` is in, by its
/// alias before the first backslash: its handle, and where the name in it
/// starts. The alias is compared exactly, as `Global` and `Local` are
/// (inferred).
pub(crate) fn root_of(name: u64, n: usize) -> Option<(u64, usize)> {
    let units = (0..n).position(|i| GuestPtr::<u16>::new(name).add(i).read() == u16::from(b'\\'))?;
    let mut first = ALIASES.lock();
    find(&mut first, |a, text| a[2] == units as u64 && same(text, name, units)).map(|(_, _, a)| (a[1], units + 1))
}

/// Give the namespace that `open` opens the alias at `alias`.
fn named(alias: u64, open: impl FnOnce(u64) -> u32) -> u64 {
    let fail = |e| {
        base::set_error(e);
        0
    };
    let units = if alias == 0 { 0 } else { ptr::wcslen(alias) };
    // An empty alias, or one that no name could start with (inferred).
    if units == 0 || ptr::bytes(alias, 2 * units).as_chunks::<2>().0.contains(&[b'\\', 0]) {
        return fail(err::INVALID_PARAMETER);
    }
    let Some(block) = HeapBlock::new(HEAD + 2 * units as u64) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let mut h = 0u64;
    let s = open(addr_of(&mut h));
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    let mut first = ALIASES.lock();
    // One alias names one namespace in a process (run 51923981536, D1401).
    if find(&mut first, |a, text| a[2] == units as u64 && same(text, alias, units)).is_some() {
        drop(first);
        imports::NtClose(h);
        return fail(err::DUP_NAME);
    }
    ptr::copy(block.addr() + HEAD, alias, 2 * units as u64);
    GuestPtr::<Alias>::new(block.addr()).write([*first, h, units as u64]);
    *first = block.into_raw();
    // The last error stays as it was (run 52106714478, D1417).
    h
}

/// `HANDLE CreatePrivateNamespaceW(LPSECURITY_ATTRIBUTES
/// lpPrivateNamespaceAttributes, LPVOID lpBoundaryDescriptor, LPCWSTR
/// lpAliasPrefix)`. The attributes' security descriptor is not applied, as
/// for the other objects created here. A handle to be inherited is
/// `ERROR_INVALID_PARAMETER` (run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn CreatePrivateNamespaceW(sa: Ptr, boundary: Ptr, alias: Ptr) -> u64 {
    if base::inherit(wide(sa)) != 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    named(wide(alias), |h| imports::NtCreatePrivateNamespace(h, ALL_ACCESS, 0, wide(boundary)))
}

/// `HANDLE CreatePrivateNamespaceA(LPSECURITY_ATTRIBUTES
/// lpPrivateNamespaceAttributes, LPVOID lpBoundaryDescriptor, LPCSTR
/// lpAliasPrefix)`
#[unsafe(no_mangle)]
pub extern "system" fn CreatePrivateNamespaceA(sa: Ptr, boundary: Ptr, alias: Ptr) -> u64 {
    crate::sync::with_wide(wide(alias), |w| CreatePrivateNamespaceW(sa, boundary, narrow(w)))
}

/// `HANDLE OpenPrivateNamespaceW(LPVOID lpBoundaryDescriptor, LPCWSTR
/// lpAliasPrefix)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenPrivateNamespaceW(boundary: Ptr, alias: Ptr) -> u64 {
    named(wide(alias), |h| imports::NtOpenPrivateNamespace(h, ALL_ACCESS, 0, wide(boundary)))
}

/// `HANDLE OpenPrivateNamespaceA(LPVOID lpBoundaryDescriptor, LPCSTR
/// lpAliasPrefix)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenPrivateNamespaceA(boundary: Ptr, alias: Ptr) -> u64 {
    crate::sync::with_wide(wide(alias), |w| OpenPrivateNamespaceW(boundary, narrow(w)))
}

/// `BOOLEAN ClosePrivateNamespace(HANDLE Handle, ULONG Flags)`: the alias
/// goes with the handle; `PRIVATE_NAMESPACE_FLAG_DESTROY` ends the namespace
/// first. A handle that is no namespace of this process is
/// `ERROR_INVALID_HANDLE`, another flag `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn ClosePrivateNamespace(handle: SPtr, flags: u32) -> u8 {
    let handle = wide_s(handle);
    if flags & !DESTROY != 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let mut first = ALIASES.lock();
    let Some((link, at, a)) = find(&mut first, |a, _| a[1] == handle) else {
        drop(first);
        base::set_error(err::INVALID_HANDLE);
        return 0;
    };
    // The next one's address is an alias's first word, so `link` is its place.
    GuestPtr::<u64>::new(link).write(a[0]);
    drop(first);
    drop(HeapBlock::from_raw(at));
    let s = if flags & DESTROY != 0 { imports::NtDeletePrivateNamespace(handle) } else { 0 };
    let closed = imports::NtClose(handle);
    match if s != 0 { s } else { closed } {
        0 => 1,
        s => {
            base::nt_error(s);
            0
        }
    }
}

/// `HANDLE CreateBoundaryDescriptorW(LPCWSTR Name, ULONG Flags)`: the
/// descriptor itself. NULL with `ERROR_ACCESS_DENIED` without a name (run
/// 52106714478, D1417), and for a name or flags `RtlCreateBoundaryDescriptor`
/// does not take (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CreateBoundaryDescriptorW(name: Ptr, flags: u32) -> u64 {
    let name = wide(name);
    let units = if name == 0 { 0 } else { ptr::wcslen(name) };
    let p = if units == 0 || units > 0x7FFE {
        0
    } else {
        let mut us = UnicodeString::counted(BuffPtr::new(name), units);
        imports::RtlCreateBoundaryDescriptor(addr_of(&mut us), flags)
    };
    if p == 0 {
        base::set_error(err::ACCESS_DENIED);
    }
    p
}

/// `HANDLE CreateBoundaryDescriptorA(LPCSTR Name, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateBoundaryDescriptorA(name: Ptr, flags: u32) -> u64 {
    crate::sync::with_wide(wide(name), |w| CreateBoundaryDescriptorW(narrow(w), flags))
}

fn done(s: u32) -> u32 {
    if NtStatus(s).is_success() {
        return TRUE;
    }
    base::nt_error(s);
    FALSE
}

/// `BOOL AddSIDToBoundaryDescriptor(HANDLE *BoundaryDescriptor, PSID
/// RequiredSid)`
#[unsafe(no_mangle)]
pub extern "system" fn AddSIDToBoundaryDescriptor(slot: Ptr, sid: Ptr) -> u32 {
    done(imports::RtlAddSIDToBoundaryDescriptor(wide(slot), wide(sid)))
}

/// `BOOL AddIntegrityLabelToBoundaryDescriptor(HANDLE *BoundaryDescriptor,
/// PSID IntegrityLabel)`
#[unsafe(no_mangle)]
pub extern "system" fn AddIntegrityLabelToBoundaryDescriptor(slot: Ptr, sid: Ptr) -> u32 {
    done(imports::RtlAddIntegrityLabelToBoundaryDescriptor(wide(slot), wide(sid)))
}

/// `VOID DeleteBoundaryDescriptor(HANDLE BoundaryDescriptor)`
#[unsafe(no_mangle)]
pub extern "system" fn DeleteBoundaryDescriptor(p: Ptr) {
    if p != 0 {
        imports::RtlDeleteBoundaryDescriptor(wide(p));
    }
}
