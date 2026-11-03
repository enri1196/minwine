fn main() {
    // D103: vcruntime140 may import ntdll and ucrtbase only. The Task 12
    // subset (D164) needs neither: its mem functions are guest-common's and
    // `__C_specific_handler` is an export forwarder, not an import.
    guest_build::configure(guest_build::Dll { image_base: 0x3ff8_0400_0000, imports: &[] });
}
