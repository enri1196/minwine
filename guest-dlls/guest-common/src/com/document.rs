//! OLE documents, their data, their caches, and drag and drop (D1482):
//! `objidl.h`, `oleidl.h` and `ocidl.h`. The order of the methods, their
//! arguments and the IIDs are those of Microsoft's `windows` crate 0.62.2.

use nt_types::abi::{
    ConnectData, DvTargetDevice, FormatEtc, LogPalette, Msg, OleMenuGroupWidths, OleVerb, Point, Rect, Size, StatData,
    StgMedium,
};

use super::{Guid, IBindCtx, IMoniker, IOleContainer, IUnknown, enumerators, iid, interface};
use crate::hwnd::Hwnd;
use crate::ptr::{FnPtr, GuestPtr};

crate::handle_types! {
    /// An `HDC`, as an argument.
    HDc;
    /// An `HMENU`, as an argument.
    HMenu;
    /// An `HOLEMENU`: a frame's merged menu, which
    /// `OleCreateMenuDescriptor` describes.
    HOleMenu;
}

/// What `IViewObject::Draw` calls while it draws: 0 ends the drawing. It gets
/// the number that came with it.
pub type ContinueDraw = extern "system" fn(usize) -> u32;

interface! {
    /// `IDataObject` (`objidl.h`).
    IDataObject(IDataObjectVtbl): IUnknown = iid::IID_IDATAOBJECT {
        3 => get_data(format: GuestPtr<FormatEtc>, out: GuestPtr<StgMedium>);
        4 => get_data_here(format: GuestPtr<FormatEtc>, medium: GuestPtr<StgMedium>);
        5 => query_get_data(format: GuestPtr<FormatEtc>);
        6 => get_canonical_format_etc(format: GuestPtr<FormatEtc>, out: GuestPtr<FormatEtc>);
        7 => set_data(format: GuestPtr<FormatEtc>, medium: GuestPtr<StgMedium>, release: u32);
        8 => enum_format_etc(direction: u32, out: GuestPtr<GuestPtr<IEnumFORMATETC>>);
        9 => d_advise(format: GuestPtr<FormatEtc>, advf: u32, sink: GuestPtr<IAdviseSink>, connection: GuestPtr<u32>);
        10 => d_unadvise(connection: u32);
        11 => enum_d_advise(out: GuestPtr<GuestPtr<IEnumSTATDATA>>);
    }

    /// `IAdviseSink` (`objidl.h`): its methods return nothing.
    IAdviseSink(IAdviseSinkVtbl): IUnknown = iid::IID_IADVISESINK {
        3 => on_data_change(format: GuestPtr<FormatEtc>, medium: GuestPtr<StgMedium>) -> ();
        4 => on_view_change(aspect: u32, lindex: i32) -> ();
        5 => on_rename(name: GuestPtr<IMoniker>) -> ();
        6 => on_save() -> ();
        7 => on_close() -> ();
    }

    /// `IDataAdviseHolder` (`objidl.h`).
    IDataAdviseHolder(IDataAdviseHolderVtbl): IUnknown = iid::IID_IDATAADVISEHOLDER {
        3 => advise(
            data: GuestPtr<IDataObject>, format: GuestPtr<FormatEtc>, advf: u32, sink: GuestPtr<IAdviseSink>,
            connection: GuestPtr<u32>,
        );
        4 => unadvise(connection: u32);
        5 => enum_advise(out: GuestPtr<GuestPtr<IEnumSTATDATA>>);
        6 => send_on_data_change(data: GuestPtr<IDataObject>, reserved: u32, advf: u32);
    }

    /// `IOleAdviseHolder` (`oleidl.h`).
    IOleAdviseHolder(IOleAdviseHolderVtbl): IUnknown = iid::IID_IOLEADVISEHOLDER {
        3 => advise(sink: GuestPtr<IAdviseSink>, connection: GuestPtr<u32>);
        4 => unadvise(connection: u32);
        5 => enum_advise(out: GuestPtr<GuestPtr<IEnumSTATDATA>>);
        6 => send_on_rename(name: GuestPtr<IMoniker>);
        7 => send_on_save();
        8 => send_on_close();
    }

