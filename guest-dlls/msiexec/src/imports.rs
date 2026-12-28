//! Functions imported from our kernelbase.dll and msi.dll, through the
//! import libraries guest-build generates from their `exports.def`.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetCommandLineW() -> Ptr as wide;
    fn GetFileAttributesW(name: Ptr) -> u32;
    fn ExitProcess(exit_code: u32) -> ();
}

guest_common::imports! { "minwine_msi", raw_msi;
    fn MsiInstallProductW(package: Ptr, command_line: Ptr) -> u32;
    fn MsiConfigureProductExW(product: Ptr, level: i32, state: i32, command_line: Ptr) -> u32;
    fn minwine_custom_action(read: Ptr, write: Ptr) -> u32;
    fn MsiSetInternalUI(level: u32, window: SPtr) -> u32;
    fn MsiEnableLogW(mode: u32, path: Ptr, attributes: u32) -> u32;
}
