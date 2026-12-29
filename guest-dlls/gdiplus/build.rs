fn main() {
    guest_build::configure(guest_build::Dll {
        image_base: 0x3ff8_2600_0000,
        imports: &["ntdll", "kernelbase", "gdi32", "user32"],
    });
}