    /// `IOleObject` (`oleidl.h`).
    IOleObject(IOleObjectVtbl): IUnknown = iid::IID_IOLEOBJECT {
        3 => set_client_site(site: GuestPtr<IOleClientSite>);
        4 => get_client_site(out: GuestPtr<GuestPtr<IOleClientSite>>);
        5 => set_host_names(application: GuestPtr<u16>, document: GuestPtr<u16>);
        6 => close(option: u32);
        7 => set_moniker(which: u32, name: GuestPtr<IMoniker>);
        8 => get_moniker(assign: u32, which: u32, out: GuestPtr<GuestPtr<IMoniker>>);
        9 => init_from_data(data: GuestPtr<IDataObject>, creation: u32, reserved: u32);
        10 => get_clipboard_data(reserved: u32, out: GuestPtr<GuestPtr<IDataObject>>);
        11 => do_verb(
            verb: i32, message: GuestPtr<Msg>, site: GuestPtr<IOleClientSite>, lindex: i32, parent: Hwnd,
            position: GuestPtr<Rect>,
        );
        12 => enum_verbs(out: GuestPtr<GuestPtr<IEnumOLEVERB>>);
        13 => update();
        14 => is_up_to_date();
        15 => get_user_class_id(out: GuestPtr<Guid>);
        16 => get_user_type(form: u32, out: GuestPtr<GuestPtr<u16>>);
        17 => set_extent(aspect: u32, extent: GuestPtr<Size>);
        18 => get_extent(aspect: u32, out: GuestPtr<Size>);
        19 => advise(sink: GuestPtr<IAdviseSink>, connection: GuestPtr<u32>);
        20 => unadvise(connection: u32);
        21 => enum_advise(out: GuestPtr<GuestPtr<IEnumSTATDATA>>);
        22 => get_misc_status(aspect: u32, out: GuestPtr<u32>);
        23 => set_color_scheme(palette: GuestPtr<LogPalette>);
    }

    /// `IOleClientSite` (`oleidl.h`).
    IOleClientSite(IOleClientSiteVtbl): IUnknown = iid::IID_IOLECLIENTSITE {
        3 => save_object();
        4 => get_moniker(assign: u32, which: u32, out: GuestPtr<GuestPtr<IMoniker>>);
        5 => get_container(out: GuestPtr<GuestPtr<IOleContainer>>);
        6 => show_object();
        7 => on_show_window(show: u32);
        8 => request_new_object_layout();
    }

    /// `IOleWindow` (`oleidl.h`).
    IOleWindow(IOleWindowVtbl): IUnknown = iid::IID_IOLEWINDOW {
        3 => get_window(out: GuestPtr<Hwnd>);
        4 => context_sensitive_help(enter: u32);
    }

    /// `IOleInPlaceUIWindow` (`oleidl.h`).
    IOleInPlaceUIWindow(IOleInPlaceUIWindowVtbl): IOleWindow = iid::IID_IOLEINPLACEUIWINDOW {
        5 => get_border(out: GuestPtr<Rect>);
        6 => request_border_space(widths: GuestPtr<Rect>);
        7 => set_border_space(widths: GuestPtr<Rect>);
        8 => set_active_object(object: GuestPtr<IOleInPlaceActiveObject>, name: GuestPtr<u16>);
    }

    /// `IOleInPlaceFrame` (`oleidl.h`).
    IOleInPlaceFrame(IOleInPlaceFrameVtbl): IOleInPlaceUIWindow = iid::IID_IOLEINPLACEFRAME {
        9 => insert_menus(shared: HMenu, widths: GuestPtr<OleMenuGroupWidths>);
        10 => set_menu(shared: HMenu, menu: HOleMenu, object: Hwnd);
        11 => remove_menus(shared: HMenu);
        12 => set_status_text(text: GuestPtr<u16>);
        13 => enable_modeless(enable: u32);
        14 => translate_accelerator(message: GuestPtr<Msg>, id: u16);
    }

