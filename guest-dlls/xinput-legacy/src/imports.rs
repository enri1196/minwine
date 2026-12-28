//! Functions imported from our xinput1_4.dll, through the import library
//! guest-build generates from its `exports.def` (each DLL that links this
//! crate lists xinput1_4 in its `build.rs`). On a host `cargo check` there
//! is nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_xinput1_4", raw_xinput1_4;
    fn XInputGetState(index: u32, state: (guest_common::ptr::GuestPtr<nt_types::abi::XInputState>)) -> u32;
}
