fn main() {
    guest_build::configure(guest_build::Dll {
        image_base: 0x3ff8_6700_0000,
        imports: &["ntdll", "kernelbase", "mfplat", "mfreadwrite"],
    });
}
