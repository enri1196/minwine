fn main() {
    // D166: vcruntime140_1 imports ntdll (`RtlUnwindEx`, `RtlPcToFileHeader`)
    // and vcruntime140's public exports only (`__current_exception`,
    // `__std_terminate`); ucrtbase's `abort` (D1462).
    guest_build::configure(guest_build::Dll {
        image_base: 0x3ff8_0600_0000,
        imports: &["ntdll", "vcruntime140", "ucrtbase"],
    });
    // D855: the Visual C++ redistributable's version.
    guest_build::vc_runtime_version("vcruntime140_1.dll", "minwine C++ runtime");
}
