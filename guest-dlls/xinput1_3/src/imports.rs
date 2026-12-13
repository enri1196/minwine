//! Functions imported from our xinput1_4.dll, through the import library
//! guest-build generates from its `exports.def` (ordinal 100 by ordinal,
//! as xinput1_4 exports it without a name). The DLL's entries jump through
//! these imports' slots; the wrappers are not called.

guest_common::imports! { "minwine_xinput1_4", raw_xinput1_4;
    fn XInputGetState(index: u32, state: u64) -> u32;
    fn XInputSetState(index: u32, vibration: u64) -> u32;
    fn XInputGetCapabilities(index: u32, flags: u32, caps: u64) -> u32;
    fn XInputEnable(enable: u32) -> ();
    fn XInputGetBatteryInformation(index: u32, device: u8, out: u64) -> u32;
    fn XInputGetKeystroke(index: u32, reserved: u32, out: u64) -> u32;
    fn XInputGetStateEx(index: u32, state: u64) -> u32;
}
