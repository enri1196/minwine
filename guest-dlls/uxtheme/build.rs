fn main() {
    guest_build::configure(guest_build::Dll { image_base: 0x3ff8_1300_0000, imports: &["ntdll", "user32", "gdi32"] });
}
