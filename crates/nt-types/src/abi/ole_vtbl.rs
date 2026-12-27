//! The vtables of structured storage, monikers and OLE documents (D1318,
//! D688 rule 5): `objidl.h`, `oleidl.h` and `propidlbase.h`, in the SDK's
//! slot order, the interface each derives from first. A slot is a method's
//! address, 8 bytes on x64 and 4 on x86, so slot *n* is at 8*n* and 4*n*.
//!
//! After them, the structures those interfaces' methods take.

use super::{FileTime, FormatEtc, Guid};

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x1c, no_padding, plain)]
    /// `IEnumSTATSTG` and every other `IEnumXXX`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IEnumVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub next: crate::Ptr = 24 | 0xc,
        pub skip: crate::Ptr = 32 | 0x10,
        pub reset: crate::Ptr = 40 | 0x14,
        pub clone: crate::Ptr = 48 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 144, x86 = 0x48, no_padding, plain)]
    /// `IStorage`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IStorageVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub create_stream: crate::Ptr = 24 | 0xc,
        pub open_stream: crate::Ptr = 32 | 0x10,
        pub create_storage: crate::Ptr = 40 | 0x14,
        pub open_storage: crate::Ptr = 48 | 0x18,
        pub copy_to: crate::Ptr = 56 | 0x1c,
        pub move_element_to: crate::Ptr = 64 | 0x20,
        pub commit: crate::Ptr = 72 | 0x24,
        pub revert: crate::Ptr = 80 | 0x28,
        pub enum_elements: crate::Ptr = 88 | 0x2c,
        pub destroy_element: crate::Ptr = 96 | 0x30,
        pub rename_element: crate::Ptr = 104 | 0x34,
        pub set_element_times: crate::Ptr = 112 | 0x38,
        pub set_class: crate::Ptr = 120 | 0x3c,
        pub set_state_bits: crate::Ptr = 128 | 0x40,
        pub stat: crate::Ptr = 136 | 0x44,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x28, no_padding, plain)]
    /// `ILockBytes`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ILockBytesVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub read_at: crate::Ptr = 24 | 0xc,
        pub write_at: crate::Ptr = 32 | 0x10,
        pub flush: crate::Ptr = 40 | 0x14,
        pub set_size: crate::Ptr = 48 | 0x18,
        pub lock_region: crate::Ptr = 56 | 0x1c,
        pub unlock_region: crate::Ptr = 64 | 0x20,
        pub stat: crate::Ptr = 72 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, no_padding, plain)]
    /// `IRootStorage`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IRootStorageVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub switch_to_file: crate::Ptr = 24 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x1c, no_padding, plain)]
    /// `IPropertySetStorage`'s vtable (`propidlbase.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IPropertySetStorageVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub create: crate::Ptr = 24 | 0xc,
        pub open: crate::Ptr = 32 | 0x10,
        pub delete: crate::Ptr = 40 | 0x14,
        pub enumerate: crate::Ptr = 48 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 120, x86 = 0x3c, no_padding, plain)]
    /// `IPropertyStorage`'s vtable (`propidlbase.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IPropertyStorageVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub read_multiple: crate::Ptr = 24 | 0xc,
        pub write_multiple: crate::Ptr = 32 | 0x10,
        pub delete_multiple: crate::Ptr = 40 | 0x14,
        pub read_property_names: crate::Ptr = 48 | 0x18,
        pub write_property_names: crate::Ptr = 56 | 0x1c,
        pub delete_property_names: crate::Ptr = 64 | 0x20,
        pub commit: crate::Ptr = 72 | 0x24,
        pub revert: crate::Ptr = 80 | 0x28,
        pub enumerate: crate::Ptr = 88 | 0x2c,
        pub set_times: crate::Ptr = 96 | 0x30,
        pub set_class: crate::Ptr = 104 | 0x34,
        pub stat: crate::Ptr = 112 | 0x38,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, no_padding, plain)]
    /// `IPersist`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IPersistVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_class_id: crate::Ptr = 24 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x20, no_padding, plain)]
    /// `IPersistStream`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IPersistStreamVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_class_id: crate::Ptr = 24 | 0xc,
        pub is_dirty: crate::Ptr = 32 | 0x10,
        pub load: crate::Ptr = 40 | 0x14,
        pub save: crate::Ptr = 48 | 0x18,
        pub get_size_max: crate::Ptr = 56 | 0x1c,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x28, no_padding, plain)]
    /// `IPersistStorage`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IPersistStorageVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_class_id: crate::Ptr = 24 | 0xc,
        pub is_dirty: crate::Ptr = 32 | 0x10,
        pub init_new: crate::Ptr = 40 | 0x14,
        pub load: crate::Ptr = 48 | 0x18,
        pub save: crate::Ptr = 56 | 0x1c,
        pub save_completed: crate::Ptr = 64 | 0x20,
        pub hands_off_storage: crate::Ptr = 72 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 184, x86 = 0x5c, no_padding, plain)]
    /// `IMoniker`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IMonikerVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_class_id: crate::Ptr = 24 | 0xc,
        pub is_dirty: crate::Ptr = 32 | 0x10,
        pub load: crate::Ptr = 40 | 0x14,
        pub save: crate::Ptr = 48 | 0x18,
        pub get_size_max: crate::Ptr = 56 | 0x1c,
        pub bind_to_object: crate::Ptr = 64 | 0x20,
        pub bind_to_storage: crate::Ptr = 72 | 0x24,
        pub reduce: crate::Ptr = 80 | 0x28,
        pub compose_with: crate::Ptr = 88 | 0x2c,
        pub enumerate: crate::Ptr = 96 | 0x30,
        pub is_equal: crate::Ptr = 104 | 0x34,
        pub hash: crate::Ptr = 112 | 0x38,
        pub is_running: crate::Ptr = 120 | 0x3c,
        pub get_time_of_last_change: crate::Ptr = 128 | 0x40,
        pub inverse: crate::Ptr = 136 | 0x44,
        pub common_prefix_with: crate::Ptr = 144 | 0x48,
        pub relative_path_to: crate::Ptr = 152 | 0x4c,
        pub get_display_name: crate::Ptr = 160 | 0x50,
        pub parse_display_name: crate::Ptr = 168 | 0x54,
        pub is_system_moniker: crate::Ptr = 176 | 0x58,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, no_padding, plain)]
    /// `IROTData`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IRotDataVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_comparison_data: crate::Ptr = 24 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 104, x86 = 0x34, no_padding, plain)]
    /// `IBindCtx`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IBindCtxVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub register_object_bound: crate::Ptr = 24 | 0xc,
        pub revoke_object_bound: crate::Ptr = 32 | 0x10,
        pub release_bound_objects: crate::Ptr = 40 | 0x14,
        pub set_bind_options: crate::Ptr = 48 | 0x18,
        pub get_bind_options: crate::Ptr = 56 | 0x1c,
        pub get_running_object_table: crate::Ptr = 64 | 0x20,
        pub register_object_param: crate::Ptr = 72 | 0x24,
        pub get_object_param: crate::Ptr = 80 | 0x28,
        pub enum_object_param: crate::Ptr = 88 | 0x2c,
        pub revoke_object_param: crate::Ptr = 96 | 0x30,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x28, no_padding, plain)]
    /// `IRunningObjectTable`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IRunningObjectTableVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub register: crate::Ptr = 24 | 0xc,
        pub revoke: crate::Ptr = 32 | 0x10,
        pub is_running: crate::Ptr = 40 | 0x14,
        pub get_object: crate::Ptr = 48 | 0x18,
        pub note_change_time: crate::Ptr = 56 | 0x1c,
        pub get_time_of_last_change: crate::Ptr = 64 | 0x20,
        pub enum_running: crate::Ptr = 72 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, no_padding, plain)]
    /// `IParseDisplayName`'s vtable (`oleidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IParseDisplayNameVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub parse_display_name: crate::Ptr = 24 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x18, no_padding, plain)]
    /// `IOleContainer`'s vtable (`oleidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IOleContainerVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub parse_display_name: crate::Ptr = 24 | 0xc,
        pub enum_objects: crate::Ptr = 32 | 0x10,
        pub lock_container: crate::Ptr = 40 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x24, no_padding, plain)]
    /// `IOleItemContainer`'s vtable (`oleidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IOleItemContainerVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub parse_display_name: crate::Ptr = 24 | 0xc,
        pub enum_objects: crate::Ptr = 32 | 0x10,
        pub lock_container: crate::Ptr = 40 | 0x14,
        pub get_object: crate::Ptr = 48 | 0x18,
        pub get_object_storage: crate::Ptr = 56 | 0x1c,
        pub is_running: crate::Ptr = 64 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, no_padding, plain)]
    /// `IClassActivator`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IClassActivatorVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_class_object: crate::Ptr = 24 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 192, x86 = 0x60, no_padding, plain)]
    /// `IOleObject`'s vtable (`oleidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IOleObjectVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub set_client_site: crate::Ptr = 24 | 0xc,
        pub get_client_site: crate::Ptr = 32 | 0x10,
        pub set_host_names: crate::Ptr = 40 | 0x14,
        pub close: crate::Ptr = 48 | 0x18,
        pub set_moniker: crate::Ptr = 56 | 0x1c,
        pub get_moniker: crate::Ptr = 64 | 0x20,
        pub init_from_data: crate::Ptr = 72 | 0x24,
        pub get_clipboard_data: crate::Ptr = 80 | 0x28,
        pub do_verb: crate::Ptr = 88 | 0x2c,
        pub enum_verbs: crate::Ptr = 96 | 0x30,
        pub update: crate::Ptr = 104 | 0x34,
        pub is_up_to_date: crate::Ptr = 112 | 0x38,
        pub get_user_class_id: crate::Ptr = 120 | 0x3c,
        pub get_user_type: crate::Ptr = 128 | 0x40,
        pub set_extent: crate::Ptr = 136 | 0x44,
        pub get_extent: crate::Ptr = 144 | 0x48,
        pub advise: crate::Ptr = 152 | 0x4c,
        pub unadvise: crate::Ptr = 160 | 0x50,
        pub enum_advise: crate::Ptr = 168 | 0x54,
        pub get_misc_status: crate::Ptr = 176 | 0x58,
        pub set_color_scheme: crate::Ptr = 184 | 0x5c,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x24, no_padding, plain)]
    /// `IOleClientSite`'s vtable (`oleidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IOleClientSiteVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub save_object: crate::Ptr = 24 | 0xc,
        pub get_moniker: crate::Ptr = 32 | 0x10,
        pub get_container: crate::Ptr = 40 | 0x14,
        pub show_object: crate::Ptr = 48 | 0x18,
        pub on_show_window: crate::Ptr = 56 | 0x1c,
        pub request_new_object_layout: crate::Ptr = 64 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x20, no_padding, plain)]
    /// `IAdviseSink`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IAdviseSinkVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub on_data_change: crate::Ptr = 24 | 0xc,
        pub on_view_change: crate::Ptr = 32 | 0x10,
        pub on_rename: crate::Ptr = 40 | 0x14,
        pub on_save: crate::Ptr = 48 | 0x18,
        pub on_close: crate::Ptr = 56 | 0x1c,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x24, no_padding, plain)]
    /// `IOleAdviseHolder`'s vtable (`oleidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IOleAdviseHolderVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub advise: crate::Ptr = 24 | 0xc,
        pub unadvise: crate::Ptr = 32 | 0x10,
        pub enum_advise: crate::Ptr = 40 | 0x14,
        pub send_on_rename: crate::Ptr = 48 | 0x18,
        pub send_on_save: crate::Ptr = 56 | 0x1c,
        pub send_on_close: crate::Ptr = 64 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x1c, no_padding, plain)]
    /// `IDataAdviseHolder`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IDataAdviseHolderVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub advise: crate::Ptr = 24 | 0xc,
        pub unadvise: crate::Ptr = 32 | 0x10,
        pub enum_advise: crate::Ptr = 40 | 0x14,
        pub send_on_data_change: crate::Ptr = 48 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x28, no_padding, plain)]
    /// `IOleCache2`'s vtable (`oleidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IOleCache2Vtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub cache: crate::Ptr = 24 | 0xc,
        pub uncache: crate::Ptr = 32 | 0x10,
        pub enum_cache: crate::Ptr = 40 | 0x14,
        pub init_cache: crate::Ptr = 48 | 0x18,
        pub set_data: crate::Ptr = 56 | 0x1c,
        pub update_cache: crate::Ptr = 64 | 0x20,
        pub discard_cache: crate::Ptr = 72 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `IOleCacheControl`'s vtable (`oleidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IOleCacheControlVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub on_run: crate::Ptr = 24 | 0xc,
        pub on_stop: crate::Ptr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x28, no_padding, plain)]
    /// `IViewObject2`'s vtable (`oleidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IViewObject2Vtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub draw: crate::Ptr = 24 | 0xc,
        pub get_color_set: crate::Ptr = 32 | 0x10,
        pub freeze: crate::Ptr = 40 | 0x14,
        pub unfreeze: crate::Ptr = 48 | 0x18,
        pub set_advise: crate::Ptr = 56 | 0x1c,
        pub get_advise: crate::Ptr = 64 | 0x20,
        pub get_extent: crate::Ptr = 72 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 112, x86 = 0x38, no_padding, plain)]
    /// `IOleLink`'s vtable (`oleidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IOleLinkVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub set_update_options: crate::Ptr = 24 | 0xc,
        pub get_update_options: crate::Ptr = 32 | 0x10,
        pub set_source_moniker: crate::Ptr = 40 | 0x14,
        pub get_source_moniker: crate::Ptr = 48 | 0x18,
        pub set_source_display_name: crate::Ptr = 56 | 0x1c,
        pub get_source_display_name: crate::Ptr = 64 | 0x20,
        pub bind_to_source: crate::Ptr = 72 | 0x24,
        pub bind_if_running: crate::Ptr = 80 | 0x28,
        pub get_bound_source: crate::Ptr = 88 | 0x2c,
        pub unbind_source: crate::Ptr = 96 | 0x30,
        pub update: crate::Ptr = 104 | 0x34,
    }
}

