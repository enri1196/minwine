//! Object directories, symbolic links, private namespaces and object
//! comparison (D1169): `ntobapi.h`'s prototypes over the gate.

use nt_types::{Ptr, SPtr, Sysno};

use crate::stubs::call;

/// `NTSTATUS NtCreateDirectoryObjectEx(PHANDLE DirectoryHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, HANDLE
/// ShadowDirectoryHandle, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateDirectoryObjectEx(handle: Ptr, access: u32, oa: Ptr, shadow: SPtr, flags: u32) -> u32 {
    call(
        Sysno::NtCreateDirectoryObjectEx,
        &[nt_types::wide(handle), access.into(), nt_types::wide(oa), nt_types::wide_s(shadow), flags.into()],
    )
}

/// `NTSTATUS NtCreateSymbolicLinkObject(PHANDLE LinkHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, PCUNICODE_STRING
/// LinkTarget)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateSymbolicLinkObject(handle: Ptr, access: u32, oa: Ptr, target: Ptr) -> u32 {
    call(
        Sysno::NtCreateSymbolicLinkObject,
        &[nt_types::wide(handle), access.into(), nt_types::wide(oa), nt_types::wide(target)],
    )
}

/// `NTSTATUS NtSetInformationSymbolicLink(HANDLE LinkHandle,
/// SYMBOLIC_LINK_INFO_CLASS SymbolicLinkInformationClass, PVOID
/// SymbolicLinkInformation, ULONG SymbolicLinkInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationSymbolicLink(link: SPtr, class: u32, info: Ptr, length: u32) -> u32 {
    call(
        Sysno::NtSetInformationSymbolicLink,
        &[nt_types::wide_s(link), class.into(), nt_types::wide(info), length.into()],
    )
}

/// `NTSTATUS NtMakeTemporaryObject(HANDLE Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtMakeTemporaryObject(object: SPtr) -> u32 {
    call(Sysno::NtMakeTemporaryObject, &[nt_types::wide_s(object)])
}

/// `NTSTATUS NtMakePermanentObject(HANDLE Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtMakePermanentObject(object: SPtr) -> u32 {
    call(Sysno::NtMakePermanentObject, &[nt_types::wide_s(object)])
}

/// `NTSTATUS NtCreatePrivateNamespace(PHANDLE NamespaceHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes,
/// POBJECT_BOUNDARY_DESCRIPTOR BoundaryDescriptor)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreatePrivateNamespace(handle: Ptr, access: u32, oa: Ptr, boundary: Ptr) -> u32 {
    call(
        Sysno::NtCreatePrivateNamespace,
        &[nt_types::wide(handle), access.into(), nt_types::wide(oa), nt_types::wide(boundary)],
    )
}

/// `NTSTATUS NtOpenPrivateNamespace(PHANDLE NamespaceHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes,
/// POBJECT_BOUNDARY_DESCRIPTOR BoundaryDescriptor)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenPrivateNamespace(handle: Ptr, access: u32, oa: Ptr, boundary: Ptr) -> u32 {
    call(
        Sysno::NtOpenPrivateNamespace,
        &[nt_types::wide(handle), access.into(), nt_types::wide(oa), nt_types::wide(boundary)],
    )
}

/// `NTSTATUS NtDeletePrivateNamespace(HANDLE NamespaceHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDeletePrivateNamespace(namespace: SPtr) -> u32 {
    call(Sysno::NtDeletePrivateNamespace, &[nt_types::wide_s(namespace)])
}

/// `NTSTATUS NtCompareObjects(HANDLE FirstObjectHandle, HANDLE
/// SecondObjectHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCompareObjects(first: SPtr, second: SPtr) -> u32 {
    call(Sysno::NtCompareObjects, &[nt_types::wide_s(first), nt_types::wide_s(second)])
}

super::calls! {
    /// `NTSTATUS NtCreateDirectoryObject(PHANDLE DirectoryHandle, ACCESS_MASK
    /// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes)`: the `Ex` form
    /// without a shadow directory or flags.
    fn NtCreateDirectoryObject raw_NtCreateDirectoryObject(handle: Ptr, access: u32, oa: Ptr) {
        call(Sysno::NtCreateDirectoryObjectEx, &[nt_types::wide(handle), access.into(), nt_types::wide(oa), 0, 0])
    }
}
