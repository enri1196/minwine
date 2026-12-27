//! Automation's vtables and structures (D1320, D688 rule 5): `oaidl.h`,
//! `ocidl.h`, `oleauto.h` and `olectl.h`, in the SDK's slot order, the
//! interface each derives from first. A slot is a method's address, 8 bytes
//! on x64 and 4 on x86.

use super::{Guid, SafeArrayBound, Size, SystemTime, Variant};

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x1c, no_padding, plain)]
    /// `IDispatch`'s vtable (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IDispatchVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_type_info_count: crate::Ptr = 24 | 0xc,
        pub get_type_info: crate::Ptr = 32 | 0x10,
        pub get_ids_of_names: crate::Ptr = 40 | 0x14,
        pub invoke: crate::Ptr = 48 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 296, x86 = 0x94, no_padding, plain)]
    /// `ITypeInfo2`'s vtable (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ITypeInfo2Vtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_type_attr: crate::Ptr = 24 | 0xc,
        pub get_type_comp: crate::Ptr = 32 | 0x10,
        pub get_func_desc: crate::Ptr = 40 | 0x14,
        pub get_var_desc: crate::Ptr = 48 | 0x18,
        pub get_names: crate::Ptr = 56 | 0x1c,
        pub get_ref_type_of_impl_type: crate::Ptr = 64 | 0x20,
        pub get_impl_type_flags: crate::Ptr = 72 | 0x24,
        pub get_ids_of_names: crate::Ptr = 80 | 0x28,
        pub invoke: crate::Ptr = 88 | 0x2c,
        pub get_documentation: crate::Ptr = 96 | 0x30,
        pub get_dll_entry: crate::Ptr = 104 | 0x34,
        pub get_ref_type_info: crate::Ptr = 112 | 0x38,
        pub address_of_member: crate::Ptr = 120 | 0x3c,
        pub create_instance: crate::Ptr = 128 | 0x40,
        pub get_mops: crate::Ptr = 136 | 0x44,
        pub get_containing_type_lib: crate::Ptr = 144 | 0x48,
        pub release_type_attr: crate::Ptr = 152 | 0x4c,
        pub release_func_desc: crate::Ptr = 160 | 0x50,
        pub release_var_desc: crate::Ptr = 168 | 0x54,
        pub get_type_kind: crate::Ptr = 176 | 0x58,
        pub get_type_flags: crate::Ptr = 184 | 0x5c,
        pub get_func_index_of_mem_id: crate::Ptr = 192 | 0x60,
        pub get_var_index_of_mem_id: crate::Ptr = 200 | 0x64,
        pub get_cust_data: crate::Ptr = 208 | 0x68,
        pub get_func_cust_data: crate::Ptr = 216 | 0x6c,
        pub get_param_cust_data: crate::Ptr = 224 | 0x70,
        pub get_var_cust_data: crate::Ptr = 232 | 0x74,
        pub get_impl_type_cust_data: crate::Ptr = 240 | 0x78,
        pub get_documentation2: crate::Ptr = 248 | 0x7c,
        pub get_all_cust_data: crate::Ptr = 256 | 0x80,
        pub get_all_func_cust_data: crate::Ptr = 264 | 0x84,
        pub get_all_param_cust_data: crate::Ptr = 272 | 0x88,
        pub get_all_var_cust_data: crate::Ptr = 280 | 0x8c,
        pub get_all_impl_type_cust_data: crate::Ptr = 288 | 0x90,
    }
}

