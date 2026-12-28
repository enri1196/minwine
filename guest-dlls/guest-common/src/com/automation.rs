//! Automation (D1489): `oaidl.h`'s objects and type libraries. The order of the
//! methods, their arguments and the IIDs are those of Microsoft's `windows`
//! crate 0.62.2.

use nt_types::abi::{
    CustData, DispParams, ExcepInfo, FuncDesc, ParamDesc, TlibAttr, TypeAttr, TypeDesc, VarDesc, Variant,
};

use super::{Guid, IUnknown, iid, interface};
use crate::ptr::GuestPtr;

/// The text of a `BSTR`, whose length is before it: a `GuestPtr<BStr>` is a
/// `BSTR`, and only oleaut32's functions free or measure it. Its units are
/// read through `cast::<u16>()`.
pub enum BStr {}

/// A structure that an `IRecordInfo` describes.
pub enum Record {}

/// What `AddressOfMember` finds, a function or a variable of a DLL, and what a
/// `BINDPTR` has, which its `DESCKIND` tells.
pub enum Member {}

interface! {
    /// `IDispatch` (`oaidl.h`).
    IDispatch(IDispatchVtbl): IUnknown = iid::IID_IDISPATCH {
        3 => get_type_info_count(out: GuestPtr<u32>);
        4 => get_type_info(index: u32, lcid: u32, out: GuestPtr<GuestPtr<ITypeInfo>>);
        5 => get_ids_of_names(
            iid: GuestPtr<Guid>, names: GuestPtr<GuestPtr<u16>>, n: u32, lcid: u32, ids: GuestPtr<i32>,
        );
        6 => invoke(
            id: i32, iid: GuestPtr<Guid>, lcid: u32, flags: u16, args: GuestPtr<DispParams>,
            result: GuestPtr<Variant>, exception: GuestPtr<ExcepInfo>, bad_arg: GuestPtr<u32>,
        );
    }

    /// `ITypeInfo` (`oaidl.h`).
    ITypeInfo(ITypeInfoVtbl): IUnknown = iid::IID_ITYPEINFO {
        3 => get_type_attr(out: GuestPtr<GuestPtr<TypeAttr>>);
        4 => get_type_comp(out: GuestPtr<GuestPtr<ITypeComp>>);
        5 => get_func_desc(index: u32, out: GuestPtr<GuestPtr<FuncDesc>>);
        6 => get_var_desc(index: u32, out: GuestPtr<GuestPtr<VarDesc>>);
        7 => get_names(id: i32, names: GuestPtr<GuestPtr<BStr>>, room: u32, given: GuestPtr<u32>);
        8 => get_ref_type_of_impl_type(index: u32, out: GuestPtr<u32>);
        9 => get_impl_type_flags(index: u32, out: GuestPtr<i32>);
        10 => get_ids_of_names(names: GuestPtr<GuestPtr<u16>>, n: u32, ids: GuestPtr<i32>);
        11 => invoke(
            instance: GuestPtr<IUnknown>, id: i32, flags: u16, args: GuestPtr<DispParams>, result: GuestPtr<Variant>,
            exception: GuestPtr<ExcepInfo>, bad_arg: GuestPtr<u32>,
        );
        12 => get_documentation(
            id: i32, name: GuestPtr<GuestPtr<BStr>>, doc: GuestPtr<GuestPtr<BStr>>, context: GuestPtr<u32>,
            file: GuestPtr<GuestPtr<BStr>>,
        );
        13 => get_dll_entry(
            id: i32, invoke: u32, dll: GuestPtr<GuestPtr<BStr>>, name: GuestPtr<GuestPtr<BStr>>,
            ordinal: GuestPtr<u16>,
        );
        14 => get_ref_type_info(reference: u32, out: GuestPtr<GuestPtr<ITypeInfo>>);
        15 => address_of_member(id: i32, invoke: u32, out: GuestPtr<GuestPtr<Member>>);
        16 => create_instance(outer: GuestPtr<IUnknown>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>);
        17 => get_mops(id: i32, out: GuestPtr<GuestPtr<BStr>>);
        18 => get_containing_type_lib(out: GuestPtr<GuestPtr<ITypeLib>>, index: GuestPtr<u32>);
        19 => release_type_attr(p: GuestPtr<TypeAttr>) -> ();
        20 => release_func_desc(p: GuestPtr<FuncDesc>) -> ();
        21 => release_var_desc(p: GuestPtr<VarDesc>) -> ();
    }

