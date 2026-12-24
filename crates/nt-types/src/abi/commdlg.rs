//! The common dialogs' structures (`commdlg.h`) and the file dialog's COM
//! vtables (`shobjidl.h`) that comdlg32.dll reads, writes and builds (D753).
//! Layouts from the SDK headers with clang's `offsetof` on x64
//! (`docs/m9-evidence/task46-comdlg32/layout-records.txt`); the A
//! structures have the same layouts, their strings being bytes.

use super::{IUnknownVtbl, NmHdr};

crate::abi_struct! {
    #[layout(size = 152, x86 = 0x58, no_padding, plain)]
    /// `OPENFILENAMEW` (and `OPENFILENAMEA`): GetOpenFileName and
    /// GetSaveFileName. `OPENFILENAME_SIZE_VERSION_400` is the first 136 bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct OpenFileNameW {
        pub struct_size: u32 = 0 | 0x0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub owner: crate::SPtr = 8 | 0x4,
        pub instance: crate::Ptr = 16 | 0x8,
        pub filter: crate::Ptr = 24 | 0xC,
        pub custom_filter: crate::Ptr = 32 | 0x10,
        pub max_cust_filter: u32 = 40 | 0x14,
        pub filter_index: u32 = 44 | 0x18,
        pub file: crate::Ptr = 48 | 0x1C,
        pub max_file: u32 = 56 | 0x20,
        pub _pad1: [u8; crate::pick(4, 0)] = 60 | 0x24,
        pub file_title: crate::Ptr = 64 | 0x24,
        pub max_file_title: u32 = 72 | 0x28,
        pub _pad2: [u8; crate::pick(4, 0)] = 76 | 0x2C,
        pub initial_dir: crate::Ptr = 80 | 0x2C,
        pub title: crate::Ptr = 88 | 0x30,
        pub flags: u32 = 96 | 0x34,
        pub file_offset: u16 = 100 | 0x38,
        pub file_extension: u16 = 102 | 0x3A,
        pub def_ext: crate::Ptr = 104 | 0x3C,
        pub cust_data: crate::SPtr = 112 | 0x40,
        pub hook: crate::Ptr = 120 | 0x44,
        pub template_name: crate::Ptr = 128 | 0x48,
        pub reserved_ptr: crate::Ptr = 136 | 0x4C,
        pub reserved: u32 = 144 | 0x50,
        pub flags_ex: u32 = 148 | 0x54,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `OFNOTIFYW` (and `OFNOTIFYA`): an Explorer-style hook's `WM_NOTIFY`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct OfNotifyW {
        pub hdr: NmHdr = 0 | 0x0,
        pub ofn: crate::Ptr = 24 | 0xC,
        pub file: crate::Ptr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `COMDLG_FILTERSPEC` (`shtypes.h`): one type of
    /// `IFileDialog::SetFileTypes`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ComdlgFilterSpec {
        pub name: crate::Ptr = 0 | 0x0,
        pub spec: crate::Ptr = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x24, no_padding, plain)]
    /// `CHOOSECOLORW` (and `CHOOSECOLORA`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ChooseColorW {
        pub struct_size: u32 = 0 | 0x0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub owner: crate::SPtr = 8 | 0x4,
        pub instance: crate::SPtr = 16 | 0x8,
        pub rgb_result: u32 = 24 | 0xC,
        pub _pad1: [u8; crate::pick(4, 0)] = 28 | 0x10,
        pub cust_colors: crate::Ptr = 32 | 0x10,
        pub flags: u32 = 40 | 0x14,
        pub _pad2: [u8; crate::pick(4, 0)] = 44 | 0x18,
        pub cust_data: crate::SPtr = 48 | 0x18,
        pub hook: crate::Ptr = 56 | 0x1C,
        pub template_name: crate::Ptr = 64 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 104, x86 = 0x3C, no_padding, plain)]
    /// `CHOOSEFONTW` (and `CHOOSEFONTA`, whose `lpLogFont` is a `LOGFONTA`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ChooseFontW {
        pub struct_size: u32 = 0 | 0x0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub owner: crate::SPtr = 8 | 0x4,
        pub dc: crate::SPtr = 16 | 0x8,
        pub log_font: crate::Ptr = 24 | 0xC,
        pub point_size: i32 = 32 | 0x10,
        pub flags: u32 = 36 | 0x14,
        pub rgb_colors: u32 = 40 | 0x18,
        pub _pad1: [u8; crate::pick(4, 0)] = 44 | 0x1C,
        pub cust_data: crate::SPtr = 48 | 0x1C,
        pub hook: crate::Ptr = 56 | 0x20,
        pub template_name: crate::Ptr = 64 | 0x24,
        pub instance: crate::Ptr = 72 | 0x28,
        pub style: crate::Ptr = 80 | 0x2C,
        pub font_type: u16 = 88 | 0x30,
        pub _pad2: u16 = 90 | 0x32,
        pub size_min: i32 = 92 | 0x34,
        pub size_max: i32 = 96 | 0x38,
        pub _pad3: [u8; crate::pick(4, 0)] = 100 | 0x3C,
    }
}