crate::abi_struct! {
    #[layout(size = 120, x86 = 0x3c, no_padding, plain)]
    /// `IOleInPlaceFrame`'s vtable (`oleidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IOleInPlaceFrameVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_window: crate::Ptr = 24 | 0xc,
        pub context_sensitive_help: crate::Ptr = 32 | 0x10,
        pub get_border: crate::Ptr = 40 | 0x14,
        pub request_border_space: crate::Ptr = 48 | 0x18,
        pub set_border_space: crate::Ptr = 56 | 0x1c,
        pub set_active_object: crate::Ptr = 64 | 0x20,
        pub insert_menus: crate::Ptr = 72 | 0x24,
        pub set_menu: crate::Ptr = 80 | 0x28,
        pub remove_menus: crate::Ptr = 88 | 0x2c,
        pub set_status_text: crate::Ptr = 96 | 0x30,
        pub enable_modeless: crate::Ptr = 104 | 0x34,
        pub translate_accelerator: crate::Ptr = 112 | 0x38,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x28, no_padding, plain)]
    /// `IOleInPlaceActiveObject`'s vtable (`oleidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IOleInPlaceActiveObjectVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_window: crate::Ptr = 24 | 0xc,
        pub context_sensitive_help: crate::Ptr = 32 | 0x10,
        pub translate_accelerator: crate::Ptr = 40 | 0x14,
        pub on_frame_window_activate: crate::Ptr = 48 | 0x18,
        pub on_doc_window_activate: crate::Ptr = 56 | 0x1c,
        pub resize_border: crate::Ptr = 64 | 0x20,
        pub enable_modeless: crate::Ptr = 72 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `IExternalConnection`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IExternalConnectionVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub add_connection: crate::Ptr = 24 | 0xc,
        pub release_connection: crate::Ptr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x1c, no_padding, plain)]
    /// `IComThreadingInfo`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IComThreadingInfoVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_current_apartment_type: crate::Ptr = 24 | 0xc,
        pub get_current_thread_type: crate::Ptr = 32 | 0x10,
        pub get_current_logical_thread_id: crate::Ptr = 40 | 0x14,
        pub set_current_logical_thread_id: crate::Ptr = 48 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, no_padding, plain)]
    /// `IContextCallback`'s vtable (`ctxtcall.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IContextCallbackVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub context_callback: crate::Ptr = 24 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x1c, no_padding, plain)]
    /// `IServerSecurity`'s vtable (`objidlbase.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IServerSecurityVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub query_blanket: crate::Ptr = 24 | 0xc,
        pub impersonate_client: crate::Ptr = 32 | 0x10,
        pub revert_to_self: crate::Ptr = 40 | 0x14,
        pub is_impersonating: crate::Ptr = 48 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `ICancelMethodCalls`'s vtable (`objidlbase.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ICancelMethodCallsVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub cancel: crate::Ptr = 24 | 0xc,
        pub test_cancel: crate::Ptr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, no_padding, plain)]
    /// `IForegroundTransfer`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IForegroundTransferVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub allow_foreground_transfer: crate::Ptr = 24 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x18, no_padding, plain)]
    /// `IMessageFilter`'s vtable (`objidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IMessageFilterVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub handle_in_coming_call: crate::Ptr = 24 | 0xc,
        pub retry_rejected_call: crate::Ptr = 32 | 0x10,
        pub message_pending: crate::Ptr = 40 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x24, no_padding, plain)]
    /// `IMarshal`'s vtable (`objidlbase.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IMarshalVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_unmarshal_class: crate::Ptr = 24 | 0xc,
        pub get_marshal_size_max: crate::Ptr = 32 | 0x10,
        pub marshal_interface: crate::Ptr = 40 | 0x14,
        pub unmarshal_interface: crate::Ptr = 48 | 0x18,
        pub release_marshal_data: crate::Ptr = 56 | 0x1c,
        pub disconnect_object: crate::Ptr = 64 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `PROPSPEC` (`propidlbase.h`): `ulKind`, then a `PROPID` or a name.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PropSpec {
        pub kind: u32 = 0 | 0x0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub value: crate::Ptr = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0xc, no_padding, plain)]
    /// `STATPROPSTG` (`propidlbase.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct StatPropStg {
        pub name: crate::Ptr = 0 | 0x0,
        pub propid: u32 = 8 | 0x4,
        pub vt: u16 = 12 | 0x8,
        pub _pad0: u16 = 14 | 0xa,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x40, no_padding, plain)]
    /// `STATPROPSETSTG` (`propidlbase.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct StatPropSetStg {
        pub fmtid: Guid = 0 | 0x0,
        pub clsid: Guid = 16 | 0x10,
        pub flags: u32 = 32 | 0x20,
        pub mtime: FileTime = 36 | 0x24,
        pub ctime: FileTime = 44 | 0x2c,
        pub atime: FileTime = 52 | 0x34,
        pub os_version: u32 = 60 | 0x3c,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0xc, no_padding, plain)]
    /// `STGOPTIONS` (`coml2api.h`), version 1.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct StgOptions {
        pub version: u16 = 0 | 0x0,
        pub reserved: u16 = 2 | 0x2,
        pub sector_size: u32 = 4 | 0x4,
        pub template_file: crate::Ptr = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x20, no_padding)]
    /// `STATDATA` (`objidl.h`): an advisory connection or a cache node.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct StatData {
        pub format: FormatEtc = 0 | 0x0,
        pub advf: u32 = 32 | 0x14,
        pub _pad0: [u8; crate::pick(4, 0)] = 36 | 0x18,
        pub sink: crate::Ptr = 40 | 0x18,
        pub connection: u32 = 48 | 0x1c,
        pub _pad1: [u8; crate::pick(4, 0)] = 52 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x10, no_padding, plain)]
    /// `OLEVERB` (`oleidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct OleVerb {
        pub verb: i32 = 0 | 0x0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub name: crate::Ptr = 8 | 0x4,
        pub menu_flags: u32 = 16 | 0x8,
        pub attribs: u32 = 20 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x20, no_padding, plain)]
    /// `BIND_OPTS2` (`objidl.h`); `BIND_OPTS` is its first 16 bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BindOpts {
        pub size: u32 = 0 | 0x0,
        pub flags: u32 = 4 | 0x4,
        pub mode: u32 = 8 | 0x8,
        pub deadline: u32 = 12 | 0xc,
        pub track_flags: u32 = 16 | 0x10,
        pub class_context: u32 = 20 | 0x14,
        pub locale: u32 = 24 | 0x18,
        pub _pad0: [u8; crate::pick(4, 0)] = 28 | 0x1c,
        pub server_info: crate::Ptr = 32 | 0x1c,
    }
}

