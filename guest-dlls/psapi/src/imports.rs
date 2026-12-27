//! Functions imported from our kernelbase.dll, through the import library
//! guest-build generates from its `exports.def`. psapi's exports jump
//! through these imports (`own_entry!`), so the wrappers go unused; the
//! declarations link the import library, and say what each export takes
//! (D1440). A driver's `ImageBase` is a loaded image's address, an `HMODULE`
//! here. The working-set functions' `info` has a layout of its own for each,
//! which kernelbase knows; the callbacks are passed on.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn K32EnumProcessModules(
        process: (crate::handle::Handle), modules: (crate::ptr::GuestPtr<crate::handle::HModule>), cb: u32,
        needed: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn K32EnumProcessModulesEx(
        process: (crate::handle::Handle), modules: (crate::ptr::GuestPtr<crate::handle::HModule>), cb: u32,
        needed: (crate::ptr::GuestPtr<u32>), filter: u32,
    ) -> u32;
    fn K32EnumProcesses(ids: (crate::ptr::GuestPtr<u32>), cb: u32, returned: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn K32GetModuleBaseNameA(
        process: (crate::handle::Handle), module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u8>), size: u32,
    ) -> u32;
    fn K32GetModuleBaseNameW(
        process: (crate::handle::Handle), module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u16>),
        size: u32,
    ) -> u32;
    fn K32GetModuleFileNameExA(
        process: (crate::handle::Handle), module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u8>), size: u32,
    ) -> u32;
    fn K32GetModuleFileNameExW(
        process: (crate::handle::Handle), module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u16>),
        size: u32,
    ) -> u32;
    fn K32GetModuleInformation(
        process: (crate::handle::Handle), module: (crate::handle::HModule),
        info: (crate::ptr::GuestPtr<crate::nt_types::abi::ModuleInfo>), cb: u32,
    ) -> u32;
    fn K32GetPerformanceInfo(info: (crate::ptr::GuestPtr<crate::nt_types::abi::PerformanceInformation>), cb: u32) -> u32;
    fn K32GetProcessMemoryInfo(
        process: (crate::handle::Handle), counters: (crate::ptr::GuestPtr<crate::nt_types::abi::ProcessMemoryCountersEx>),
        cb: u32,
    ) -> u32;
    fn K32EmptyWorkingSet(process: (crate::handle::Handle)) -> u32;
    fn K32EnumDeviceDrivers(
        bases: (crate::ptr::GuestPtr<crate::handle::HModule>), cb: u32, needed: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn K32EnumPageFilesA(callback: Ptr, context: Ptr) -> u32;
    fn K32EnumPageFilesW(callback: Ptr, context: Ptr) -> u32;
    fn K32GetDeviceDriverBaseNameA(base: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u8>), size: u32) -> u32;
    fn K32GetDeviceDriverBaseNameW(base: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn K32GetDeviceDriverFileNameA(base: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u8>), size: u32) -> u32;
    fn K32GetDeviceDriverFileNameW(base: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn K32GetMappedFileNameA(
        process: (crate::handle::Handle), address: (crate::ptr::GuestPtr<u8>), name: (crate::ptr::GuestPtr<u8>),
        size: u32,
    ) -> u32;
    fn K32GetMappedFileNameW(
        process: (crate::handle::Handle), address: (crate::ptr::GuestPtr<u8>), name: (crate::ptr::GuestPtr<u16>),
        size: u32,
    ) -> u32;
    fn K32GetProcessImageFileNameA(
        process: (crate::handle::Handle), name: (crate::ptr::GuestPtr<u8>), size: u32,
    ) -> u32;
    fn K32GetProcessImageFileNameW(
        process: (crate::handle::Handle), name: (crate::ptr::GuestPtr<u16>), size: u32,
    ) -> u32;
    fn K32GetWsChanges(process: (crate::handle::Handle), info: (crate::ptr::GuestPtr<u8>), cb: u32) -> u32;
    fn K32GetWsChangesEx(
        process: (crate::handle::Handle), info: (crate::ptr::GuestPtr<u8>), cb: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn K32InitializeProcessForWsWatch(process: (crate::handle::Handle)) -> u32;
    fn K32QueryWorkingSet(process: (crate::handle::Handle), info: (crate::ptr::GuestPtr<u8>), cb: u32) -> u32;
    fn K32QueryWorkingSetEx(process: (crate::handle::Handle), info: (crate::ptr::GuestPtr<u8>), cb: u32) -> u32;
}