    /// `ITypeInfo2` (`oaidl.h`).
    ITypeInfo2(ITypeInfo2Vtbl): ITypeInfo = iid::IID_ITYPEINFO2 {
        22 => get_type_kind(out: GuestPtr<u32>);
        23 => get_type_flags(out: GuestPtr<u32>);
        24 => get_func_index_of_mem_id(id: i32, invoke: u32, out: GuestPtr<u32>);
        25 => get_var_index_of_mem_id(id: i32, out: GuestPtr<u32>);
        26 => get_cust_data(guid: GuestPtr<Guid>, out: GuestPtr<Variant>);
        27 => get_func_cust_data(index: u32, guid: GuestPtr<Guid>, out: GuestPtr<Variant>);
        28 => get_param_cust_data(function: u32, index: u32, guid: GuestPtr<Guid>, out: GuestPtr<Variant>);
        29 => get_var_cust_data(index: u32, guid: GuestPtr<Guid>, out: GuestPtr<Variant>);
        30 => get_impl_type_cust_data(index: u32, guid: GuestPtr<Guid>, out: GuestPtr<Variant>);
        31 => get_documentation2(
            id: i32, lcid: u32, text: GuestPtr<GuestPtr<BStr>>, context: GuestPtr<u32>,
            dll: GuestPtr<GuestPtr<BStr>>,
        );
        32 => get_all_cust_data(out: GuestPtr<CustData>);
        33 => get_all_func_cust_data(index: u32, out: GuestPtr<CustData>);
        34 => get_all_param_cust_data(function: u32, index: u32, out: GuestPtr<CustData>);
        35 => get_all_var_cust_data(index: u32, out: GuestPtr<CustData>);
        36 => get_all_impl_type_cust_data(index: u32, out: GuestPtr<CustData>);
    }

    /// `ITypeLib` (`oaidl.h`).
    ITypeLib(ITypeLibVtbl): IUnknown = iid::IID_ITYPELIB {
        3 => get_type_info_count() -> u32;
        4 => get_type_info(index: u32, out: GuestPtr<GuestPtr<ITypeInfo>>);
        5 => get_type_info_type(index: u32, out: GuestPtr<u32>);
        6 => get_type_info_of_guid(guid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<ITypeInfo>>);
        7 => get_lib_attr(out: GuestPtr<GuestPtr<TlibAttr>>);
        8 => get_type_comp(out: GuestPtr<GuestPtr<ITypeComp>>);
        9 => get_documentation(
            index: i32, name: GuestPtr<GuestPtr<BStr>>, doc: GuestPtr<GuestPtr<BStr>>, context: GuestPtr<u32>,
            file: GuestPtr<GuestPtr<BStr>>,
        );
        10 => is_name(name: GuestPtr<u16>, hash: u32, out: GuestPtr<u32>);
        11 => find_name(
            name: GuestPtr<u16>, hash: u32, infos: GuestPtr<GuestPtr<ITypeInfo>>, ids: GuestPtr<i32>,
            found: GuestPtr<u16>,
        );
        12 => release_t_lib_attr(p: GuestPtr<TlibAttr>) -> ();
    }

    /// `ITypeLib2` (`oaidl.h`).
    ITypeLib2(ITypeLib2Vtbl): ITypeLib = iid::IID_ITYPELIB2 {
        13 => get_cust_data(guid: GuestPtr<Guid>, out: GuestPtr<Variant>);
        14 => get_lib_statistics(names: GuestPtr<u32>, characters: GuestPtr<u32>);
        15 => get_documentation2(
            index: i32, lcid: u32, text: GuestPtr<GuestPtr<BStr>>, context: GuestPtr<u32>,
            dll: GuestPtr<GuestPtr<BStr>>,
        );
        16 => get_all_cust_data(out: GuestPtr<CustData>);
    }

    /// `ITypeComp` (`oaidl.h`).
    ITypeComp(ITypeCompVtbl): IUnknown = iid::IID_ITYPECOMP {
        3 => bind(
            name: GuestPtr<u16>, hash: u32, flags: u16, info: GuestPtr<GuestPtr<ITypeInfo>>, kind: GuestPtr<u32>,
            out: GuestPtr<GuestPtr<Member>>,
        );
        4 => bind_type(
            name: GuestPtr<u16>, hash: u32, info: GuestPtr<GuestPtr<ITypeInfo>>, comp: GuestPtr<GuestPtr<ITypeComp>>,
        );
    }

    /// `ICreateTypeInfo` (`oaidl.h`). An `IDLDESC` has a pointer that is not
    /// used, and flags: a `PARAMDESC`'s shape.
    ICreateTypeInfo(ICreateTypeInfoVtbl): IUnknown = iid::IID_ICREATETYPEINFO {
        3 => set_guid(guid: GuestPtr<Guid>);
        4 => set_type_flags(flags: u32);
        5 => set_doc_string(text: GuestPtr<u16>);
        6 => set_help_context(context: u32);
        7 => set_version(major: u16, minor: u16);
        8 => add_ref_type_info(info: GuestPtr<ITypeInfo>, out: GuestPtr<u32>);
        9 => add_func_desc(index: u32, desc: GuestPtr<FuncDesc>);
        10 => add_impl_type(index: u32, reference: u32);
        11 => set_impl_type_flags(index: u32, flags: i32);
        12 => set_alignment(alignment: u16);
        13 => set_schema(schema: GuestPtr<u16>);
        14 => add_var_desc(index: u32, desc: GuestPtr<VarDesc>);
        15 => set_func_and_param_names(index: u32, names: GuestPtr<GuestPtr<u16>>, n: u32);
        16 => set_var_name(index: u32, name: GuestPtr<u16>);
        17 => set_type_desc_alias(desc: GuestPtr<TypeDesc>);
        18 => define_func_as_dll_entry(index: u32, dll: GuestPtr<u16>, name: GuestPtr<u16>);
        19 => set_func_doc_string(index: u32, text: GuestPtr<u16>);
        20 => set_var_doc_string(index: u32, text: GuestPtr<u16>);
        21 => set_func_help_context(index: u32, context: u32);
        22 => set_var_help_context(index: u32, context: u32);
        23 => set_mops(index: u32, mops: GuestPtr<BStr>);
        24 => set_type_idldesc(desc: GuestPtr<ParamDesc>);
        25 => lay_out();
    }

