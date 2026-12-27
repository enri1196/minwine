//! Our psapi.dll (M11, D832): the process status DLL, which programs built
//! with `PSAPI_VERSION=1` import (a target program Part I's probe found it
//! missing). Each export is psapi's own label, jumping through the DLL's
//! import of kernelbase's `K32*` function: on Windows psapi's functions are
//! code of their own, at addresses other than kernel32's `K32*` (native run
//! 48995863837, `perf-psapi-same-address-as-k32 no`). That Windows' code
//! does no more than call kernelbase's is inferred, not observed.

#![no_std]
#![allow(non_snake_case)]

#[allow(dead_code)]
mod imports;

use guest_common::{handle, nt_types, ptr};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

// Labels `ps_K32Name`, exported as psapi's `Name` (`exports.def`).
guest_common::own_entry! { import "ps_":
    K32EnumProcessModules,
    K32EnumProcessModulesEx,
    K32EnumProcesses,
    K32GetModuleBaseNameA,
    K32GetModuleBaseNameW,
    K32GetModuleFileNameExA,
    K32GetModuleFileNameExW,
    K32GetModuleInformation,
    K32GetPerformanceInfo,
    K32GetProcessMemoryInfo,
    K32EmptyWorkingSet,
    K32EnumDeviceDrivers,
    K32EnumPageFilesA,
    K32EnumPageFilesW,
    K32GetDeviceDriverBaseNameA,
    K32GetDeviceDriverBaseNameW,
    K32GetDeviceDriverFileNameA,
    K32GetDeviceDriverFileNameW,
    K32GetMappedFileNameA,
    K32GetMappedFileNameW,
    K32GetProcessImageFileNameA,
    K32GetProcessImageFileNameW,
    K32GetWsChanges,
    K32GetWsChangesEx,
    K32InitializeProcessForWsWatch,
    K32QueryWorkingSet,
    K32QueryWorkingSetEx,
}
