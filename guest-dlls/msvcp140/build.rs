fn main() {
    // D166, D169: msvcp140 imports ntdll (critical sections, SRW locks, the
    // thread wait and query), ucrtbase (the heap and stdio functions) and
    // vcruntime140 (`_CxxThrowException` and the exception message
    // helpers); since D906 also kernelbase (`FormatMessageA` for
    // `system_category`, the NLS calls of `_Strcoll` and `_Strxfrm`).
    guest_build::configure(guest_build::Dll {
        image_base: 0x3ff8_0700_0000,
        imports: &["ntdll", "ucrtbase", "vcruntime140", "kernelbase"],
    });
    // D855: the Visual C++ redistributable's version.
    guest_build::vc_runtime_version("msvcp140.dll", "minwine C++ standard library");
}