crate::abi_struct! {
    #[layout(size = 136, x86 = 0x44, no_padding, plain)]
    /// `ITypeLib2`'s vtable (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ITypeLib2Vtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_type_info_count: crate::Ptr = 24 | 0xc,
        pub get_type_info: crate::Ptr = 32 | 0x10,
        pub get_type_info_type: crate::Ptr = 40 | 0x14,
        pub get_type_info_of_guid: crate::Ptr = 48 | 0x18,
        pub get_lib_attr: crate::Ptr = 56 | 0x1c,
        pub get_type_comp: crate::Ptr = 64 | 0x20,
        pub get_documentation: crate::Ptr = 72 | 0x24,
        pub is_name: crate::Ptr = 80 | 0x28,
        pub find_name: crate::Ptr = 88 | 0x2c,
        pub release_t_lib_attr: crate::Ptr = 96 | 0x30,
        pub get_cust_data: crate::Ptr = 104 | 0x34,
        pub get_lib_statistics: crate::Ptr = 112 | 0x38,
        pub get_documentation2: crate::Ptr = 120 | 0x3c,
        pub get_all_cust_data: crate::Ptr = 128 | 0x40,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `ITypeComp`'s vtable (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ITypeCompVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub bind: crate::Ptr = 24 | 0xc,
        pub bind_type: crate::Ptr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 328, x86 = 0xa4, no_padding, plain)]
    /// `ICreateTypeInfo2`'s vtable (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ICreateTypeInfo2Vtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub set_guid: crate::Ptr = 24 | 0xc,
        pub set_type_flags: crate::Ptr = 32 | 0x10,
        pub set_doc_string: crate::Ptr = 40 | 0x14,
        pub set_help_context: crate::Ptr = 48 | 0x18,
        pub set_version: crate::Ptr = 56 | 0x1c,
        pub add_ref_type_info: crate::Ptr = 64 | 0x20,
        pub add_func_desc: crate::Ptr = 72 | 0x24,
        pub add_impl_type: crate::Ptr = 80 | 0x28,
        pub set_impl_type_flags: crate::Ptr = 88 | 0x2c,
        pub set_alignment: crate::Ptr = 96 | 0x30,
        pub set_schema: crate::Ptr = 104 | 0x34,
        pub add_var_desc: crate::Ptr = 112 | 0x38,
        pub set_func_and_param_names: crate::Ptr = 120 | 0x3c,
        pub set_var_name: crate::Ptr = 128 | 0x40,
        pub set_type_desc_alias: crate::Ptr = 136 | 0x44,
        pub define_func_as_dll_entry: crate::Ptr = 144 | 0x48,
        pub set_func_doc_string: crate::Ptr = 152 | 0x4c,
        pub set_var_doc_string: crate::Ptr = 160 | 0x50,
        pub set_func_help_context: crate::Ptr = 168 | 0x54,
        pub set_var_help_context: crate::Ptr = 176 | 0x58,
        pub set_mops: crate::Ptr = 184 | 0x5c,
        pub set_type_idldesc: crate::Ptr = 192 | 0x60,
        pub lay_out: crate::Ptr = 200 | 0x64,
        pub delete_func_desc: crate::Ptr = 208 | 0x68,
        pub delete_func_desc_by_mem_id: crate::Ptr = 216 | 0x6c,
        pub delete_var_desc: crate::Ptr = 224 | 0x70,
        pub delete_var_desc_by_mem_id: crate::Ptr = 232 | 0x74,
        pub delete_impl_type: crate::Ptr = 240 | 0x78,
        pub set_cust_data: crate::Ptr = 248 | 0x7c,
        pub set_func_cust_data: crate::Ptr = 256 | 0x80,
        pub set_param_cust_data: crate::Ptr = 264 | 0x84,
        pub set_var_cust_data: crate::Ptr = 272 | 0x88,
        pub set_impl_type_cust_data: crate::Ptr = 280 | 0x8c,
        pub set_help_string_context: crate::Ptr = 288 | 0x90,
        pub set_func_help_string_context: crate::Ptr = 296 | 0x94,
        pub set_var_help_string_context: crate::Ptr = 304 | 0x98,
        pub invalidate: crate::Ptr = 312 | 0x9c,
        pub set_name: crate::Ptr = 320 | 0xa0,
    }
}

crate::abi_struct! {
    #[layout(size = 136, x86 = 0x44, no_padding, plain)]
    /// `ICreateTypeLib2`'s vtable (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ICreateTypeLib2Vtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub create_type_info: crate::Ptr = 24 | 0xc,
        pub set_name: crate::Ptr = 32 | 0x10,
        pub set_version: crate::Ptr = 40 | 0x14,
        pub set_guid: crate::Ptr = 48 | 0x18,
        pub set_doc_string: crate::Ptr = 56 | 0x1c,
        pub set_help_file_name: crate::Ptr = 64 | 0x20,
        pub set_help_context: crate::Ptr = 72 | 0x24,
        pub set_lcid: crate::Ptr = 80 | 0x28,
        pub set_lib_flags: crate::Ptr = 88 | 0x2c,
        pub save_all_changes: crate::Ptr = 96 | 0x30,
        pub delete_type_info: crate::Ptr = 104 | 0x34,
        pub set_cust_data: crate::Ptr = 112 | 0x38,
        pub set_help_string_context: crate::Ptr = 120 | 0x3c,
        pub set_help_string_dll: crate::Ptr = 128 | 0x40,
    }
}

