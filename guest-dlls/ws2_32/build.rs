fn main() {
    guest_build::configure(guest_build::Dll { image_base: 0x3ff8_2500_0000, imports: &["ntdll", "kernelbase"] });
}
