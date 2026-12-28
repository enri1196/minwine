//! The shell interfaces that comdlg32.dll calls on the program's objects
//! (D1344): a shell item, and what `IFileDialog::Advise` is given. Their method
//! tables are `nt_types::abi`'s, which shell32.dll and comdlg32.dll build
//! their own items' with.

use nt_types::abi::{IFileDialogControlEventsVtbl, IFileDialogEventsVtbl, IShellItemVtbl};

use super::{Guid, IUnknown, Interface, iid, interface};
use crate::field;
use crate::handle::HKey;
use crate::hwnd::Hwnd;
use crate::ptr::{GuestFn, GuestPtr};

interface! {
    /// `IQueryAssociations` (`shlwapi.h`, D1467). `what` is an `ASSOCSTR`, an `ASSOCKEY`, an
    /// `ASSOCDATA` or an `ASSOCENUM`.
    IQueryAssociations(IQueryAssociationsVtbl): IUnknown = iid::IID_IQUERYASSOCIATIONS {
        3 => init(flags: u32, name: GuestPtr<u16>, key: HKey, window: Hwnd);
        4 => get_string(
            flags: u32, what: u32, extra: GuestPtr<u16>, out: GuestPtr<u16>, count: GuestPtr<u32>,
        );
        5 => get_key(flags: u32, what: u32, extra: GuestPtr<u16>, out: GuestPtr<HKey>);
        6 => get_data(flags: u32, what: u32, extra: GuestPtr<u16>, out: GuestPtr<u8>, size: GuestPtr<u32>);
        7 => get_enum(
            flags: u32, what: u32, extra: GuestPtr<u16>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>,
        );
    }
}

/// `IFileDialog` (`shobjidl_core.h`), as an argument: what `IFileOpenDialog`
/// and `IFileSaveDialog` share.
pub enum IFileDialog {}
/// `IFileDialogCustomize` (`shobjidl_core.h`), as an argument.
pub enum IFileDialogCustomize {}

/// Interfaces over a method table of `nt_types::abi`, with the methods that
/// are called, by their names in the table; each returns an `HRESULT`.
macro_rules! called {
    ($(
        $(#[$doc:meta])*
        $name:ident($vtbl:ident) {
            $( $method:ident($($arg:ident: $ty:ty),*); )*
        }
    )*) => { $(
        $(#[$doc])*
        #[repr(C)]
        pub struct $name {
            vtbl: GuestPtr<$vtbl>,
        }

        impl Interface for $name {
            type Vtbl = $vtbl;
        }

        impl GuestPtr<$name> {
            $(
                pub fn $method(self $(, $arg: $ty)*) -> u32 {
                    type Method = extern "system" fn(GuestPtr<$name> $(, $ty)*) -> u32;
                    let f = field!(field!(self, $name.vtbl).read(), $vtbl.$method).read();
                    GuestFn::<Method>::new(nt_types::wide(f)).call((self, $($arg),*))
                }
            )*
        }
    )* };
}

called! {
    /// `IShellItem` (`shobjidl_core.h`).
    IShellItem(IShellItemVtbl) {
        // The caller frees the name with `CoTaskMemFree`.
        get_display_name(form: u32, name: GuestPtr<GuestPtr<u16>>);
    }

    /// `IFileDialogEvents` (`shobjidl_core.h`), the program's.
    IFileDialogEvents(IFileDialogEventsVtbl) {
        on_file_ok(dialog: GuestPtr<IFileDialog>);
        on_folder_changing(dialog: GuestPtr<IFileDialog>, folder: GuestPtr<IShellItem>);
        on_folder_change(dialog: GuestPtr<IFileDialog>);
        on_selection_change(dialog: GuestPtr<IFileDialog>);
        on_type_change(dialog: GuestPtr<IFileDialog>);
        on_overwrite(dialog: GuestPtr<IFileDialog>, item: GuestPtr<IShellItem>, response: GuestPtr<u32>);
    }

    /// `IFileDialogControlEvents` (`shobjidl_core.h`), the program's.
    IFileDialogControlEvents(IFileDialogControlEventsVtbl) {
        on_item_selected(dialog: GuestPtr<IFileDialogCustomize>, control: u32, item: u32);
        on_button_clicked(dialog: GuestPtr<IFileDialogCustomize>, control: u32);
        on_check_button_toggled(dialog: GuestPtr<IFileDialogCustomize>, control: u32, checked: u32);
    }
}
