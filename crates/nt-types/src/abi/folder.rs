//! The shell folder's structures (`shobjidl_core.h`, `shtypes.h`): the
//! `IShellFolder` and `IEnumIDList` vtables and `STRRET` (D1204).

use super::IUnknownVtbl;

crate::abi_struct! {
    #[layout(size = 104, x86 = 0x34, no_padding, plain)]
    /// `IShellFolderVtbl`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IShellFolderVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub parse_display_name: crate::Ptr = 24 | 0xc,
        pub enum_objects: crate::Ptr = 32 | 0x10,
        pub bind_to_object: crate::Ptr = 40 | 0x14,
        pub bind_to_storage: crate::Ptr = 48 | 0x18,
        pub compare_ids: crate::Ptr = 56 | 0x1c,
        pub create_view_object: crate::Ptr = 64 | 0x20,
        pub get_attributes_of: crate::Ptr = 72 | 0x24,
        pub get_ui_object_of: crate::Ptr = 80 | 0x28,
        pub get_display_name_of: crate::Ptr = 88 | 0x2c,
        pub set_name_of: crate::Ptr = 96 | 0x30,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x1c, no_padding, plain)]
    /// `IEnumIDListVtbl`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IEnumIdListVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub next: crate::Ptr = 24 | 0xc,
        pub skip: crate::Ptr = 32 | 0x10,
        pub reset: crate::Ptr = 40 | 0x14,
        pub clone: crate::Ptr = 48 | 0x18,
    }
}

/// `STRRET` holding a string of its own (`STRRET_WSTR`): the type and
/// `pOleStr`. The caller's structure is longer, for the arm that holds the
/// text itself.
#[cfg(target_pointer_width = "64")]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StrRetWstr {
    pub kind: u32,
    pub _pad: u32,
    pub ole_str: crate::Ptr,
}

/// See the 64-bit form.
#[cfg(target_pointer_width = "32")]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StrRetWstr {
    pub kind: u32,
    pub ole_str: crate::Ptr,
}

const _: () = {
    assert!(core::mem::size_of::<StrRetWstr>() == crate::pick(16, 8));
    assert!(core::mem::offset_of!(StrRetWstr, ole_str) == crate::pick(8, 4));
};