    /// `ICreateTypeInfo2` (`oaidl.h`).
    ICreateTypeInfo2(ICreateTypeInfo2Vtbl): ICreateTypeInfo = iid::IID_ICREATETYPEINFO2 {
        26 => delete_func_desc(index: u32);
        27 => delete_func_desc_by_mem_id(id: i32, invoke: u32);
        28 => delete_var_desc(index: u32);
        29 => delete_var_desc_by_mem_id(id: i32);
        30 => delete_impl_type(index: u32);
        31 => set_cust_data(guid: GuestPtr<Guid>, v: GuestPtr<Variant>);
        32 => set_func_cust_data(index: u32, guid: GuestPtr<Guid>, v: GuestPtr<Variant>);
        33 => set_param_cust_data(function: u32, index: u32, guid: GuestPtr<Guid>, v: GuestPtr<Variant>);
        34 => set_var_cust_data(index: u32, guid: GuestPtr<Guid>, v: GuestPtr<Variant>);
        35 => set_impl_type_cust_data(index: u32, guid: GuestPtr<Guid>, v: GuestPtr<Variant>);
        36 => set_help_string_context(context: u32);
        37 => set_func_help_string_context(index: u32, context: u32);
        38 => set_var_help_string_context(index: u32, context: u32);
        39 => invalidate();
        40 => set_name(name: GuestPtr<u16>);
    }

    /// `ICreateTypeLib` (`oaidl.h`).
    ICreateTypeLib(ICreateTypeLibVtbl): IUnknown = iid::IID_ICREATETYPELIB {
        3 => create_type_info(name: GuestPtr<u16>, kind: u32, out: GuestPtr<GuestPtr<ICreateTypeInfo>>);
        4 => set_name(name: GuestPtr<u16>);
        5 => set_version(major: u16, minor: u16);
        6 => set_guid(guid: GuestPtr<Guid>);
        7 => set_doc_string(text: GuestPtr<u16>);
        8 => set_help_file_name(name: GuestPtr<u16>);
        9 => set_help_context(context: u32);
        10 => set_lcid(lcid: u32);
        11 => set_lib_flags(flags: u32);
        12 => save_all_changes();
    }

    /// `ICreateTypeLib2` (`oaidl.h`).
    ICreateTypeLib2(ICreateTypeLib2Vtbl): ICreateTypeLib = iid::IID_ICREATETYPELIB2 {
        13 => delete_type_info(name: GuestPtr<u16>);
        14 => set_cust_data(guid: GuestPtr<Guid>, v: GuestPtr<Variant>);
        15 => set_help_string_context(context: u32);
        16 => set_help_string_dll(name: GuestPtr<u16>);
    }

    /// `IRecordInfo` (`oaidl.h`).
    IRecordInfo(IRecordInfoVtbl): IUnknown = iid::IID_IRECORDINFO {
        3 => record_init(new: GuestPtr<Record>);
        4 => record_clear(record: GuestPtr<Record>);
        5 => record_copy(from: GuestPtr<Record>, to: GuestPtr<Record>);
        6 => get_guid(out: GuestPtr<Guid>);
        7 => get_name(out: GuestPtr<GuestPtr<BStr>>);
        8 => get_size(out: GuestPtr<u32>);
        9 => get_type_info(out: GuestPtr<GuestPtr<ITypeInfo>>);
        10 => get_field(record: GuestPtr<Record>, name: GuestPtr<u16>, out: GuestPtr<Variant>);
        11 => get_field_no_copy(
            record: GuestPtr<Record>, name: GuestPtr<u16>, out: GuestPtr<Variant>, data: GuestPtr<GuestPtr<Record>>,
        );
        12 => put_field(flags: u32, record: GuestPtr<Record>, name: GuestPtr<u16>, v: GuestPtr<Variant>);
        13 => put_field_no_copy(flags: u32, record: GuestPtr<Record>, name: GuestPtr<u16>, v: GuestPtr<Variant>);
        14 => get_field_names(n: GuestPtr<u32>, names: GuestPtr<GuestPtr<BStr>>);
        15 => is_matching_type(other: GuestPtr<IRecordInfo>) -> u32;
        16 => record_create() -> GuestPtr<Record>;
        17 => record_create_copy(from: GuestPtr<Record>, out: GuestPtr<GuestPtr<Record>>);
        18 => record_destroy(record: GuestPtr<Record>);
    }
}
