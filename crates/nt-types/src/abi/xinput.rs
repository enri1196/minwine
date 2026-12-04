//! The XInput structures (D688 rule 5; the step 7 audit's §F unit 3 and §H
//! unit 5): `xinput.h`, on x64, with no `#pragma pack`, and ordinal 108's
//! `XINPUT_CAPABILITIES_EX`, which the Windows SDK does not declare.
//! nt-layer's `gamepad` writes them into xinput1_4's buffers and reads the
//! vibration where the program's pointer points; xinput1_4 sizes its
//! buffers from them.
//!
//! Each size and offset is a literal from the header, cross-checked against
//! the offsets nt-layer's `gamepad` wrote by hand before (named at each
//! struct). None has a hole.

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `XINPUT_GAMEPAD` (`xinput.h`). Before: nt-layer `gamepad.rs`
    /// `Gamepad::bytes` (buttons 0, triggers 2 and 3, sticks 4 to 10).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct XInputGamepad {
        /// `wButtons`.
        pub buttons: u16 = 0,
        /// `bLeftTrigger`.
        pub left_trigger: u8 = 2,
        /// `bRightTrigger`.
        pub right_trigger: u8 = 3,
        /// `sThumbLX`.
        pub thumb_lx: i16 = 4,
        /// `sThumbLY`.
        pub thumb_ly: i16 = 6,
        /// `sThumbRX`.
        pub thumb_rx: i16 = 8,
        /// `sThumbRY`.
        pub thumb_ry: i16 = 10,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `XINPUT_STATE` (`xinput.h`). Before: nt-layer `gamepad.rs`
    /// `get_state`'s `b[0..4]` and `b[4..]`; xinput1_4 `get_state`'s
    /// `[0u8; 16]`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct XInputState {
        /// `dwPacketNumber`.
        pub packet_number: u32 = 0,
        /// `Gamepad`.
        pub gamepad: XInputGamepad = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 4, no_padding, plain)]
    /// `XINPUT_VIBRATION` (`xinput.h`). Before: nt-layer `gamepad.rs`
    /// `set_state`'s `read_vec(vibration, 4)`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct XInputVibration {
        /// `wLeftMotorSpeed`.
        pub left_motor_speed: u16 = 0,
        /// `wRightMotorSpeed`.
        pub right_motor_speed: u16 = 2,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// `XINPUT_CAPABILITIES` (`xinput.h`). Before: nt-layer `gamepad.rs`
    /// `capabilities`' `b[0..20]`; xinput1_4 `XInputGetCapabilities`'
    /// `[0u8; 20]`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct XInputCapabilities {
        /// `Type` (`XINPUT_DEVTYPE_*`).
        pub ty: u8 = 0,
        /// `SubType` (`XINPUT_DEVSUBTYPE_*`).
        pub sub_type: u8 = 1,
        /// `Flags` (`XINPUT_CAPS_*`).
        pub flags: u16 = 2,
        /// `Gamepad`: each control's resolution.
        pub gamepad: XInputGamepad = 4,
        /// `Vibration`: each motor's resolution.
        pub vibration: XInputVibration = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `XINPUT_CAPABILITIES_EX`, ordinal 108's (`XInputGetCapabilitiesEx`).
    /// No Windows SDK header declares it: its layout is today's (nt-layer
    /// `gamepad.rs` `capabilities`' `b[20..26]` and the zero tail to 32;
    /// xinput1_4's `[0u8; 32]`), as D453 records it from SDL's
    /// `SDL_XINPUT_CAPABILITIES_EX`: the capabilities, the vendor id,
    /// product id and product version, and two reserved fields, zero.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct XInputCapabilitiesEx {
        pub capabilities: XInputCapabilities = 0,
        pub vendor_id: u16 = 20,
        pub product_id: u16 = 22,
        pub version_number: u16 = 24,
        /// Reserved: zero.
        pub _reserved0: u16 = 26,
        /// Reserved: zero.
        pub _reserved1: u32 = 28,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `XINPUT_KEYSTROKE` (`xinput.h`). Before: nt-layer `gamepad.rs`
    /// `Keystroke::bytes` (VirtualKey 0, Flags 4, UserIndex 6); xinput1_4
    /// `XInputGetKeystroke`'s `[0u8; 8]`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct XInputKeystroke {
        /// `VirtualKey` (`VK_PAD_*`).
        pub virtual_key: u16 = 0,
        /// `Unicode`: 0 for a pad.
        pub unicode: u16 = 2,
        /// `Flags` (`XINPUT_KEYSTROKE_*`).
        pub flags: u16 = 4,
        /// `UserIndex`.
        pub user_index: u8 = 6,
        /// `HidCode`: 0.
        pub hid_code: u8 = 7,
    }
}

crate::abi_struct! {
    #[layout(size = 2, no_padding, plain)]
    /// `XINPUT_BATTERY_INFORMATION` (`xinput.h`). Before: nt-layer
    /// `gamepad.rs` `battery_of`'s `[u8; 2]`; xinput1_4
    /// `XInputGetBatteryInformation`'s `[0u8; 2]`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct XInputBatteryInformation {
        /// `BatteryType` (`BATTERY_TYPE_*`).
        pub battery_type: u8 = 0,
        /// `BatteryLevel` (`BATTERY_LEVEL_*`).
        pub battery_level: u8 = 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::Plain;

    #[test]
    fn the_ex_capabilities_extend_the_twenty_bytes() {
        let caps = XInputCapabilitiesEx {
            capabilities: XInputCapabilities { ty: 1, sub_type: 1, flags: 2, ..Default::default() },
            vendor_id: 0x045E,
            product_id: 0x028E,
            version_number: 0x0114,
            ..Default::default()
        };
        let mut b = [0xCCu8; 33];
        caps.write_to(&mut b);
        assert_eq!(b[..4], [1, 1, 2, 0]);
        assert_eq!(b[20..33], [0x5E, 0x04, 0x8E, 0x02, 0x14, 0x01, 0, 0, 0, 0, 0, 0, 0xCC]);
    }
}