crate::abi_struct! {
    #[layout(size = 120, x86 = 0x42, no_padding, plain)]
    /// `PRINTDLGW` (and `PRINTDLGA`).
    #[repr(C)]
    // `commdlg.h` packs its structures to 1 byte in x86 (`pshpack1.h`).
    #[cfg_attr(target_pointer_width = "32", repr(packed))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PrintDlgW {
        pub struct_size: u32 = 0 | 0x0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub owner: crate::SPtr = 8 | 0x4,
        pub dev_mode: crate::Ptr = 16 | 0x8,
        pub dev_names: crate::Ptr = 24 | 0xC,
        pub dc: crate::SPtr = 32 | 0x10,
        pub flags: u32 = 40 | 0x14,
        pub from_page: u16 = 44 | 0x18,
        pub to_page: u16 = 46 | 0x1A,
        pub min_page: u16 = 48 | 0x1C,
        pub max_page: u16 = 50 | 0x1E,
        pub copies: u16 = 52 | 0x20,
        pub _pad1: [u8; crate::pick(2, 0)] = 54 | 0x22,
        pub instance: crate::Ptr = 56 | 0x22,
        pub cust_data: crate::SPtr = 64 | 0x26,
        pub print_hook: crate::Ptr = 72 | 0x2A,
        pub setup_hook: crate::Ptr = 80 | 0x2E,
        pub print_template_name: crate::Ptr = 88 | 0x32,
        pub setup_template_name: crate::Ptr = 96 | 0x36,
        pub print_template: crate::Ptr = 104 | 0x3A,
        pub setup_template: crate::Ptr = 112 | 0x3E,
    }
}

crate::abi_struct! {
    #[layout(size = 136, x86 = 0x54, no_padding, plain)]
    /// `PRINTDLGEXW`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PrintDlgExW {
        pub struct_size: u32 = 0 | 0x0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        pub owner: crate::SPtr = 8 | 0x4,
        pub dev_mode: crate::Ptr = 16 | 0x8,
        pub dev_names: crate::Ptr = 24 | 0xC,
        pub dc: crate::SPtr = 32 | 0x10,
        pub flags: u32 = 40 | 0x14,
        pub flags2: u32 = 44 | 0x18,
        pub exclusion_flags: u32 = 48 | 0x1C,
        pub page_ranges: u32 = 52 | 0x20,
        pub max_page_ranges: u32 = 56 | 0x24,
        pub _pad1: [u8; crate::pick(4, 0)] = 60 | 0x28,
        pub page_range_list: crate::Ptr = 64 | 0x28,
        pub min_page: u32 = 72 | 0x2C,
        pub max_page: u32 = 76 | 0x30,
        pub copies: u32 = 80 | 0x34,
        pub _pad2: [u8; crate::pick(4, 0)] = 84 | 0x38,
        pub instance: crate::Ptr = 88 | 0x38,
        pub print_template_name: crate::Ptr = 96 | 0x3C,
        pub callback: crate::Ptr = 104 | 0x40,
        pub property_pages: u32 = 112 | 0x44,
        pub _pad3: [u8; crate::pick(4, 0)] = 116 | 0x48,
        pub property_page_list: crate::Ptr = 120 | 0x48,
        pub start_page: u32 = 128 | 0x4C,
        pub result_action: u32 = 132 | 0x50,
    }
}

