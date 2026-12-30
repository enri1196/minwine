//! Object directories, symbolic links, private namespaces and object
//! comparison (D1300): `ntobapi.h`'s prototypes over the gate.

use guest_common::handle::Handle;
use nt_types::abi::{ObjectAttributes, UnicodeString};
use nt_types::{NtStatus, Sysno};

use crate::ptr::GuestPtr;
use crate::secabi::BoundaryHead;
use crate::stubs::{Slot, call};

/// `NTSTATUS NtCreateDirectoryObjectEx(PHANDLE DirectoryHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, HANDLE
/// ShadowDirectoryHandle, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateDirectoryObjectEx(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    shadow: Handle,
    flags: u32,
) -> NtStatus {
    call(Sysno::NtCreateDirectoryObjectEx, &[handle.slot(), access.slot(), oa.slot(), shadow.slot(), flags.slot()])
}

/// `NTSTATUS NtCreateSymbolicLinkObject(PHANDLE LinkHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, PCUNICODE_STRING
/// LinkTarget)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateSymbolicLinkObject(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    target: GuestPtr<UnicodeString>,
) -> NtStatus {
    call(Sysno::NtCreateSymbolicLinkObject, &[handle.slot(), access.slot(), oa.slot(), target.slot()])
}

/// `NTSTATUS NtSetInformationSymbolicLink(HANDLE LinkHandle,
/// SYMBOLIC_LINK_INFO_CLASS SymbolicLinkInformationClass, PVOID
/// SymbolicLinkInformation, ULONG SymbolicLinkInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationSymbolicLink(
    link: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
) -> NtStatus {
    call(Sysno::NtSetInformationSymbolicLink, &[link.slot(), class.slot(), info.slot(), length.slot()])
}

/// `NTSTATUS NtMakeTemporaryObject(HANDLE Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtMakeTemporaryObject(object: Handle) -> NtStatus {
    call(Sysno::NtMakeTemporaryObject, &[object.slot()])
}

/// `NTSTATUS NtMakePermanentObject(HANDLE Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtMakePermanentObject(object: Handle) -> NtStatus {
    call(Sysno::NtMakePermanentObject, &[object.slot()])
}

/// `NTSTATUS NtCreatePrivateNamespace(PHANDLE NamespaceHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes,
/// POBJECT_BOUNDARY_DESCRIPTOR BoundaryDescriptor)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreatePrivateNamespace(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    boundary: GuestPtr<BoundaryHead>,
) -> NtStatus {
    call(Sysno::NtCreatePrivateNamespace, &[handle.slot(), access.slot(), oa.slot(), boundary.slot()])
}

/// `NTSTATUS NtOpenPrivateNamespace(PHANDLE NamespaceHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes,
/// POBJECT_BOUNDARY_DESCRIPTOR BoundaryDescriptor)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenPrivateNamespace(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    boundary: GuestPtr<BoundaryHead>,
) -> NtStatus {
    call(Sysno::NtOpenPrivateNamespace, &[handle.slot(), access.slot(), oa.slot(), boundary.slot()])
}

/// `NTSTATUS NtDeletePrivateNamespace(HANDLE NamespaceHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDeletePrivateNamespace(namespace: Handle) -> NtStatus {
    call(Sysno::NtDeletePrivateNamespace, &[namespace.slot()])
}

/// `NTSTATUS NtCompareObjects(HANDLE FirstObjectHandle, HANDLE
/// SecondObjectHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCompareObjects(first: Handle, second: Handle) -> NtStatus {
    call(Sysno::NtCompareObjects, &[first.slot(), second.slot()])
}

super::calls! {
    /// `NTSTATUS NtCreateDirectoryObject(PHANDLE DirectoryHandle, ACCESS_MASK
    /// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes)`: the `Ex` form
    /// without a shadow directory or flags.
    fn NtCreateDirectoryObject raw_NtCreateDirectoryObject(handle: GuestPtr<Handle>, access: u32, oa: GuestPtr<ObjectAttributes>) {
        call(Sysno::NtCreateDirectoryObjectEx, &[handle.slot(), access.slot(), oa.slot(), 0, 0])
    }
}
