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
    fn K32EmptyWorkingSet(process: SPtr) -> u32;
    fn K32EnumDeviceDrivers(bases: Ptr, cb: u32, needed: Ptr) -> u32;
    fn K32EnumPageFilesA(callback: Ptr, context: Ptr) -> u32;
    fn K32EnumPageFilesW(callback: Ptr, context: Ptr) -> u32;
    fn K32GetDeviceDriverBaseNameA(base: Ptr, name: Ptr, size: u32) -> u32;
    fn K32GetDeviceDriverBaseNameW(base: Ptr, name: Ptr, size: u32) -> u32;
    fn K32GetDeviceDriverFileNameA(base: Ptr, name: Ptr, size: u32) -> u32;
    fn K32GetDeviceDriverFileNameW(base: Ptr, name: Ptr, size: u32) -> u32;
    fn K32GetMappedFileNameA(process: SPtr, address: Ptr, name: Ptr, size: u32) -> u32;
    fn K32GetMappedFileNameW(process: SPtr, address: Ptr, name: Ptr, size: u32) -> u32;
    fn K32GetProcessImageFileNameA(process: SPtr, name: Ptr, size: u32) -> u32;
    fn K32GetProcessImageFileNameW(process: SPtr, name: Ptr, size: u32) -> u32;
    fn K32GetWsChanges(process: SPtr, info: Ptr, cb: u32) -> u32;
    fn K32GetWsChangesEx(process: SPtr, info: Ptr, cb: Ptr) -> u32;
    fn K32InitializeProcessForWsWatch(process: SPtr) -> u32;
    fn K32QueryWorkingSet(process: SPtr, info: Ptr, cb: u32) -> u32;
    fn K32QueryWorkingSetEx(process: SPtr, info: Ptr, cb: u32) -> u32;
}
