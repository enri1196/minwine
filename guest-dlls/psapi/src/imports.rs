//! Functions imported from our kernelbase.dll, through the import library
//! guest-build generates from its `exports.def`. psapi's exports jump
//! through these imports (`own_entry!`), so the wrappers go unused; the
//! declarations link the import library.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn K32EnumProcessModules(process: SPtr, modules: Ptr, cb: u32, needed: Ptr) -> u32;
    fn K32EnumProcessModulesEx(process: SPtr, modules: Ptr, cb: u32, needed: Ptr, filter: u32) -> u32;
    fn K32EnumProcesses(ids: Ptr, cb: u32, returned: Ptr) -> u32;
    fn K32GetModuleBaseNameA(process: SPtr, module: Ptr, name: Ptr, size: u32) -> u32;
    fn K32GetModuleBaseNameW(process: SPtr, module: Ptr, name: Ptr, size: u32) -> u32;
    fn K32GetModuleFileNameExA(process: SPtr, module: Ptr, name: Ptr, size: u32) -> u32;
    fn K32GetModuleFileNameExW(process: SPtr, module: Ptr, name: Ptr, size: u32) -> u32;
    fn K32GetModuleInformation(process: SPtr, module: Ptr, info: Ptr, cb: u32) -> u32;
    fn K32GetPerformanceInfo(info: Ptr, cb: u32) -> u32;
    fn K32GetProcessMemoryInfo(process: SPtr, counters: Ptr, cb: u32) -> u32;
}
