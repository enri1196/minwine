//! Functions imported from our kernel32.dll, kernelbase.dll and user32.dll, through
//! the import libraries guest-build generates from their `exports.def`.
//! steam.exe imports nothing else.

guest_common::imports! { "minwine_kernel32", raw_kernel32;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> SPtr as wide_s;
    fn Process32FirstW(snapshot: u64, entry: u64) -> u32;
    fn Process32NextW(snapshot: u64, entry: u64) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetCommandLineW() -> Ptr as wide;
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
    fn WaitForMultipleObjects(count: u32, handles: u64, all: u32, milliseconds: u32) -> u32;
    fn Sleep(milliseconds: u32) -> ();
    fn OpenProcess(access: u32, inherit: u32, pid: u32) -> SPtr as wide_s;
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
    fn RegGetValueW(
        hkey: u64,
        sub_key: u64,
        name: u64,
        flags: u32,
        kind: u64,
        data: u64,
        size: u64,
    ) -> u32;
    fn RegCloseKey(hkey: u64) -> u32;
    fn GetEnvironmentVariableW(name: u64, out: u64, size: u32) -> u32;
    fn SetEnvironmentVariableW(name: u64, value: u64) -> u32;
    fn CreateEventW(attributes: u64, manual: u32, initial: u32, name: u64) -> SPtr as wide_s;
    fn SetEvent(handle: u64) -> u32;
    fn CreateThread(attributes: u64, stack: u64, start: u64, param: u64, flags: u32, tid: u64) -> SPtr as wide_s;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn RegisterClassExW(class: u64) -> u16;
    fn CreateWindowExW(ex: u32, class: u64, title: u64, style: u32, x: i32, y: i32, cx: i32, cy: i32, parent: u64, menu: u64, instance: u64, param: u64) -> SPtr as wide_s;
    fn DefWindowProcW(hwnd: u64, msg: u32, wp: u64, lp: u64) -> SPtr as wide_s;
    fn GetMessageW(msg: u64, hwnd: u64, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: u64) -> u32;
    fn DispatchMessageW(msg: u64) -> SPtr as wide_s;
}
