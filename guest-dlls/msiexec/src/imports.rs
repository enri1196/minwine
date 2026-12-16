//! Functions imported from our kernelbase.dll and msi.dll, through the
//! import libraries guest-build generates from their `exports.def`.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetCommandLineW() -> u64;
    fn GetFileAttributesW(name: u64) -> u32;
    fn ExitProcess(exit_code: u32) -> ();
}

guest_common::imports! { "minwine_msi", raw_msi;
    fn MsiInstallProductW(package: u64, command_line: u64) -> u32;
    fn MsiConfigureProductExW(product: u64, level: i32, state: i32, command_line: u64) -> u32;
    fn MsiSetInternalUI(level: u32, window: u64) -> u32;
    fn MsiEnableLogW(mode: u32, path: u64, attributes: u32) -> u32;
}
