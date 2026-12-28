//! Private namespaces (D1300, D1445): boundary descriptors, and the aliases a
//! process knows its namespaces by.
//!
//! A namespace is an NT object directory without a name, found by its
//! boundary descriptor. `CreatePrivateNamespace` and `OpenPrivateNamespace`
//! give this process an alias for it, and the object functions take
//! `alias\name` for an object in it (Learn, "Object Namespaces"): such a name
//! is opened with the namespace's handle as the root directory ([`of_name`]).

use alloc::boxed::Box;
use core::mem::ManuallyDrop;

use guest_common::sync::SpinLock;
use guest_common::try_box;
use nt_types::NtStatus;
use nt_types::abi::{BuffPtr, SecurityAttributes, UnicodeString};
use rtl::case::upcase;

use crate::answer::{R, Win32, boolean, check, or, or_null};
use crate::handle::Handle;
use crate::imports::ProcessHeap;
use crate::nt::{self, Sid, imports as ntdll};
use crate::owned::Owned;
use crate::ptr::GuestPtr;
use crate::text::{Char, Text, Units, units_of};

/// `DIRECTORY_ALL_ACCESS`.
const ALL_ACCESS: u32 = 0xF_000F;
/// `PRIVATE_NAMESPACE_FLAG_DESTROY`.
const DESTROY: u32 = 1;
/// `ERROR_DUP_NAME`.
const DUP_NAME: Win32 = Win32(52);

const BACKSLASH: u16 = b'\\' as u16;

/// One alias, and the ones before it.
struct Alias {
    /// In capitals: the case of the letters does not count (native run 52289337856).
    text: Units,
    space: Owned,
    /// How many threads open a name in it just now.
    users: u32,
    /// `ClosePrivateNamespace` was called: nobody finds it any more, and the last of
    /// `users` closes it.
    closed: bool,
    next: Aliases,
}

type Aliases = Option<Box<Alias, ProcessHeap>>;

static ALIASES: SpinLock<Aliases> = SpinLock::new(None);

/// The place in the list of the first alias that `matches`, or the end of it.
fn find(mut link: &mut Aliases, matches: impl Fn(&Alias) -> bool) -> &mut Aliases {
    while link.as_deref().is_some_and(|a| !matches(a)) {
        link = &mut link.as_mut().expect("it has just been looked at").next;
    }
    link
}

/// A namespace whose handle stays open while this is there.
pub(crate) struct Held(Handle);

impl Held {
    pub fn handle(&self) -> Handle {
        self.0
    }

    /// Let go of it: the handle closes when it was the last use of a closed one.
    fn end(self) -> R<()> {
        ManuallyDrop::new(self).let_go().map_or(Ok(()), |space| check(ntdll::NtClose(space.into_handle())))
    }

    fn let_go(&self) -> Option<Owned> {
        let mut aliases = ALIASES.lock();
        let link = find(&mut aliases, |a| a.space.handle() == self.0 && a.users != 0);
        let alias = link.as_mut()?;
        alias.users -= 1;
        if alias.users != 0 || !alias.closed {
            return None;
        }
        let mut alias = link.take()?;
        *link = alias.next.take();
        drop(aliases);
        let Alias { space, .. } = *alias;
        Some(space)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.let_go();
    }
}

/// The namespace that `name` is in, by its alias before the first backslash, and the
/// name in it.
pub(crate) fn of_name(name: &[u16]) -> Option<(Held, &[u16])> {
    let end = name.iter().position(|&u| u == BACKSLASH)?;
    let is = |a: &Alias| a.text.len() == end && a.text.iter().zip(name).all(|(&u, &v)| u == upcase(v));
    let mut aliases = ALIASES.lock();
    let alias = find(&mut aliases, |a| !a.closed && is(a)).as_mut()?;
    alias.users += 1;
    Some((Held(alias.space.handle()), &name[end + 1..]))
}

