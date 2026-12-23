fn main() {
    guest_build::configure(guest_build::Dll { image_base: 0x3ff8_4b00_0000, imports: &["shell32"] });
    // Each `Name = sf_Name` line of exports.def: an entry of shfolder's own
    // that jumps through its import of shell32's `Name` (D860, D1118).
    guest_build::import_entries("sf_");
}
