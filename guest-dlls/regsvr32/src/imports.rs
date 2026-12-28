//! Functions imported from our kernelbase.dll, ole32.dll and user32.dll,
//! through the import libraries guest-build generates from their
//! `exports.def`.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetCommandLineW() -> Ptr as wide;
    fn ExitProcess(exit_code: u32) -> ();
    fn GetLastError() -> u32;
    fn LoadLibraryExW(name: Ptr, file: SPtr, flags: u32) -> Ptr as wide;
    fn GetProcAddress(module: Ptr, name: Ptr) -> Ptr as wide;
    fn GetWindowsDirectoryW(buf: Ptr, size: u32) -> u32;
    fn CreateProcessW(app: Ptr, line: Ptr, process: Ptr, thread: Ptr, inherit: u32, flags: u32, env: Ptr, dir: Ptr, si: Ptr, pi: Ptr) -> u32;
    fn WaitForSingleObject(h: SPtr, ms: u32) -> u32;
    fn GetExitCodeProcess(h: SPtr, code: Ptr) -> u32;
    fn LocalAlloc(flags: u32, size: Ptr) -> Ptr as wide;
    fn LocalFree(mem: Ptr) -> Ptr as wide;
}

guest_common::imports! { "minwine_ole32", raw_ole32;
    fn OleInitialize(reserved: Ptr) -> u32;
    fn OleUninitialize() -> ();
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn MessageBoxW(owner: SPtr, text: Ptr, caption: Ptr, kind: u32) -> i32;
}

guest_common::local_mem!(LocalAlloc, LocalFree);