/// Give the namespace that `open` opens the alias at `alias`. Any text will do, though
/// no name is in a namespace whose alias is empty or has a backslash (native run
/// 52289337856).
fn named<T: Char>(alias: GuestPtr<T>, open: impl FnOnce(GuestPtr<Handle>) -> NtStatus) -> R<Handle> {
    let alias = Text::optional(alias)?;
    let mut text = units_of(alias.as_ref().map_or(&[], Text::units))?;
    text.iter_mut().for_each(|u| *u = upcase(*u));
    let mut h = Handle::NULL;
    check(open(GuestPtr::of(&mut h)))?;
    let alias = Alias { text, space: Owned::new(h), users: 0, closed: false, next: None };
    let mut alias = try_box!(alias, ProcessHeap::new()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    let mut aliases = ALIASES.lock();
    // One alias names one namespace in a process (run 51923981536, D1401).
    if find(&mut aliases, |a| !a.closed && a.text == alias.text).is_some() {
        drop(aliases);
        return Err(DUP_NAME);
    }
    alias.next = aliases.take();
    *aliases = Some(alias);
    // The last error stays as it was (run 52106714478, D1417).
    Ok(h)
}

/// A boundary descriptor, which only ntdll looks into.
pub enum Boundary {}

fn create<T: Char>(
    security: GuestPtr<SecurityAttributes>,
    boundary: GuestPtr<Boundary>,
    alias: GuestPtr<T>,
) -> R<Handle> {
    if nt::inherit(security) != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    named(alias, |h| ntdll::NtCreatePrivateNamespace(h, ALL_ACCESS, GuestPtr::null(), boundary))
}

fn open<T: Char>(boundary: GuestPtr<Boundary>, alias: GuestPtr<T>) -> R<Handle> {
    named(alias, |h| ntdll::NtOpenPrivateNamespace(h, ALL_ACCESS, GuestPtr::null(), boundary))
}

/// `HANDLE CreatePrivateNamespaceW(LPSECURITY_ATTRIBUTES
/// lpPrivateNamespaceAttributes, LPVOID lpBoundaryDescriptor, LPCWSTR
/// lpAliasPrefix)`. The attributes' security descriptor is not applied, as
/// for the other objects created here. A handle to be inherited is
/// `ERROR_INVALID_PARAMETER` (run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn CreatePrivateNamespaceW(
    security: GuestPtr<SecurityAttributes>,
    boundary: GuestPtr<Boundary>,
    alias: GuestPtr<u16>,
) -> Handle {
    or_null(create(security, boundary, alias))
}

/// `HANDLE CreatePrivateNamespaceA(LPSECURITY_ATTRIBUTES
/// lpPrivateNamespaceAttributes, LPVOID lpBoundaryDescriptor, LPCSTR
/// lpAliasPrefix)`
#[unsafe(no_mangle)]
pub extern "system" fn CreatePrivateNamespaceA(
    security: GuestPtr<SecurityAttributes>,
    boundary: GuestPtr<Boundary>,
    alias: GuestPtr<u8>,
) -> Handle {
    or_null(create(security, boundary, alias))
}

/// `HANDLE OpenPrivateNamespaceW(LPVOID lpBoundaryDescriptor, LPCWSTR
/// lpAliasPrefix)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenPrivateNamespaceW(boundary: GuestPtr<Boundary>, alias: GuestPtr<u16>) -> Handle {
    or_null(open(boundary, alias))
}

/// `HANDLE OpenPrivateNamespaceA(LPVOID lpBoundaryDescriptor, LPCSTR
/// lpAliasPrefix)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenPrivateNamespaceA(boundary: GuestPtr<Boundary>, alias: GuestPtr<u8>) -> Handle {
    or_null(open(boundary, alias))
}

