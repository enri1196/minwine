fn main() {
    // D902: no exports and no imports; it left the absent DLLs (D735, D852)
    // for its version resource.
    guest_build::configure(guest_build::Dll { image_base: 0x3ff8_4500_0000, imports: &[] });
    // A DLL that exports nothing gets every global symbol auto-exported by
    // the MinGW linker; this one exports nothing (its exports.def).
    if std::env::var("TARGET").is_ok_and(|t| t.contains("windows")) {
        println!("cargo:rustc-cdylib-link-arg=-Wl,--exclude-all-symbols");
    }
    // D855: the Visual C++ redistributable's version.
    guest_build::vc_runtime_version("msvcp140_2.dll", "minwine C++ special math library");
}