crate::abi_struct! {
    #[layout(size = 152, x86 = 0x4c, no_padding, plain)]
    /// `IRecordInfo`'s vtable (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IRecordInfoVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub record_init: crate::Ptr = 24 | 0xc,
        pub record_clear: crate::Ptr = 32 | 0x10,
        pub record_copy: crate::Ptr = 40 | 0x14,
        pub get_guid: crate::Ptr = 48 | 0x18,
        pub get_name: crate::Ptr = 56 | 0x1c,
        pub get_size: crate::Ptr = 64 | 0x20,
        pub get_type_info: crate::Ptr = 72 | 0x24,
        pub get_field: crate::Ptr = 80 | 0x28,
        pub get_field_no_copy: crate::Ptr = 88 | 0x2c,
        pub put_field: crate::Ptr = 96 | 0x30,
        pub put_field_no_copy: crate::Ptr = 104 | 0x34,
        pub get_field_names: crate::Ptr = 112 | 0x38,
        pub is_matching_type: crate::Ptr = 120 | 0x3c,
        pub record_create: crate::Ptr = 128 | 0x40,
        pub record_create_copy: crate::Ptr = 136 | 0x44,
        pub record_destroy: crate::Ptr = 144 | 0x48,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x20, no_padding, plain)]
    /// `IErrorInfo`'s vtable (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IErrorInfoVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_guid: crate::Ptr = 24 | 0xc,
        pub get_source: crate::Ptr = 32 | 0x10,
        pub get_description: crate::Ptr = 40 | 0x14,
        pub get_help_file: crate::Ptr = 48 | 0x18,
        pub get_help_context: crate::Ptr = 56 | 0x1c,
    }
}

crate::abi_struct! {
    #[layout(size = 216, x86 = 0x6c, no_padding, plain)]
    /// `IFont`'s vtable (`ocidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IFontVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_name: crate::Ptr = 24 | 0xc,
        pub put_name: crate::Ptr = 32 | 0x10,
        pub get_size: crate::Ptr = 40 | 0x14,
        pub put_size: crate::Ptr = 48 | 0x18,
        pub get_bold: crate::Ptr = 56 | 0x1c,
        pub put_bold: crate::Ptr = 64 | 0x20,
        pub get_italic: crate::Ptr = 72 | 0x24,
        pub put_italic: crate::Ptr = 80 | 0x28,
        pub get_underline: crate::Ptr = 88 | 0x2c,
        pub put_underline: crate::Ptr = 96 | 0x30,
        pub get_strikethrough: crate::Ptr = 104 | 0x34,
        pub put_strikethrough: crate::Ptr = 112 | 0x38,
        pub get_weight: crate::Ptr = 120 | 0x3c,
        pub put_weight: crate::Ptr = 128 | 0x40,
        pub get_charset: crate::Ptr = 136 | 0x44,
        pub put_charset: crate::Ptr = 144 | 0x48,
        pub get_handle: crate::Ptr = 152 | 0x4c,
        pub clone: crate::Ptr = 160 | 0x50,
        pub is_equal: crate::Ptr = 168 | 0x54,
        pub set_ratio: crate::Ptr = 176 | 0x58,
        pub query_text_metrics: crate::Ptr = 184 | 0x5c,
        pub add_ref_hfont: crate::Ptr = 192 | 0x60,
        pub release_hfont: crate::Ptr = 200 | 0x64,
        pub set_hdc: crate::Ptr = 208 | 0x68,
    }
}

