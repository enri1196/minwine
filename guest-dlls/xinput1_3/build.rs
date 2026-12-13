fn main() {
    guest_build::configure(guest_build::Dll { image_base: 0x3ff8_3c00_0000, imports: &["xinput1_4"] });
}
