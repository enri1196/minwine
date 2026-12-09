//! The common dialogs' structures (`commdlg.h`) and the file dialog's COM
//! vtables (`shobjidl.h`) that comdlg32.dll reads, writes and builds (D753).
//! Layouts from the SDK headers with clang's `offsetof` on x64
//! (`docs/m9-evidence/task46-comdlg32/layout-records.txt`); the A
//! structures have the same layouts, their strings being bytes.

use super::{IUnknownVtbl, NmHdr};

crate::abi_struct! {
    #[layout(size = 152, no_padding, plain)]
    /// `OPENFILENAMEW` (and `OPENFILENAMEA`): GetOpenFileName and
    /// GetSaveFileName. `OPENFILENAME_SIZE_VERSION_400` is the first 136 bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct OpenFileNameW {
        pub struct_size: u32 = 0,
        pub _pad0: u32 = 4,
        pub owner: u64 = 8,
        pub instance: u64 = 16,
        pub filter: u64 = 24,
        pub custom_filter: u64 = 32,
        pub max_cust_filter: u32 = 40,
        pub filter_index: u32 = 44,
        pub file: u64 = 48,
        pub max_file: u32 = 56,
        pub _pad1: u32 = 60,
        pub file_title: u64 = 64,
        pub max_file_title: u32 = 72,
        pub _pad2: u32 = 76,
        pub initial_dir: u64 = 80,
        pub title: u64 = 88,
        pub flags: u32 = 96,
        pub file_offset: u16 = 100,
        pub file_extension: u16 = 102,
        pub def_ext: u64 = 104,
        pub cust_data: u64 = 112,
        pub hook: u64 = 120,
        pub template_name: u64 = 128,
        pub reserved_ptr: u64 = 136,
        pub reserved: u32 = 144,
        pub flags_ex: u32 = 148,
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// `OFNOTIFYW` (and `OFNOTIFYA`): an Explorer-style hook's `WM_NOTIFY`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct OfNotifyW {
        pub hdr: NmHdr = 0,
        pub ofn: u64 = 24,
        pub file: u64 = 32,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `COMDLG_FILTERSPEC` (`shtypes.h`): one type of
    /// `IFileDialog::SetFileTypes`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ComdlgFilterSpec {
        pub name: u64 = 0,
        pub spec: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 72, no_padding, plain)]
    /// `CHOOSECOLORW` (and `CHOOSECOLORA`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ChooseColorW {
        pub struct_size: u32 = 0,
        pub _pad0: u32 = 4,
        pub owner: u64 = 8,
        pub instance: u64 = 16,
        pub rgb_result: u32 = 24,
        pub _pad1: u32 = 28,
        pub cust_colors: u64 = 32,
        pub flags: u32 = 40,
        pub _pad2: u32 = 44,
        pub cust_data: u64 = 48,
        pub hook: u64 = 56,
        pub template_name: u64 = 64,
    }
}

crate::abi_struct! {
    #[layout(size = 104, no_padding, plain)]
    /// `CHOOSEFONTW` (and `CHOOSEFONTA`, whose `lpLogFont` is a `LOGFONTA`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ChooseFontW {
        pub struct_size: u32 = 0,
        pub _pad0: u32 = 4,
        pub owner: u64 = 8,
        pub dc: u64 = 16,
        pub log_font: u64 = 24,
        pub point_size: i32 = 32,
        pub flags: u32 = 36,
        pub rgb_colors: u32 = 40,
        pub _pad1: u32 = 44,
        pub cust_data: u64 = 48,
        pub hook: u64 = 56,
        pub template_name: u64 = 64,
        pub instance: u64 = 72,
        pub style: u64 = 80,
        pub font_type: u16 = 88,
        pub _pad2: u16 = 90,
        pub size_min: i32 = 92,
        pub size_max: i32 = 96,
        pub _pad3: u32 = 100,
    }
}