crate::abi_struct! {
    #[layout(size = 136, x86 = 0x44, no_padding, plain)]
    /// `IPicture`'s vtable (`ocidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IPictureVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_handle: crate::Ptr = 24 | 0xc,
        pub get_palette: crate::Ptr = 32 | 0x10,
        pub get_type: crate::Ptr = 40 | 0x14,
        pub get_width: crate::Ptr = 48 | 0x18,
        pub get_height: crate::Ptr = 56 | 0x1c,
        pub render: crate::Ptr = 64 | 0x20,
        pub set_palette: crate::Ptr = 72 | 0x24,
        pub get_cur_dc: crate::Ptr = 80 | 0x28,
        pub select_picture: crate::Ptr = 88 | 0x2c,
        pub get_keep_original_format: crate::Ptr = 96 | 0x30,
        pub put_keep_original_format: crate::Ptr = 104 | 0x34,
        pub picture_changed: crate::Ptr = 112 | 0x38,
        pub save_as_file: crate::Ptr = 120 | 0x3c,
        pub get_attributes: crate::Ptr = 128 | 0x40,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `IConnectionPointContainer`'s vtable (`ocidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IConnectionPointContainerVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub enum_connection_points: crate::Ptr = 24 | 0xc,
        pub find_connection_point: crate::Ptr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x20, no_padding, plain)]
    /// `IConnectionPoint`'s vtable (`ocidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IConnectionPointVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_connection_interface: crate::Ptr = 24 | 0xc,
        pub get_connection_point_container: crate::Ptr = 32 | 0x10,
        pub advise: crate::Ptr = 40 | 0x14,
        pub unadvise: crate::Ptr = 48 | 0x18,
        pub enum_connections: crate::Ptr = 56 | 0x1c,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `IPropertyNotifySink`'s vtable (`ocidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IPropertyNotifySinkVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub on_changed: crate::Ptr = 24 | 0xc,
        pub on_request_edit: crate::Ptr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x10, no_padding, plain)]
    /// `DECIMAL` (`wtypes.h`): a sign, a power of ten and 96 bits. In a VARIANT its first
    /// field is `vt`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Decimal {
        pub reserved: u16 = 0 | 0x0,
        pub scale: u8 = 2 | 0x2,
        pub sign: u8 = 3 | 0x3,
        pub hi: u32 = 4 | 0x4,
        pub lo: u64 = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x10, no_padding, plain)]
    /// `DISPPARAMS` (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DispParams {
        pub args: crate::Ptr = 0 | 0x0,
        pub named: crate::Ptr = 8 | 0x4,
        pub arg_count: u32 = 16 | 0x8,
        pub named_count: u32 = 20 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x20, no_padding, plain)]
    /// `EXCEPINFO` (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ExcepInfo {
        pub code: u16 = 0 | 0x0,
        pub reserved: u16 = 2 | 0x2,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub source: crate::Ptr = 8 | 0x4,
        pub description: crate::Ptr = 16 | 0x8,
        pub help_file: crate::Ptr = 24 | 0xc,
        pub help_context: u32 = 32 | 0x10,
        pub _pad1: [u8; crate::pick(4, 0)] = 36 | 0x14,
        pub reserved_ptr: crate::Ptr = 40 | 0x14,
        pub deferred: crate::Ptr = 48 | 0x18,
        pub scode: u32 = 56 | 0x1c,
        pub _pad2: [u8; crate::pick(4, 0)] = 60 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `PARAMDATA` (`oleauto.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ParamData {
        pub name: crate::Ptr = 0 | 0x0,
        pub vt: u16 = 8 | 0x4,
        pub _pad0: [u8; crate::pick(6, 2)] = 10 | 0x6,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x1c, no_padding, plain)]
    /// `METHODDATA` (`oleauto.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MethodData {
        pub name: crate::Ptr = 0 | 0x0,
        pub params: crate::Ptr = 8 | 0x4,
        pub dispid: i32 = 16 | 0x8,
        pub index: u32 = 20 | 0xc,
        pub call_conv: u32 = 24 | 0x10,
        pub arg_count: u32 = 28 | 0x14,
        pub flags: u16 = 32 | 0x18,
        pub return_type: u16 = 34 | 0x1a,
        pub _pad0: [u8; crate::pick(4, 0)] = 36 | 0x1c,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `INTERFACEDATA` (`oleauto.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct InterfaceData {
        pub methods: crate::Ptr = 0 | 0x0,
        pub count: u32 = 8 | 0x4,
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x18, no_padding, plain)]
    /// `NUMPARSE` (`oleauto.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NumParse {
        pub digits: i32 = 0 | 0x0,
        pub in_flags: u32 = 4 | 0x4,
        pub out_flags: u32 = 8 | 0x8,
        pub used: i32 = 12 | 0xc,
        pub base_shift: i32 = 16 | 0x10,
        pub power: i32 = 20 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 18, x86 = 0x12, no_padding, plain)]
    /// `UDATE` (`oleauto.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Udate {
        pub time: SystemTime = 0 | 0x0,
        pub day_of_year: u16 = 16 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `TYPEDESC` (`oaidl.h`): a pointer or a `HREFTYPE` by its type.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TypeDesc {
        pub value: crate::Ptr = 0 | 0x0,
        pub vt: u16 = 8 | 0x4,
        pub _pad0: [u8; crate::pick(6, 2)] = 10 | 0x6,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `PARAMDESC` (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ParamDesc {
        pub ex: crate::Ptr = 0 | 0x0,
        pub flags: u16 = 8 | 0x4,
        pub _pad0: [u8; crate::pick(6, 2)] = 10 | 0x6,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, no_padding, plain)]
    /// `ELEMDESC` (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ElemDesc {
        pub tdesc: TypeDesc = 0 | 0x0,
        pub param: ParamDesc = 16 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 96, x86 = 0x4c, no_padding, plain)]
    /// `TYPEATTR` (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TypeAttr {
        pub guid: Guid = 0 | 0x0,
        pub lcid: u32 = 16 | 0x10,
        pub reserved: u32 = 20 | 0x14,
        pub constructor: i32 = 24 | 0x18,
        pub destructor: i32 = 28 | 0x1c,
        pub schema: crate::Ptr = 32 | 0x20,
        pub instance_size: u32 = 40 | 0x24,
        pub kind: u32 = 44 | 0x28,
        pub funcs: u16 = 48 | 0x2c,
        pub vars: u16 = 50 | 0x2e,
        pub impl_types: u16 = 52 | 0x30,
        pub vtable_size: u16 = 54 | 0x32,
        pub alignment: u16 = 56 | 0x34,
        pub flags: u16 = 58 | 0x36,
        pub major: u16 = 60 | 0x38,
        pub minor: u16 = 62 | 0x3a,
        pub alias: TypeDesc = 64 | 0x3c,
        pub idl_reserved: crate::Ptr = 80 | 0x44,
        pub idl_flags: u16 = 88 | 0x48,
        pub _pad0: [u8; crate::pick(6, 2)] = 90 | 0x4a,
    }
}