    /// `IOleInPlaceActiveObject` (`oleidl.h`).
    IOleInPlaceActiveObject(IOleInPlaceActiveObjectVtbl): IOleWindow = iid::IID_IOLEINPLACEACTIVEOBJECT {
        5 => translate_accelerator(message: GuestPtr<Msg>);
        6 => on_frame_window_activate(active: u32);
        7 => on_doc_window_activate(active: u32);
        8 => resize_border(border: GuestPtr<Rect>, window: GuestPtr<IOleInPlaceUIWindow>, frame: u32);
        9 => enable_modeless(enable: u32);
    }

    /// `IOleLink` (`oleidl.h`).
    IOleLink(IOleLinkVtbl): IUnknown = iid::IID_IOLELINK {
        3 => set_update_options(option: u32);
        4 => get_update_options(out: GuestPtr<u32>);
        5 => set_source_moniker(name: GuestPtr<IMoniker>, clsid: GuestPtr<Guid>);
        6 => get_source_moniker(out: GuestPtr<GuestPtr<IMoniker>>);
        7 => set_source_display_name(name: GuestPtr<u16>);
        8 => get_source_display_name(out: GuestPtr<GuestPtr<u16>>);
        9 => bind_to_source(flags: u32, context: GuestPtr<IBindCtx>);
        10 => bind_if_running();
        11 => get_bound_source(out: GuestPtr<GuestPtr<IUnknown>>);
        12 => unbind_source();
        13 => update(context: GuestPtr<IBindCtx>);
    }

    /// `IOleCache` (`oleidl.h`).
    IOleCache(IOleCacheVtbl): IUnknown = iid::IID_IOLECACHE {
        3 => cache(format: GuestPtr<FormatEtc>, advf: u32, connection: GuestPtr<u32>);
        4 => uncache(connection: u32);
        5 => enum_cache(out: GuestPtr<GuestPtr<IEnumSTATDATA>>);
        6 => init_cache(data: GuestPtr<IDataObject>);
        7 => set_data(format: GuestPtr<FormatEtc>, medium: GuestPtr<StgMedium>, release: u32);
    }

    /// `IOleCache2` (`oleidl.h`).
    IOleCache2(IOleCache2Vtbl): IOleCache = iid::IID_IOLECACHE2 {
        8 => update_cache(data: GuestPtr<IDataObject>, which: u32, reserved: GuestPtr<u8>);
        9 => discard_cache(option: u32);
    }

    /// `IOleCacheControl` (`oleidl.h`).
    IOleCacheControl(IOleCacheControlVtbl): IUnknown = iid::IID_IOLECACHECONTROL {
        3 => on_run(data: GuestPtr<IDataObject>);
        4 => on_stop();
    }

    /// `IViewObject` (`oleidl.h`). `extra` points to more about the aspect,
    /// of which there is none for `DVASPECT_CONTENT`.
    IViewObject(IViewObjectVtbl): IUnknown = iid::IID_IVIEWOBJECT {
        3 => draw(
            aspect: u32, lindex: i32, extra: GuestPtr<u8>, device: GuestPtr<DvTargetDevice>, target: HDc, dc: HDc,
            bounds: GuestPtr<Rect>, metafile: GuestPtr<Rect>, go_on: FnPtr<ContinueDraw>, with: usize,
        );
        4 => get_color_set(
            aspect: u32, lindex: i32, extra: GuestPtr<u8>, device: GuestPtr<DvTargetDevice>, target: HDc,
            out: GuestPtr<GuestPtr<LogPalette>>,
        );
        5 => freeze(aspect: u32, lindex: i32, extra: GuestPtr<u8>, out: GuestPtr<u32>);
        6 => unfreeze(freeze: u32);
        7 => set_advise(aspects: u32, advf: u32, sink: GuestPtr<IAdviseSink>);
        8 => get_advise(aspects: GuestPtr<u32>, advf: GuestPtr<u32>, sink: GuestPtr<GuestPtr<IAdviseSink>>);
    }