crate::abi_struct! {
    #[layout(size = 120, no_padding, plain)]
    /// `PRINTDLGW` (and `PRINTDLGA`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PrintDlgW {
        pub struct_size: u32 = 0,
        pub _pad0: u32 = 4,
        pub owner: u64 = 8,
        pub dev_mode: u64 = 16,
        pub dev_names: u64 = 24,
        pub dc: u64 = 32,
        pub flags: u32 = 40,
        pub from_page: u16 = 44,
        pub to_page: u16 = 46,
        pub min_page: u16 = 48,
        pub max_page: u16 = 50,
        pub copies: u16 = 52,
        pub _pad1: u16 = 54,
        pub instance: u64 = 56,
        pub cust_data: u64 = 64,
        pub print_hook: u64 = 72,
        pub setup_hook: u64 = 80,
        pub print_template_name: u64 = 88,
        pub setup_template_name: u64 = 96,
        pub print_template: u64 = 104,
        pub setup_template: u64 = 112,
    }
}

crate::abi_struct! {
    #[layout(size = 136, no_padding, plain)]
    /// `PRINTDLGEXW`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PrintDlgExW {
        pub struct_size: u32 = 0,
        pub _pad0: u32 = 4,
        pub owner: u64 = 8,
        pub dev_mode: u64 = 16,
        pub dev_names: u64 = 24,
        pub dc: u64 = 32,
        pub flags: u32 = 40,
        pub flags2: u32 = 44,
        pub exclusion_flags: u32 = 48,
        pub page_ranges: u32 = 52,
        pub max_page_ranges: u32 = 56,
        pub _pad1: u32 = 60,
        pub page_range_list: u64 = 64,
        pub min_page: u32 = 72,
        pub max_page: u32 = 76,
        pub copies: u32 = 80,
        pub _pad2: u32 = 84,
        pub instance: u64 = 88,
        pub print_template_name: u64 = 96,
        pub callback: u64 = 104,
        pub property_pages: u32 = 112,
        pub _pad3: u32 = 116,
        pub property_page_list: u64 = 120,
        pub start_page: u32 = 128,
        pub result_action: u32 = 132,
    }
}

crate::abi_struct! {
    #[layout(size = 232, no_padding, plain)]
    /// `IFileOpenDialogVtbl`: `IModalWindow::Show`, `IFileDialog`'s methods,
    /// then `GetResults` and `GetSelectedItems`. comdlg32 builds it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IFileOpenDialogVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub show: u64 = 24,
        pub set_file_types: u64 = 32,
        pub set_file_type_index: u64 = 40,
        pub get_file_type_index: u64 = 48,
        pub advise: u64 = 56,
        pub unadvise: u64 = 64,
        pub set_options: u64 = 72,
        pub get_options: u64 = 80,
        pub set_default_folder: u64 = 88,
        pub set_folder: u64 = 96,
        pub get_folder: u64 = 104,
        pub get_current_selection: u64 = 112,
        pub set_file_name: u64 = 120,
        pub get_file_name: u64 = 128,
        pub set_title: u64 = 136,
        pub set_ok_button_label: u64 = 144,
        pub set_file_name_label: u64 = 152,
        pub get_result: u64 = 160,
        pub add_place: u64 = 168,
        pub set_default_extension: u64 = 176,
        pub close: u64 = 184,
        pub set_client_guid: u64 = 192,
        pub clear_client_data: u64 = 200,
        pub set_filter: u64 = 208,
        pub get_results: u64 = 216,
        pub get_selected_items: u64 = 224,
    }
}

crate::abi_struct! {
    #[layout(size = 256, no_padding, plain)]
    /// `IFileSaveDialogVtbl`: `IModalWindow::Show`, `IFileDialog`'s methods,
    /// then `IFileSaveDialog`'s five. comdlg32 builds it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IFileSaveDialogVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub show: u64 = 24,
        pub set_file_types: u64 = 32,
        pub set_file_type_index: u64 = 40,
        pub get_file_type_index: u64 = 48,
        pub advise: u64 = 56,
        pub unadvise: u64 = 64,
        pub set_options: u64 = 72,
        pub get_options: u64 = 80,
        pub set_default_folder: u64 = 88,
        pub set_folder: u64 = 96,
        pub get_folder: u64 = 104,
        pub get_current_selection: u64 = 112,
        pub set_file_name: u64 = 120,
        pub get_file_name: u64 = 128,
        pub set_title: u64 = 136,
        pub set_ok_button_label: u64 = 144,
        pub set_file_name_label: u64 = 152,
        pub get_result: u64 = 160,
        pub add_place: u64 = 168,
        pub set_default_extension: u64 = 176,
        pub close: u64 = 184,
        pub set_client_guid: u64 = 192,
        pub clear_client_data: u64 = 200,
        pub set_filter: u64 = 208,
        pub set_save_as_item: u64 = 216,
        pub set_properties: u64 = 224,
        pub set_collected_properties: u64 = 232,
        pub get_properties: u64 = 240,
        pub apply_properties: u64 = 248,
    }
}

