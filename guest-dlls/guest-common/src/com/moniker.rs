//! Monikers and what binds them (D1482): `objidl.h` and `oleidl.h`. The order
//! of the methods, their arguments and the IIDs are those of Microsoft's
//! `windows` crate 0.62.2.

use nt_types::abi::{BindOpts, FileTime};

use super::{Guid, IPersistStream, IUnknown, enumerators, iid, interface};
use crate::ptr::GuestPtr;

interface! {
    /// `IMoniker` (`objidl.h`). `left` is the moniker that this one stands
    /// after in a composite.
    IMoniker(IMonikerVtbl): IPersistStream = iid::IID_IMONIKER {
        8 => bind_to_object(
            context: GuestPtr<IBindCtx>, left: GuestPtr<IMoniker>, iid: GuestPtr<Guid>,
            out: GuestPtr<GuestPtr<IUnknown>>,
        );
        9 => bind_to_storage(
            context: GuestPtr<IBindCtx>, left: GuestPtr<IMoniker>, iid: GuestPtr<Guid>,
            out: GuestPtr<GuestPtr<IUnknown>>,
        );
        // `left` is replaced too.
        10 => reduce(
            context: GuestPtr<IBindCtx>, how_far: u32, left: GuestPtr<GuestPtr<IMoniker>>,
            out: GuestPtr<GuestPtr<IMoniker>>,
        );
        11 => compose_with(right: GuestPtr<IMoniker>, only_if_not_generic: u32, out: GuestPtr<GuestPtr<IMoniker>>);
        12 => enumerate(forward: u32, out: GuestPtr<GuestPtr<IEnumMoniker>>);
        13 => is_equal(other: GuestPtr<IMoniker>);
        14 => hash(out: GuestPtr<u32>);
        15 => is_running(context: GuestPtr<IBindCtx>, left: GuestPtr<IMoniker>, newly: GuestPtr<IMoniker>);
        16 => get_time_of_last_change(
            context: GuestPtr<IBindCtx>, left: GuestPtr<IMoniker>, out: GuestPtr<FileTime>,
        );
        17 => inverse(out: GuestPtr<GuestPtr<IMoniker>>);
        18 => common_prefix_with(other: GuestPtr<IMoniker>, out: GuestPtr<GuestPtr<IMoniker>>);
        19 => relative_path_to(other: GuestPtr<IMoniker>, out: GuestPtr<GuestPtr<IMoniker>>);
        20 => get_display_name(
            context: GuestPtr<IBindCtx>, left: GuestPtr<IMoniker>, out: GuestPtr<GuestPtr<u16>>,
        );
        21 => parse_display_name(
            context: GuestPtr<IBindCtx>, left: GuestPtr<IMoniker>, name: GuestPtr<u16>, eaten: GuestPtr<u32>,
            out: GuestPtr<GuestPtr<IMoniker>>,
        );
        22 => is_system_moniker(kind: GuestPtr<u32>);
    }

    /// `IROTData` (`objidl.h`).
    IROTData(IROTDataVtbl): IUnknown = iid::IID_IROTDATA {
        3 => get_comparison_data(data: GuestPtr<u8>, max: u32, len: GuestPtr<u32>);
    }

    /// `IBindCtx` (`objidl.h`). The size of a `BIND_OPTS` says how much of it
    /// there is.
    IBindCtx(IBindCtxVtbl): IUnknown = iid::IID_IBINDCTX {
        3 => register_object_bound(object: GuestPtr<IUnknown>);
        4 => revoke_object_bound(object: GuestPtr<IUnknown>);
        5 => release_bound_objects();
        6 => set_bind_options(options: GuestPtr<BindOpts>);
        7 => get_bind_options(options: GuestPtr<BindOpts>);
        8 => get_running_object_table(out: GuestPtr<GuestPtr<IRunningObjectTable>>);
        9 => register_object_param(key: GuestPtr<u16>, object: GuestPtr<IUnknown>);
        10 => get_object_param(key: GuestPtr<u16>, out: GuestPtr<GuestPtr<IUnknown>>);
        11 => enum_object_param(out: GuestPtr<GuestPtr<IEnumString>>);
        12 => revoke_object_param(key: GuestPtr<u16>);
    }

    /// `IRunningObjectTable` (`objidl.h`).
    IRunningObjectTable(IRunningObjectTableVtbl): IUnknown = iid::IID_IRUNNINGOBJECTTABLE {
        3 => register(flags: u32, object: GuestPtr<IUnknown>, name: GuestPtr<IMoniker>, cookie: GuestPtr<u32>);
        4 => revoke(cookie: u32);
        5 => is_running(name: GuestPtr<IMoniker>);
        6 => get_object(name: GuestPtr<IMoniker>, out: GuestPtr<GuestPtr<IUnknown>>);
        7 => note_change_time(cookie: u32, time: GuestPtr<FileTime>);
        8 => get_time_of_last_change(name: GuestPtr<IMoniker>, out: GuestPtr<FileTime>);
        9 => enum_running(out: GuestPtr<GuestPtr<IEnumMoniker>>);
    }

    /// `IParseDisplayName` (`oleidl.h`).
    IParseDisplayName(IParseDisplayNameVtbl): IUnknown = iid::IID_IPARSEDISPLAYNAME {
        3 => parse_display_name(
            context: GuestPtr<IBindCtx>, name: GuestPtr<u16>, eaten: GuestPtr<u32>,
            out: GuestPtr<GuestPtr<IMoniker>>,
        );
    }

    /// `IOleContainer` (`oleidl.h`).
    IOleContainer(IOleContainerVtbl): IParseDisplayName = iid::IID_IOLECONTAINER {
        4 => enum_objects(flags: u32, out: GuestPtr<GuestPtr<IEnumUnknown>>);
        5 => lock_container(lock: u32);
    }

    /// `IOleItemContainer` (`oleidl.h`).
    IOleItemContainer(IOleItemContainerVtbl): IOleContainer = iid::IID_IOLEITEMCONTAINER {
        6 => get_object(
            item: GuestPtr<u16>, speed: u32, context: GuestPtr<IBindCtx>, iid: GuestPtr<Guid>,
            out: GuestPtr<GuestPtr<IUnknown>>,
        );
        7 => get_object_storage(
            item: GuestPtr<u16>, context: GuestPtr<IBindCtx>, iid: GuestPtr<Guid>,
            out: GuestPtr<GuestPtr<IUnknown>>,
        );
        8 => is_running(item: GuestPtr<u16>);
    }

    /// `IClassActivator` (`objidl.h`).
    IClassActivator(IClassActivatorVtbl): IUnknown = iid::IID_ICLASSACTIVATOR {
        3 => get_class_object(
            clsid: GuestPtr<Guid>, context: u32, locale: u32, iid: GuestPtr<Guid>,
            out: GuestPtr<GuestPtr<IUnknown>>,
        );
    }
}

enumerators! {
    /// `IEnumUnknown` (`objidl.h`).
    IEnumUnknown(IEnumUnknownVtbl) of GuestPtr<IUnknown> = iid::IID_IENUMUNKNOWN;
    /// `IEnumString` (`objidl.h`): the caller frees each with `CoTaskMemFree`.
    IEnumString(IEnumStringVtbl) of GuestPtr<u16> = iid::IID_IENUMSTRING;
    /// `IEnumMoniker` (`objidl.h`).
    IEnumMoniker(IEnumMonikerVtbl) of GuestPtr<IMoniker> = iid::IID_IENUMMONIKER;
}