crate::abi_struct! {
    #[layout(size = 88, x86 = 0x34, no_padding, plain)]
    /// `FUNCDESC` (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FuncDesc {
        pub memid: i32 = 0 | 0x0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub scodes: crate::Ptr = 8 | 0x4,
        pub params: crate::Ptr = 16 | 0x8,
        pub kind: u32 = 24 | 0xc,
        pub invoke: u32 = 28 | 0x10,
        pub call_conv: u32 = 32 | 0x14,
        pub param_count: i16 = 36 | 0x18,
        pub optional: i16 = 38 | 0x1a,
        pub vtable_offset: i16 = 40 | 0x1c,
        pub scode_count: i16 = 42 | 0x1e,
        pub _pad1: [u8; crate::pick(4, 0)] = 44 | 0x20,
        pub result: ElemDesc = 48 | 0x20,
        pub flags: u16 = 80 | 0x30,
        pub _pad2: [u8; crate::pick(6, 2)] = 82 | 0x32,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x24, no_padding, plain)]
    /// `VARDESC` (`oaidl.h`): an offset or a pointer to a constant.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct VarDesc {
        pub memid: i32 = 0 | 0x0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub schema: crate::Ptr = 8 | 0x4,
        pub value: crate::Ptr = 16 | 0x8,
        pub elem: ElemDesc = 24 | 0xc,
        pub flags: u16 = 56 | 0x1c,
        pub _pad1: [u8; 2] = 58 | 0x1e,
        pub kind: u32 = 60 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x20, no_padding, plain)]
    /// `TLIBATTR` (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TlibAttr {
        pub guid: Guid = 0 | 0x0,
        pub lcid: u32 = 16 | 0x10,
        pub syskind: u32 = 20 | 0x14,
        pub major: u16 = 24 | 0x18,
        pub minor: u16 = 26 | 0x1a,
        pub flags: u16 = 28 | 0x1c,
        pub _pad0: [u8; 2] = 30 | 0x1e,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x20, no_padding, plain)]
    /// `FONTDESC` (`olectl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FontDesc {
        pub size: u32 = 0 | 0x0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub name: crate::Ptr = 8 | 0x4,
        pub height: u64 = 16 | 0x8,
        pub weight: i16 = 24 | 0x10,
        pub charset: i16 = 26 | 0x12,
        pub italic: u32 = 28 | 0x14,
        pub underline: u32 = 32 | 0x18,
        pub strike: u32 = 36 | 0x1c,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x14, no_padding, plain)]
    /// `PICTDESC` (`olectl.h`): the handle, then a metafile's
    /// extents, whose place is a bitmap's palette.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PictDesc {
        pub size: u32 = 0 | 0x0,
        pub kind: u32 = 4 | 0x4,
        pub handle: crate::Ptr = 8 | 0x8,
        pub width: i32 = 16 | 0xc,
        pub height: i32 = 20 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `CONNECTDATA` (`ocidl.h`): a listener and the number it is ended by.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ConnectData {
        pub sink: crate::Ptr = 0 | 0x0,
        pub cookie: u32 = 8 | 0x4,
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x18, no_padding, plain)]
    /// `PARAMDESCEX` (`oaidl.h`): a parameter's default.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ParamDescEx {
        pub size: u32 = 0 | 0x0,
        pub _pad0: [u8; 4] = 4 | 0x4,
        pub default: Variant = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x14, no_padding, plain)]
    /// `ARRAYDESC` (`oaidl.h`), with the first of its dimensions.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ArrayDesc {
        pub element: TypeDesc = 0 | 0x0,
        pub dims: u16 = 16 | 0x8,
        pub _pad0: [u8; 2] = 18 | 0xa,
        pub bounds: [SafeArrayBound; 1] = 20 | 0xc,
        pub _pad1: [u8; crate::pick(4, 0)] = 28 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `CUSTDATA` (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CustData {
        pub count: u32 = 0 | 0x0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub items: crate::Ptr = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x20, no_padding, plain)]
    /// `CUSTDATAITEM` (`oaidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CustDataItem {
        pub guid: Guid = 0 | 0x0,
        pub value: Variant = 16 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x1c, no_padding, plain)]
    /// `IPropertyPageSite`'s vtable (`ocidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IPropertyPageSiteVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub on_status_change: crate::Ptr = 24 | 0xc,
        pub get_locale_id: crate::Ptr = 32 | 0x10,
        pub get_page_container: crate::Ptr = 40 | 0x14,
        pub translate_accelerator: crate::Ptr = 48 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 120, x86 = 0x3c, no_padding, plain)]
    /// `IPropertyPage2`'s vtable (`ocidl.h`); `IPropertyPage`'s is all but its last.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IPropertyPage2Vtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub set_page_site: crate::Ptr = 24 | 0xc,
        pub activate: crate::Ptr = 32 | 0x10,
        pub deactivate: crate::Ptr = 40 | 0x14,
        pub get_page_info: crate::Ptr = 48 | 0x18,
        pub set_objects: crate::Ptr = 56 | 0x1c,
        pub show: crate::Ptr = 64 | 0x20,
        pub move_to: crate::Ptr = 72 | 0x24,
        pub is_page_dirty: crate::Ptr = 80 | 0x28,
        pub apply: crate::Ptr = 88 | 0x2c,
        pub help: crate::Ptr = 96 | 0x30,
        pub translate_accelerator: crate::Ptr = 104 | 0x34,
        pub edit_property: crate::Ptr = 112 | 0x38,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x1c, no_padding, plain)]
    /// `IPerPropertyBrowsing`'s vtable (`ocidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IPerPropertyBrowsingVtbl {
        pub query_interface: crate::Ptr = 0 | 0x0,
        pub add_ref: crate::Ptr = 8 | 0x4,
        pub release: crate::Ptr = 16 | 0x8,
        pub get_display_string: crate::Ptr = 24 | 0xc,
        pub map_property_to_page: crate::Ptr = 32 | 0x10,
        pub get_predefined_strings: crate::Ptr = 40 | 0x14,
        pub get_predefined_value: crate::Ptr = 48 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x1c, no_padding, plain)]
    /// `PROPPAGEINFO` (`ocidl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PropPageInfo {
        pub cb: u32 = 0 | 0x0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub title: crate::Ptr = 8 | 0x4,
        pub size: Size = 16 | 0x8,
        pub doc_string: crate::Ptr = 24 | 0x10,
        pub help_file: crate::Ptr = 32 | 0x14,
        pub help_context: u32 = 40 | 0x18,
        pub _pad1: [u8; crate::pick(4, 0)] = 44 | 0x1c,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x2c, no_padding, plain)]
    /// `OCPFIPARAMS` (`olectl.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct OcpfiParams {
        pub size: u32 = 0 | 0x0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub owner: crate::SPtr = 8 | 0x4,
        pub x: i32 = 16 | 0x8,
        pub y: i32 = 20 | 0xc,
        pub caption: crate::Ptr = 24 | 0x10,
        pub object_count: u32 = 32 | 0x14,
        pub _pad1: [u8; crate::pick(4, 0)] = 36 | 0x18,
        pub objects: crate::Ptr = 40 | 0x18,
        pub page_count: u32 = 48 | 0x1c,
        pub _pad2: [u8; crate::pick(4, 0)] = 52 | 0x20,
        pub pages: crate::Ptr = 56 | 0x20,
        pub lcid: u32 = 64 | 0x24,
        pub initial_property: i32 = 68 | 0x28,
    }
}
