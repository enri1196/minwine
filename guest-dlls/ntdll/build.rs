fn main() {
    guest_build::configure(guest_build::Dll { image_base: 0x3ff8_0000_0000, imports: &[] });
    // D973: the Windows version as ntdll's file version, which the PS PC
    // SDK's preloader reads.
    guest_build::windows_version("ntdll.dll", "NT Layer DLL");
}
