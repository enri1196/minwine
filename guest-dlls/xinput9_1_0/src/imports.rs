//! Functions imported from our xinput1_4.dll, through the import library
//! guest-build generates from its `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_xinput1_4", raw_xinput1_4;
    fn XInputGetState(index: u32, state: u64) -> u32;
    fn XInputGetCapabilities(index: u32, flags: u32, caps: u64) -> u32;
    fn XInputSetState(index: u32, vibration: u64) -> u32;
}
