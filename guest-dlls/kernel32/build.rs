fn main() {
    guest_build::configure(guest_build::Dll { image_base: 0x3ff8_0200_0000, imports: &["ntdll", "kernelbase"] });
    // Each `Name = k32_Name` line of exports.def: an entry of kernel32's own
    // that jumps through its import of `Name` (D860).
    guest_build::import_entries("k32_");
}