crate::abi_struct! {
    #[layout(size = 232, x86 = 0x74, no_padding, plain)]
    /// `IFileOpenDialogVtbl`: `IModalWindow::Show`, `IFileDialog`'s methods,
    /// then `GetResults` and `GetSelectedItems`. comdlg32 builds it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IFileOpenDialogVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub show: crate::Ptr = 24 | 0xc,
        pub set_file_types: crate::Ptr = 32 | 0x10,
        pub set_file_type_index: crate::Ptr = 40 | 0x14,
        pub get_file_type_index: crate::Ptr = 48 | 0x18,
        pub advise: crate::Ptr = 56 | 0x1c,
        pub unadvise: crate::Ptr = 64 | 0x20,
        pub set_options: crate::Ptr = 72 | 0x24,
        pub get_options: crate::Ptr = 80 | 0x28,
        pub set_default_folder: crate::Ptr = 88 | 0x2c,
        pub set_folder: crate::Ptr = 96 | 0x30,
        pub get_folder: crate::Ptr = 104 | 0x34,
        pub get_current_selection: crate::Ptr = 112 | 0x38,
        pub set_file_name: crate::Ptr = 120 | 0x3c,
        pub get_file_name: crate::Ptr = 128 | 0x40,
        pub set_title: crate::Ptr = 136 | 0x44,
        pub set_ok_button_label: crate::Ptr = 144 | 0x48,
        pub set_file_name_label: crate::Ptr = 152 | 0x4c,
        pub get_result: crate::Ptr = 160 | 0x50,
        pub add_place: crate::Ptr = 168 | 0x54,
        pub set_default_extension: crate::Ptr = 176 | 0x58,
        pub close: crate::Ptr = 184 | 0x5c,
        pub set_client_guid: crate::Ptr = 192 | 0x60,
        pub clear_client_data: crate::Ptr = 200 | 0x64,
        pub set_filter: crate::Ptr = 208 | 0x68,
        pub get_results: crate::Ptr = 216 | 0x6c,
        pub get_selected_items: crate::Ptr = 224 | 0x70,
    }
}

crate::abi_struct! {
    #[layout(size = 256, x86 = 0x80, no_padding, plain)]
    /// `IFileSaveDialogVtbl`: `IModalWindow::Show`, `IFileDialog`'s methods,
    /// then `IFileSaveDialog`'s five. comdlg32 builds it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IFileSaveDialogVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub show: crate::Ptr = 24 | 0xc,
        pub set_file_types: crate::Ptr = 32 | 0x10,
        pub set_file_type_index: crate::Ptr = 40 | 0x14,
        pub get_file_type_index: crate::Ptr = 48 | 0x18,
        pub advise: crate::Ptr = 56 | 0x1c,
        pub unadvise: crate::Ptr = 64 | 0x20,
        pub set_options: crate::Ptr = 72 | 0x24,
        pub get_options: crate::Ptr = 80 | 0x28,
        pub set_default_folder: crate::Ptr = 88 | 0x2c,
        pub set_folder: crate::Ptr = 96 | 0x30,
        pub get_folder: crate::Ptr = 104 | 0x34,
        pub get_current_selection: crate::Ptr = 112 | 0x38,
        pub set_file_name: crate::Ptr = 120 | 0x3c,
        pub get_file_name: crate::Ptr = 128 | 0x40,
        pub set_title: crate::Ptr = 136 | 0x44,
        pub set_ok_button_label: crate::Ptr = 144 | 0x48,
        pub set_file_name_label: crate::Ptr = 152 | 0x4c,
        pub get_result: crate::Ptr = 160 | 0x50,
        pub add_place: crate::Ptr = 168 | 0x54,
        pub set_default_extension: crate::Ptr = 176 | 0x58,
        pub close: crate::Ptr = 184 | 0x5c,
        pub set_client_guid: crate::Ptr = 192 | 0x60,
        pub clear_client_data: crate::Ptr = 200 | 0x64,
        pub set_filter: crate::Ptr = 208 | 0x68,
        pub set_save_as_item: crate::Ptr = 216 | 0x6c,
        pub set_properties: crate::Ptr = 224 | 0x70,
        pub set_collected_properties: crate::Ptr = 232 | 0x74,
        pub get_properties: crate::Ptr = 240 | 0x78,
        pub apply_properties: crate::Ptr = 248 | 0x7c,
    }
}

