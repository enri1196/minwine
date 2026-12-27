fn main() {
    // D1029: each `ZwX = NtX` alias of exports.def gets a Windows-shaped
    // system call stub that jumps to the Rust function.
    guest_build::configure_with_syscall_stubs(guest_build::Dll { image_base: 0x3ff8_0000_0000, imports: &[] });
    // D973: the Windows version as ntdll's file version, which the PS PC
    // SDK's preloader reads.
    guest_build::windows_version("ntdll.dll", "NT Layer DLL");
    // D1406: `cargo xtask guest-dlls --fill-freed` sets it, for a test set
    // whose heap overwrites what is freed.
    println!("cargo:rerun-if-env-changed=MINWINE_FILL_FREED");
    println!("cargo:rustc-check-cfg=cfg(fill_freed)");
    if std::env::var_os("MINWINE_FILL_FREED").is_some() {
        println!("cargo:rustc-cfg=fill_freed");
    }
}
