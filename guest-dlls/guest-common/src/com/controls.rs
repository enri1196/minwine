//! Controls (D1491): `ocidl.h`'s fonts, pictures and property pages. The order
//! of the methods, their arguments and the IIDs are those of Microsoft's
//! `windows` crate 0.62.2.

use nt_types::abi::{Msg, PropPageInfo, Rect, TextMetricW};

use super::{BStr, Guid, HDc, IDispatch, IStream, IUnknown, iid, interface};
use crate::hwnd::Hwnd;
use crate::ptr::GuestPtr;

crate::handle_types! {
    /// An `HFONT`, as an argument.
    HFont;
}

interface! {
    /// `IFont` (`ocidl.h`). A `CY` is its number of ten-thousandths, and it is
    /// passed by value.
    IFont(IFontVtbl): IUnknown = iid::IID_IFONT {
        3 => get_name(out: GuestPtr<GuestPtr<BStr>>);
        4 => put_name(name: GuestPtr<BStr>);
        5 => get_size(out: GuestPtr<i64>);
        6 => put_size(size: i64);
        7 => get_bold(out: GuestPtr<u32>);
        8 => put_bold(bold: u32);
        9 => get_italic(out: GuestPtr<u32>);
        10 => put_italic(italic: u32);
        11 => get_underline(out: GuestPtr<u32>);
        12 => put_underline(underline: u32);
        13 => get_strikethrough(out: GuestPtr<u32>);
        14 => put_strikethrough(strike: u32);
        15 => get_weight(out: GuestPtr<i16>);
        16 => put_weight(weight: i16);
        17 => get_charset(out: GuestPtr<i16>);
        18 => put_charset(charset: i16);
        19 => get_handle(out: GuestPtr<HFont>);
        20 => clone(out: GuestPtr<GuestPtr<IFont>>);
        21 => is_equal(other: GuestPtr<IFont>);
        22 => set_ratio(logical: i32, himetric: i32);
        23 => query_text_metrics(out: GuestPtr<TextMetricW>);
        24 => add_ref_hfont(font: HFont);
        25 => release_hfont(font: HFont);
        26 => set_hdc(dc: HDc);
    }

    /// `IFontDisp` (`ocidl.h`): a font's properties, through `IDispatch` alone.
    IFontDisp(IFontDispVtbl): IDispatch = iid::IID_IFONTDISP {}

    /// `IFontEventsDisp` (`ocidl.h`): its one event, through `IDispatch` alone.
    IFontEventsDisp(IFontEventsDispVtbl): IDispatch = iid::IID_IFONTEVENTSDISP {}

    /// `IPicture` (`ocidl.h`). An `OLE_HANDLE` is 32 bits.
    IPicture(IPictureVtbl): IUnknown = iid::IID_IPICTURE {
        3 => get_handle(out: GuestPtr<u32>);
        4 => get_palette(out: GuestPtr<u32>);
        5 => get_type(out: GuestPtr<i16>);
        6 => get_width(out: GuestPtr<i32>);
        7 => get_height(out: GuestPtr<i32>);
        8 => render(
            dc: HDc, x: i32, y: i32, width: i32, height: i32, from_x: i32, from_y: i32, from_width: i32,
            from_height: i32, bounds: GuestPtr<Rect>,
        );
        9 => set_palette(palette: u32);
        10 => get_cur_dc(out: GuestPtr<HDc>);
        11 => select_picture(dc: HDc, old: GuestPtr<HDc>, bitmap: GuestPtr<u32>);
        12 => get_keep_original_format(out: GuestPtr<u32>);
        13 => put_keep_original_format(keep: u32);
        14 => picture_changed();
        15 => save_as_file(stream: GuestPtr<IStream>, copy: u32, size: GuestPtr<i32>);
        16 => get_attributes(out: GuestPtr<u32>);
    }

    /// `IPictureDisp` (`ocidl.h`): a picture's properties, through `IDispatch`
    /// alone.
    IPictureDisp(IPictureDispVtbl): IDispatch = iid::IID_IPICTUREDISP {}

    /// `IPropertyNotifySink` (`ocidl.h`).
    IPropertyNotifySink(IPropertyNotifySinkVtbl): IUnknown = iid::IID_IPROPERTYNOTIFYSINK {
        3 => on_changed(id: i32);
        4 => on_request_edit(id: i32);
    }

    /// `IPropertyPage` (`ocidl.h`).
    IPropertyPage(IPropertyPageVtbl): IUnknown = iid::IID_IPROPERTYPAGE {
        3 => set_page_site(site: GuestPtr<IPropertyPageSite>);
        4 => activate(parent: Hwnd, place: GuestPtr<Rect>, modal: u32);
        5 => deactivate();
        6 => get_page_info(out: GuestPtr<PropPageInfo>);
        7 => set_objects(n: u32, objects: GuestPtr<GuestPtr<IUnknown>>);
        8 => show(how: u32);
        9 => move_to(place: GuestPtr<Rect>);
        10 => is_page_dirty();
        11 => apply();
        12 => help(folder: GuestPtr<u16>);
        13 => translate_accelerator(message: GuestPtr<Msg>);
    }

    /// `IPropertyPage2` (`ocidl.h`).
    IPropertyPage2(IPropertyPage2Vtbl): IPropertyPage = iid::IID_IPROPERTYPAGE2 {
        14 => edit_property(id: i32);
    }

    /// `IPropertyPageSite` (`ocidl.h`).
    IPropertyPageSite(IPropertyPageSiteVtbl): IUnknown = iid::IID_IPROPERTYPAGESITE {
        3 => on_status_change(flags: u32);
        4 => get_locale_id(out: GuestPtr<u32>);
        5 => get_page_container(out: GuestPtr<GuestPtr<IUnknown>>);
        6 => translate_accelerator(message: GuestPtr<Msg>);
    }

    /// `IPerPropertyBrowsing` (`ocidl.h`).
    IPerPropertyBrowsing(IPerPropertyBrowsingVtbl): IUnknown = iid::IID_IPERPROPERTYBROWSING {
        3 => get_display_string;
        4 => map_property_to_page(id: i32, page: GuestPtr<Guid>);
        5 => get_predefined_strings;
        6 => get_predefined_value;
    }
}
