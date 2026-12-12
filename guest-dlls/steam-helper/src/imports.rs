//! Functions imported from our kernelbase.dll, through the import library
//! guest-build generates from its `exports.def`. steam.exe imports nothing
//! else.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetCommandLineW() -> u64;
    fn GetCurrentProcessId() -> u32;
    fn GetLastError() -> u32;
    fn CreateProcessW(
        application: u64,
        command_line: u64,
        process_attributes: u64,
        thread_attributes: u64,
        inherit_handles: u32,
        creation_flags: u32,
        environment: u64,
        current_directory: u64,
        startup_info: u64,
        process_information: u64,
    ) -> u32;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn GetExitCodeProcess(process: u64, exit_code: u64) -> u32;
    fn CloseHandle(handle: u64) -> u32;
    fn ExitProcess(exit_code: u32) -> ();
    fn RegCreateKeyExW(
        hkey: u64,
        sub_key: u64,
        reserved: u32,
        class: u64,
        options: u32,
        sam: u32,
        security_attributes: u64,
        result: u64,
        disposition: u64,
    ) -> u32;
    fn RegSetValueExW(hkey: u64, name: u64, reserved: u32, kind: u32, data: u64, size: u32) -> u32;
    fn RegCloseKey(hkey: u64) -> u32;
}
