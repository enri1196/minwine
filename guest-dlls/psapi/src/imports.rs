//! Functions imported from our kernelbase.dll, through the import library
//! guest-build generates from its `exports.def`. psapi's exports jump
//! through these imports (`own_entry!`), so the wrappers go unused; the
//! declarations link the import library.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn K32EnumProcessModules(process: u64, modules: u64, cb: u32, needed: u64) -> u32;
    fn K32EnumProcessModulesEx(process: u64, modules: u64, cb: u32, needed: u64, filter: u32) -> u32;
    fn K32EnumProcesses(ids: u64, cb: u32, returned: u64) -> u32;
    fn K32GetModuleBaseNameA(process: u64, module: u64, name: u64, size: u32) -> u32;
    fn K32GetModuleBaseNameW(process: u64, module: u64, name: u64, size: u32) -> u32;
    fn K32GetModuleFileNameExA(process: u64, module: u64, name: u64, size: u32) -> u32;
    fn K32GetModuleFileNameExW(process: u64, module: u64, name: u64, size: u32) -> u32;
    fn K32GetModuleInformation(process: u64, module: u64, info: u64, cb: u32) -> u32;
    fn K32GetPerformanceInfo(info: u64, cb: u32) -> u32;
    fn K32GetProcessMemoryInfo(process: u64, counters: u64, cb: u32) -> u32;
}
