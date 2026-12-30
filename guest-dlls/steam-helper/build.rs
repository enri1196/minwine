fn main() {
    guest_build::configure_exe(guest_build::Exe {
        image_base: 0x1_4000_0000,
        imports: &["kernel32", "kernelbase", "user32"],
    });
}
