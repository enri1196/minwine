fn main() {
    guest_build::configure(guest_build::Dll {
        image_base: 0x3ff8_4e00_0000,
        imports: &["kernelbase", "user32", "riched20"],
    });
    // `RichEditANSIWndProc`: an entry of msftedit's own that jumps through
    // its import of riched20's (D860, D1144).
    guest_build::import_entries("re_");
}