/// Take the alias from the namespace `handle`, and hold it once more to end it.
fn forget(handle: Handle, flags: u32) -> R<Held> {
    let mut aliases = ALIASES.lock();
    let link = find(&mut aliases, |a| !a.closed && a.space.handle() == handle);
    let alias = link.as_mut().ok_or(Win32::INVALID_HANDLE)?;
    if flags & !DESTROY != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    alias.closed = true;
    alias.users += 1;
    Ok(Held(handle))
}

/// `BOOLEAN ClosePrivateNamespace(HANDLE Handle, ULONG Flags)`: the alias
/// goes with the handle; `PRIVATE_NAMESPACE_FLAG_DESTROY` ends the namespace
/// first. A handle that is no namespace of this process is
/// `ERROR_INVALID_HANDLE`, another flag `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn ClosePrivateNamespace(handle: Handle, flags: u32) -> u8 {
    let closed = forget(handle, flags).and_then(|space| {
        let destroy = flags & DESTROY != 0;
        let ended = if destroy { check(ntdll::NtDeletePrivateNamespace(handle)) } else { Ok(()) };
        ended.and(space.end())
    });
    boolean(closed) as u8
}

fn describe<T: Char>(name: GuestPtr<T>, flags: u32) -> R<GuestPtr<Boundary>> {
    let Some(name) = Text::optional(name)? else { return Ok(GuestPtr::null()) };
    let units = name.units();
    if units.is_empty() || units.len() > 0x7FFE {
        return Ok(GuestPtr::null());
    }
    let mut name = UnicodeString::counted(BuffPtr::of(units), units.len());
    Ok(ntdll::RtlCreateBoundaryDescriptor(GuestPtr::of(&mut name), flags))
}

/// `HANDLE CreateBoundaryDescriptorW(LPCWSTR Name, ULONG Flags)`: the
/// descriptor itself. NULL without a name, and for a name or flags that
/// `RtlCreateBoundaryDescriptor` does not take; the last error stays as it was (native
/// run 52289337856: the `ERROR_ACCESS_DENIED` of D1417 was an earlier call's).
#[unsafe(no_mangle)]
pub extern "system" fn CreateBoundaryDescriptorW(name: GuestPtr<u16>, flags: u32) -> GuestPtr<Boundary> {
    or(describe(name, flags), GuestPtr::null())
}

/// `HANDLE CreateBoundaryDescriptorA(LPCSTR Name, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateBoundaryDescriptorA(name: GuestPtr<u8>, flags: u32) -> GuestPtr<Boundary> {
    or(describe(name, flags), GuestPtr::null())
}

/// `BOOL AddSIDToBoundaryDescriptor(HANDLE *BoundaryDescriptor, PSID
/// RequiredSid)`: the descriptor may move, so its place is written.
#[unsafe(no_mangle)]
pub extern "system" fn AddSIDToBoundaryDescriptor(descriptor: GuestPtr<GuestPtr<Boundary>>, sid: GuestPtr<Sid>) -> u32 {
    boolean(check(ntdll::RtlAddSIDToBoundaryDescriptor(descriptor, sid)))
}

/// `BOOL AddIntegrityLabelToBoundaryDescriptor(HANDLE *BoundaryDescriptor,
/// PSID IntegrityLabel)`
#[unsafe(no_mangle)]
pub extern "system" fn AddIntegrityLabelToBoundaryDescriptor(
    descriptor: GuestPtr<GuestPtr<Boundary>>,
    label: GuestPtr<Sid>,
) -> u32 {
    boolean(check(ntdll::RtlAddIntegrityLabelToBoundaryDescriptor(descriptor, label)))
}

/// `VOID DeleteBoundaryDescriptor(HANDLE BoundaryDescriptor)`
#[unsafe(no_mangle)]
pub extern "system" fn DeleteBoundaryDescriptor(descriptor: GuestPtr<Boundary>) {
    if !descriptor.is_null() {
        ntdll::RtlDeleteBoundaryDescriptor(descriptor);
    }
}
