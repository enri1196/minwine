fn main() {
    guest_build::configure(guest_build::Dll {
        image_base: 0x3ff8_2900_0000,
        imports: &["ntdll", "kernelbase", "user32", "gdi32", "combase", "shell32", "winspool"],
    });
}
