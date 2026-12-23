//! The raw input structures (D688 rule 5; the step 7 audit's §H unit 5):
//! `winuser.h`, on x64. nt-layer's `rawinput` builds the records and the
//! device information; the runtime's `rawinput` reads the program's
//! `RAWINPUTDEVICE` arrays and writes the registrations, the device list,
//! the records and the information into the program's buffers.
//!
//! Each size and offset is a literal from the SDK header, cross-checked
//! against the offsets nt-layer's `rawinput` and the runtime's wrote by
//! hand before (named at each struct). Holes are named fields (`_pad*`),
//! zero, as the zeroed buffers they replace held.

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x10, no_padding, plain)]
    /// `RAWINPUTHEADER` (`winuser.h`). Before: nt-layer `rawinput.rs`
    /// `HEADER_SIZE` (24) and `Record::bytes`' `b[0..24]`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RawInputHeader {
        /// `dwType` (`RIM_TYPE*`).
        pub ty: u32 = 0 | 0x0,
        /// `dwSize`: the whole `RAWINPUT`'s.
        pub size: u32 = 4 | 0x4,
        /// `hDevice`.
        pub device: crate::SPtr = 8 | 0x8,
        /// `wParam`: WM_INPUT's.
        pub w_param: crate::Ptr = 16 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `RAWMOUSE` (`winuser.h`): its union is the `usButtonFlags` and
    /// `usButtonData` pair (`ulButtons` is the two as one `ULONG`). Before:
    /// nt-layer `rawinput.rs` `Record::bytes`' `b[24..48]`, after the
    /// header.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RawMouse {
        /// `usFlags` (`MOUSE_*`).
        pub flags: u16 = 0,
        /// The hole before the union.
        pub _pad0: u16 = 2,
        /// `usButtonFlags` (`RI_MOUSE_*`).
        pub button_flags: u16 = 4,
        /// `usButtonData`: the wheel's delta.
        pub button_data: u16 = 6,
        /// `ulRawButtons`.
        pub raw_buttons: u32 = 8,
        /// `lLastX`.
        pub last_x: i32 = 12,
        /// `lLastY`.
        pub last_y: i32 = 16,
        /// `ulExtraInformation`.
        pub extra_information: u32 = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `RAWKEYBOARD` (`winuser.h`). Before: nt-layer `rawinput.rs`
    /// `Record::bytes`' `b[24..40]`, after the header.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RawKeyboard {
        /// `MakeCode`.
        pub make_code: u16 = 0,
        /// `Flags` (`RI_KEY_*`).
        pub flags: u16 = 2,
        /// `Reserved`.
        pub reserved: u16 = 4,
        /// `VKey`.
        pub vkey: u16 = 6,
        /// `Message`.
        pub message: u32 = 8,
        /// `ExtraInformation`.
        pub extra_information: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `RID_DEVICE_INFO` (`winuser.h`): the size, the type and the union of
    /// [`RidDeviceInfoMouse`], [`RidDeviceInfoKeyboard`] and
    /// `RID_DEVICE_INFO_HID`, as its bytes (each arm writes itself into
    /// them; the rest of the union stays zero). Before: nt-layer
    /// `rawinput.rs` `INFO_SIZE` (32) and `Kind::info`'s eight words.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RidDeviceInfo {
        /// `cbSize`.
        pub size: u32 = 0,
        /// `dwType` (`RIM_TYPE*`): which arm the union holds.
        pub ty: u32 = 4,
        /// The union.
        pub device: [u8; 24] = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `RID_DEVICE_INFO_MOUSE` (`winuser.h`). Before: `Kind::info`'s
    /// mouse words 2 to 5.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RidDeviceInfoMouse {
        /// `dwId`.
        pub id: u32 = 0,
        /// `dwNumberOfButtons`.
        pub number_of_buttons: u32 = 4,
        /// `dwSampleRate`.
        pub sample_rate: u32 = 8,
        /// `fHasHorizontalWheel`.
        pub has_horizontal_wheel: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `RID_DEVICE_INFO_KEYBOARD` (`winuser.h`). Before: `Kind::info`'s
    /// keyboard words 2 to 7.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RidDeviceInfoKeyboard {
        /// `dwType`.
        pub ty: u32 = 0,
        /// `dwSubType`.
        pub sub_type: u32 = 4,
        /// `dwKeyboardMode`.
        pub keyboard_mode: u32 = 8,
        /// `dwNumberOfFunctionKeys`.
        pub number_of_function_keys: u32 = 12,
        /// `dwNumberOfIndicators`.
        pub number_of_indicators: u32 = 16,
        /// `dwNumberOfKeysTotal`.
        pub number_of_keys_total: u32 = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0xC, no_padding, plain)]
    /// `RAWINPUTDEVICE` (`winuser.h`). Before: nt-layer `rawinput.rs`
    /// `DEVICE_SIZE` (16); the runtime's `raw_register` (`e[0..16]`) and
    /// `raw_registered` (fields in order).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RawInputDevice {
        /// `usUsagePage`.
        pub usage_page: u16 = 0 | 0x0,
        /// `usUsage`.
        pub usage: u16 = 2 | 0x2,
        /// `dwFlags` (`RIDEV_*`).
        pub flags: u32 = 4 | 0x4,
        /// `hwndTarget`.
        pub hwnd_target: crate::SPtr = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `RAWINPUTDEVICELIST` (`winuser.h`). Before: nt-layer `rawinput.rs`
    /// `LIST_SIZE` (16); the runtime's `raw_devices` (`b[16 * i..]`, the
    /// tail zero).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RawInputDeviceList {
        /// `hDevice`.
        pub device: crate::SPtr = 0 | 0x0,
        /// `dwType` (`RIM_TYPE*`).
        pub ty: u32 = 8 | 0x4,
        /// The tail padding.
        pub _pad0: [u8; crate::pick(4, 0)] = 12 | 0x8,
    }
}
