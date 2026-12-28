//! Functions imported from our user32.dll: the primary display's GDI name,
//! which an adapter's `strDisplayName` carries (D848). On a host `cargo
//! check` there is nothing to link, so the wrappers are compiled to a
//! fail-fast there.

guest_common::imports! { "minwine_user32", raw_user32;
    fn EnumDisplayDevicesA(
        device: (guest_common::ptr::GuestPtr<u8>), index: u32, dd: (guest_common::ptr::GuestPtr<crate::ptr::DisplayDeviceA>),
        flags: u32,
    ) -> u32;
}