    /// `IViewObject2` (`oleidl.h`).
    IViewObject2(IViewObject2Vtbl): IViewObject = iid::IID_IVIEWOBJECT2 {
        9 => get_extent(aspect: u32, lindex: i32, device: GuestPtr<DvTargetDevice>, out: GuestPtr<Size>);
    }

    /// `IRunnableObject` (`objidl.h`). `IsRunning` answers a `BOOL`.
    IRunnableObject(IRunnableObjectVtbl): IUnknown = iid::IID_IRUNNABLEOBJECT {
        3 => get_running_class(out: GuestPtr<Guid>);
        4 => run(context: GuestPtr<IBindCtx>);
        5 => is_running() -> u32;
        6 => lock_running(lock: u32, last_closes: u32);
        7 => set_contained_object(contained: u32);
    }

    /// `IForegroundTransfer` (`objidl.h`).
    IForegroundTransfer(IForegroundTransferVtbl): IUnknown = iid::IID_IFOREGROUNDTRANSFER {
        3 => allow_foreground_transfer(reserved: GuestPtr<u8>);
    }

    /// `IDropSource` (`oleidl.h`).
    IDropSource(IDropSourceVtbl): IUnknown = iid::IID_IDROPSOURCE {
        3 => query_continue_drag(escape: u32, keys: u32);
        4 => give_feedback(effect: u32);
    }

    /// `IDropTarget` (`oleidl.h`). `at` is a `POINTL`, by value.
    IDropTarget(IDropTargetVtbl): IUnknown = iid::IID_IDROPTARGET {
        3 => drag_enter(data: GuestPtr<IDataObject>, keys: u32, at: Point, effect: GuestPtr<u32>);
        4 => drag_over(keys: u32, at: Point, effect: GuestPtr<u32>);
        5 => drag_leave();
        6 => drop(data: GuestPtr<IDataObject>, keys: u32, at: Point, effect: GuestPtr<u32>);
    }

    /// `IConnectionPointContainer` (`ocidl.h`).
    IConnectionPointContainer(IConnectionPointContainerVtbl): IUnknown = iid::IID_ICONNECTIONPOINTCONTAINER {
        3 => enum_connection_points(out: GuestPtr<GuestPtr<IEnumConnectionPoints>>);
        4 => find_connection_point(iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IConnectionPoint>>);
    }

    /// `IConnectionPoint` (`ocidl.h`).
    IConnectionPoint(IConnectionPointVtbl): IUnknown = iid::IID_ICONNECTIONPOINT {
        3 => get_connection_interface(out: GuestPtr<Guid>);
        4 => get_connection_point_container(out: GuestPtr<GuestPtr<IConnectionPointContainer>>);
        5 => advise(sink: GuestPtr<IUnknown>, cookie: GuestPtr<u32>);
        6 => unadvise(cookie: u32);
        7 => enum_connections(out: GuestPtr<GuestPtr<IEnumConnections>>);
    }
}

enumerators! {
    /// `IEnumFORMATETC` (`objidl.h`).
    IEnumFORMATETC(IEnumFORMATETCVtbl) of FormatEtc = iid::IID_IENUMFORMATETC;
    /// `IEnumOLEVERB` (`oleidl.h`).
    IEnumOLEVERB(IEnumOLEVERBVtbl) of OleVerb = iid::IID_IENUMOLEVERB;
    /// `IEnumSTATDATA` (`objidl.h`).
    IEnumSTATDATA(IEnumSTATDATAVtbl) of StatData = iid::IID_IENUMSTATDATA;
    /// `IEnumConnectionPoints` (`ocidl.h`).
    IEnumConnectionPoints(IEnumConnectionPointsVtbl) of GuestPtr<IConnectionPoint> = iid::IID_IENUMCONNECTIONPOINTS;
    /// `IEnumConnections` (`ocidl.h`).
    IEnumConnections(IEnumConnectionsVtbl) of ConnectData = iid::IID_IENUMCONNECTIONS;
}
