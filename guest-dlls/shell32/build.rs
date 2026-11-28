fn main() {
    guest_build::configure(guest_build::Dll {
        image_base: 0x3ff8_0e00_0000,
        imports: &["ntdll", "kernelbase", "combase", "user32"],
    });
}