crate::abi_struct! {
    #[layout(size = 240, x86 = 0x78, no_padding, plain)]
    /// `IFileDialogCustomizeVtbl`. comdlg32 builds it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IFileDialogCustomizeVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub enable_open_drop_down: crate::Ptr = 24 | 0xc,
        pub add_menu: crate::Ptr = 32 | 0x10,
        pub add_push_button: crate::Ptr = 40 | 0x14,
        pub add_combo_box: crate::Ptr = 48 | 0x18,
        pub add_radio_button_list: crate::Ptr = 56 | 0x1c,
        pub add_check_button: crate::Ptr = 64 | 0x20,
        pub add_edit_box: crate::Ptr = 72 | 0x24,
        pub add_separator: crate::Ptr = 80 | 0x28,
        pub add_text: crate::Ptr = 88 | 0x2c,
        pub set_control_label: crate::Ptr = 96 | 0x30,
        pub get_control_state: crate::Ptr = 104 | 0x34,
        pub set_control_state: crate::Ptr = 112 | 0x38,
        pub get_edit_box_text: crate::Ptr = 120 | 0x3c,
        pub set_edit_box_text: crate::Ptr = 128 | 0x40,
        pub get_check_button_state: crate::Ptr = 136 | 0x44,
        pub set_check_button_state: crate::Ptr = 144 | 0x48,
        pub add_control_item: crate::Ptr = 152 | 0x4c,
        pub remove_control_item: crate::Ptr = 160 | 0x50,
        pub remove_all_control_items: crate::Ptr = 168 | 0x54,
        pub get_control_item_state: crate::Ptr = 176 | 0x58,
        pub set_control_item_state: crate::Ptr = 184 | 0x5c,
        pub get_selected_control_item: crate::Ptr = 192 | 0x60,
        pub set_selected_control_item: crate::Ptr = 200 | 0x64,
        pub start_visual_group: crate::Ptr = 208 | 0x68,
        pub end_visual_group: crate::Ptr = 216 | 0x6c,
        pub make_prominent: crate::Ptr = 224 | 0x70,
        pub set_control_item_text: crate::Ptr = 232 | 0x74,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x28, no_padding, plain)]
    /// `IFileDialogEventsVtbl`: a program's event sink, which comdlg32 calls.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IFileDialogEventsVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub on_file_ok: crate::Ptr = 24 | 0xc,
        pub on_folder_changing: crate::Ptr = 32 | 0x10,
        pub on_folder_change: crate::Ptr = 40 | 0x14,
        pub on_selection_change: crate::Ptr = 48 | 0x18,
        pub on_share_violation: crate::Ptr = 56 | 0x1c,
        pub on_type_change: crate::Ptr = 64 | 0x20,
        pub on_overwrite: crate::Ptr = 72 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x1c, no_padding, plain)]
    /// `IFileDialogControlEventsVtbl`: a program's control-event sink.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IFileDialogControlEventsVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub on_item_selected: crate::Ptr = 24 | 0xc,
        pub on_button_clicked: crate::Ptr = 32 | 0x10,
        pub on_check_button_toggled: crate::Ptr = 40 | 0x14,
        pub on_control_activating: crate::Ptr = 48 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, no_padding, plain)]
    /// `IOleWindowVtbl` (`oleidl.h`). comdlg32 builds it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IOleWindowVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub get_window: crate::Ptr = 24 | 0xc,
        pub context_sensitive_help: crate::Ptr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 80, x86 = 0x28, no_padding, plain)]
    /// `IShellItemArrayVtbl`. comdlg32 builds it for `GetResults`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IShellItemArrayVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub bind_to_handler: crate::Ptr = 24 | 0xc,
        pub get_property_store: crate::Ptr = 32 | 0x10,
        pub get_property_description_list: crate::Ptr = 40 | 0x14,
        pub get_attributes: crate::Ptr = 48 | 0x18,
        pub get_count: crate::Ptr = 56 | 0x1c,
        pub get_item_at: crate::Ptr = 64 | 0x20,
        pub enum_items: crate::Ptr = 72 | 0x24,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 0x1c, no_padding, plain)]
    /// `IEnumShellItemsVtbl`. comdlg32 builds it for `EnumItems`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IEnumShellItemsVtbl {
        pub unknown: IUnknownVtbl = 0 | 0x0,
        pub next: crate::Ptr = 24 | 0xc,
        pub skip: crate::Ptr = 32 | 0x10,
        pub reset: crate::Ptr = 40 | 0x14,
        pub clone: crate::Ptr = 48 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 0x20, no_padding, plain)]
    /// `BROWSEINFOW` (and `BROWSEINFOA`, `shlobj_core.h`): SHBrowseForFolder.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BrowseInfoW {
        pub owner: crate::SPtr = 0 | 0x0,
        pub root: crate::Ptr = 8 | 0x4,
        pub display_name: crate::Ptr = 16 | 0x8,
        pub title: crate::Ptr = 24 | 0xC,
        pub flags: u32 = 32 | 0x10,
        pub _pad0: [u8; crate::pick(4, 0)] = 36 | 0x14,
        pub callback: crate::Ptr = 40 | 0x14,
        pub param: crate::SPtr = 48 | 0x18,
        pub image: i32 = 56 | 0x1C,
        pub _pad1: [u8; crate::pick(4, 0)] = 60 | 0x20,
    }
}
