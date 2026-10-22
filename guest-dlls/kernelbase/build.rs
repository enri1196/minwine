fn main() {
    guest_build::configure(guest_build::Dll { image_base: 0x7ff8_0100_0000, imports: &["ntdll"] });
}