crate::abi_struct! {
    #[layout(size = 240, no_padding, plain)]
    /// `IFileDialogCustomizeVtbl`. comdlg32 builds it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IFileDialogCustomizeVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub enable_open_drop_down: u64 = 24,
        pub add_menu: u64 = 32,
        pub add_push_button: u64 = 40,
        pub add_combo_box: u64 = 48,
        pub add_radio_button_list: u64 = 56,
        pub add_check_button: u64 = 64,
        pub add_edit_box: u64 = 72,
        pub add_separator: u64 = 80,
        pub add_text: u64 = 88,
        pub set_control_label: u64 = 96,
        pub get_control_state: u64 = 104,
        pub set_control_state: u64 = 112,
        pub get_edit_box_text: u64 = 120,
        pub set_edit_box_text: u64 = 128,
        pub get_check_button_state: u64 = 136,
        pub set_check_button_state: u64 = 144,
        pub add_control_item: u64 = 152,
        pub remove_control_item: u64 = 160,
        pub remove_all_control_items: u64 = 168,
        pub get_control_item_state: u64 = 176,
        pub set_control_item_state: u64 = 184,
        pub get_selected_control_item: u64 = 192,
        pub set_selected_control_item: u64 = 200,
        pub start_visual_group: u64 = 208,
        pub end_visual_group: u64 = 216,
        pub make_prominent: u64 = 224,
        pub set_control_item_text: u64 = 232,
    }
}

crate::abi_struct! {
    #[layout(size = 80, no_padding, plain)]
    /// `IFileDialogEventsVtbl`: a program's event sink, which comdlg32 calls.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IFileDialogEventsVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub on_file_ok: u64 = 24,
        pub on_folder_changing: u64 = 32,
        pub on_folder_change: u64 = 40,
        pub on_selection_change: u64 = 48,
        pub on_share_violation: u64 = 56,
        pub on_type_change: u64 = 64,
        pub on_overwrite: u64 = 72,
    }
}

crate::abi_struct! {
    #[layout(size = 56, no_padding, plain)]
    /// `IFileDialogControlEventsVtbl`: a program's control-event sink.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IFileDialogControlEventsVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub on_item_selected: u64 = 24,
        pub on_button_clicked: u64 = 32,
        pub on_check_button_toggled: u64 = 40,
        pub on_control_activating: u64 = 48,
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// `IOleWindowVtbl` (`oleidl.h`). comdlg32 builds it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IOleWindowVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub get_window: u64 = 24,
        pub context_sensitive_help: u64 = 32,
    }
}

crate::abi_struct! {
    #[layout(size = 80, no_padding, plain)]
    /// `IShellItemArrayVtbl`. comdlg32 builds it for `GetResults`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IShellItemArrayVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub bind_to_handler: u64 = 24,
        pub get_property_store: u64 = 32,
        pub get_property_description_list: u64 = 40,
        pub get_attributes: u64 = 48,
        pub get_count: u64 = 56,
        pub get_item_at: u64 = 64,
        pub enum_items: u64 = 72,
    }
}

crate::abi_struct! {
    #[layout(size = 56, no_padding, plain)]
    /// `IEnumShellItemsVtbl`. comdlg32 builds it for `EnumItems`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IEnumShellItemsVtbl {
        pub unknown: IUnknownVtbl = 0,
        pub next: u64 = 24,
        pub skip: u64 = 32,
        pub reset: u64 = 40,
        pub clone: u64 = 48,
    }
}