crate::abi_struct! {
    #[layout(size = 52, x86 = 0x34, no_padding, plain)]
    /// `OBJECTDESCRIPTOR` (`oleidl.h`), without the strings behind it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ObjectDescriptor {
        pub size: u32 = 0 | 0x0,
        pub clsid: Guid = 4 | 0x4,
        pub aspect: u32 = 20 | 0x14,
        pub extent: [i32; 2] = 24 | 0x18,
        pub point: [i32; 2] = 32 | 0x20,
        pub status: u32 = 40 | 0x28,
        pub user_type_offset: u32 = 44 | 0x2c,
        pub source_offset: u32 = 48 | 0x30,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x14, no_padding, plain)]
    /// `OLEINPLACEFRAMEINFO` (`oleidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct OleInPlaceFrameInfo {
        pub size: u32 = 0 | 0x0,
        pub mdi: u32 = 4 | 0x4,
        pub frame: crate::Ptr = 8 | 0x8,
        pub accelerators: crate::Ptr = 16 | 0xc,
        pub entries: u32 = 24 | 0x10,
        pub _pad0: [u8; crate::pick(4, 0)] = 28 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `OLEMENUGROUPWIDTHS` (`oleidl.h`): how many entries of a shared menu
    /// bar each of its six groups has.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct OleMenuGroupWidths {
        pub width: [i32; 6] = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// The head of a `DVTARGETDEVICE` (`objidl.h`), a block of `size` bytes:
    /// where in it the names and the `DEVMODE` are, or 0.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DvTargetDevice {
        pub size: u32 = 0,
        pub driver_name: u16 = 4,
        pub device_name: u16 = 6,
        pub port_name: u16 = 8,
        pub ext_devmode: u16 = 10,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x10, no_padding, plain)]
    /// `METAFILEPICT` (`wingdi.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MetafilePict {
        pub mapping: i32 = 0 | 0x0,
        pub width: i32 = 4 | 0x4,
        pub height: i32 = 8 | 0x8,
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0xc,
        pub metafile: crate::Ptr = 16 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x10, no_padding, plain)]
    /// `ServerInformation` (`combaseapi.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ServerInformation {
        pub pid: u32 = 0 | 0x0,
        pub tid: u32 = 4 | 0x4,
        pub address: u64 = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x10, no_padding, plain)]
    /// `SOLE_AUTHENTICATION_SERVICE` (`objidlbase.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SoleAuthenticationService {
        pub authn: u32 = 0 | 0x0,
        pub authz: u32 = 4 | 0x4,
        pub principal: crate::Ptr = 8 | 0x8,
        pub hr: u32 = 16 | 0xc,
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x18, no_padding, plain)]
    /// `INTERFACEINFO` (`objidl.h`): the call a message filter is asked about.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CallInterfaceInfo {
        pub object: crate::Ptr = 0 | 0x0,
        pub iid: Guid = 8 | 0x4,
        pub method: u16 = 24 | 0x14,
        pub _pad0: [u8; crate::pick(6, 2)] = 26 | 0x16,
    }
}
