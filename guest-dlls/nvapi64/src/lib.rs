//! Our nvapi64.dll (M11, D848): NVIDIA's NVAPI entry point,
//! `nvapi_QueryInterface`, with the identification functions a game asks
//! before it trusts the driver: the driver's version and branch, the GPUs,
//! their names, PCI ids and memory size.
//!
//! Every answer comes from the display adapters' class keys (D845); the
//! driver's version is the host NVIDIA driver's, in its Windows forms
//! (D847). The interface ids, structures and status codes are NVAPI's
//! public headers' (`nvapi.h`, `nvapi_interface.h`, MIT). What NVIDIA's
//! own DLL answers in the fields the headers leave open is not observed (no
//! native NVIDIA run was possible) and is labelled where it is set.
//!
//! The DLL is in `System32` only on a host with an NVIDIA card under
//! NVIDIA's driver (D848). Any other interface id is NULL, and logged once
//! through minwine's log (D66).

#![no_std]
#![allow(non_snake_case)]

use core::sync::atomic::{AtomicBool, Ordering};

use display_class::{Adapter, MAX_ADAPTERS};
use gpu_driver::{NVIDIA, Text, nvidia};
use guest_common::ptr::{self, GuestPtr};
use guest_common::sync::SpinLock;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

mod d3d12;
mod imports;

pub(crate) type NvStatus = i32;
pub(crate) const NVAPI_OK: NvStatus = 0;
pub(crate) const NVAPI_ERROR: NvStatus = -1;
const NVAPI_API_NOT_INITIALIZED: NvStatus = -4;
pub(crate) const NVAPI_INVALID_ARGUMENT: NvStatus = -5;
const NVAPI_NVIDIA_DEVICE_NOT_FOUND: NvStatus = -6;
pub(crate) const NVAPI_INCOMPATIBLE_STRUCT_VERSION: NvStatus = -9;
pub(crate) const NVAPI_NOT_SUPPORTED: NvStatus = -104;
const NVAPI_EXPECTED_PHYSICAL_GPU_HANDLE: NvStatus = -101;

/// `NVAPI_SHORT_STRING_MAX`.
const SHORT_STRING: usize = 64;

// The interface ids (nvapi_interface.h).
const INITIALIZE: u32 = 0x0150_e828;
const UNLOAD: u32 = 0xd22b_dd7e;
const GET_INTERFACE_VERSION_STRING: u32 = 0x0105_3fa5;
const SYS_GET_DRIVER_AND_BRANCH_VERSION: u32 = 0x2926_aaad;
const ENUM_PHYSICAL_GPUS: u32 = 0xe5ac_921f;
const ENUM_LOGICAL_GPUS: u32 = 0x48b3_ea59;
const GPU_GET_FULL_NAME: u32 = 0xceee_8e9f;
const GPU_GET_PCI_IDENTIFIERS: u32 = 0x2ddf_b66e;
const GPU_GET_PHYSICAL_FRAME_BUFFER_SIZE: u32 = 0x46fb_eb03;

/// Set by `NvAPI_Initialize`, cleared by `NvAPI_Unload`.
static INITIALIZED: AtomicBool = AtomicBool::new(false);

/// The GPU handles: a physical GPU's handle is the address of its marker,
/// a logical GPU's that of the second table's (one logical GPU each).
static PHYSICAL: [u64; MAX_ADAPTERS] = [0; MAX_ADAPTERS];
static LOGICAL: [u64; MAX_ADAPTERS] = [0; MAX_ADAPTERS];

/// The interface ids already logged as unknown.
static UNKNOWN: SpinLock<([u32; 64], usize)> = SpinLock::new(([0; 64], 0));

fn gpus() -> ([Option<Adapter>; MAX_ADAPTERS], usize) {
    let mut a = [None; MAX_ADAPTERS];
    let n = display_class::adapters(NVIDIA, &mut a);
    (a, n)
}

/// The physical GPU `h` names, once initialized.
fn gpu_of(h: u64) -> Result<Adapter, NvStatus> {
    if !INITIALIZED.load(Ordering::Acquire) {
        return Err(NVAPI_API_NOT_INITIALIZED);
    }
    let base = PHYSICAL.as_ptr() as u64;
    if h < base || !(h - base).is_multiple_of(8) || (h - base) / 8 >= MAX_ADAPTERS as u64 {
        return Err(NVAPI_EXPECTED_PHYSICAL_GPU_HANDLE);
    }
    let (a, n) = gpus();
    let i = ((h - base) / 8) as usize;
    a[..n].get(i).copied().flatten().ok_or(NVAPI_EXPECTED_PHYSICAL_GPU_HANDLE)
}

/// Write `s` as an `NvAPI_ShortString`, cut to leave its NUL.
fn short_string(at: u64, s: &[u8]) {
    let mut b = [0u8; SHORT_STRING];
    let n = s.len().min(SHORT_STRING - 1);
    b[..n].copy_from_slice(&s[..n]);
    ptr::write_bytes(GuestPtr::new(at), &b);
}

/// The driver's `NvU32` version: the display GPU's `DriverVersion`'s last
/// five digits (D847).
fn driver_version() -> Option<u32> {
    let (a, n) = gpus();
    a[..n].iter().flatten().find_map(|g| nvidia::version_of_windows(g.driver_version.as_str()))
}

/// `NvAPI_Status NvAPI_Initialize(void)`.
extern "system" fn Initialize() -> NvStatus {
    if driver_version().is_none() {
        return NVAPI_NVIDIA_DEVICE_NOT_FOUND;
    }
    INITIALIZED.store(true, Ordering::Release);
    NVAPI_OK
}

/// `NvAPI_Status NvAPI_Unload(void)`.
extern "system" fn Unload() -> NvStatus {
    if !INITIALIZED.swap(false, Ordering::AcqRel) {
        return NVAPI_API_NOT_INITIALIZED;
    }
    NVAPI_OK
}

/// `NvAPI_Status NvAPI_GetInterfaceVersionString(NvAPI_ShortString)`:
/// the string NVIDIA's DLL is reported to give (inferred from published
/// reports, not observed).
extern "system" fn GetInterfaceVersionString(out: u64) -> NvStatus {
    if out == 0 {
        return NVAPI_INVALID_ARGUMENT;
    }
    short_string(out, b"NVidia Complete Version 1.10");
    NVAPI_OK
}

/// `NvAPI_Status NvAPI_SYS_GetDriverAndBranchVersion(NvU32
/// *pDriverVersion, NvAPI_ShortString szBuildBranchString)`: 56577 and
/// `r565_00` for 565.77 (D847).
extern "system" fn SysGetDriverAndBranchVersion(version: u64, branch: u64) -> NvStatus {
    if !INITIALIZED.load(Ordering::Acquire) {
        return NVAPI_API_NOT_INITIALIZED;
    }
    if version == 0 || branch == 0 {
        return NVAPI_INVALID_ARGUMENT;
    }
    let Some(v) = driver_version() else { return NVAPI_NVIDIA_DEVICE_NOT_FOUND };
    let mut b = Text::<SHORT_STRING>::default();
    let _ = nvidia::branch(v, &mut b);
    ptr::write_u32(version, v);
    short_string(branch, b.as_bytes());
    NVAPI_OK
}

/// `EnumPhysicalGPUs` and `EnumLogicalGPUs`: `handles[NVAPI_MAX_*_GPUS]`
/// and their count.
fn enumerate(table: &'static [u64; MAX_ADAPTERS], handles: u64, count: u64) -> NvStatus {
    if !INITIALIZED.load(Ordering::Acquire) {
        return NVAPI_API_NOT_INITIALIZED;
    }
    if handles == 0 || count == 0 {
        return NVAPI_INVALID_ARGUMENT;
    }
    let n = gpus().1;
    if n == 0 {
        return NVAPI_NVIDIA_DEVICE_NOT_FOUND;
    }
    for i in 0..n {
        GuestPtr::<u64>::new(handles).add(i).write(table.as_ptr() as u64 + 8 * i as u64);
    }
    ptr::write_u32(count, n as u32);
    NVAPI_OK
}

/// `NvAPI_Status NvAPI_EnumPhysicalGPUs(NvPhysicalGpuHandle
/// nvGPUHandle[NVAPI_MAX_PHYSICAL_GPUS], NvU32 *pGpuCount)`.
extern "system" fn EnumPhysicalGpus(handles: u64, count: u64) -> NvStatus {
    enumerate(&PHYSICAL, handles, count)
}

/// `NvAPI_Status NvAPI_EnumLogicalGPUs(NvLogicalGpuHandle
/// nvGPUHandle[NVAPI_MAX_LOGICAL_GPUS], NvU32 *pGpuCount)`: one per
/// physical GPU (no SLI).
extern "system" fn EnumLogicalGpus(handles: u64, count: u64) -> NvStatus {
    enumerate(&LOGICAL, handles, count)
}

/// `NvAPI_Status NvAPI_GPU_GetFullName(NvPhysicalGpuHandle hPhysicalGpu,
/// NvAPI_ShortString szName)`: its class key's `DriverDesc`.
extern "system" fn GpuGetFullName(h: u64, name: u64) -> NvStatus {
    let g = match gpu_of(h) {
        Ok(g) => g,
        Err(e) => return e,
    };
    if name == 0 {
        return NVAPI_INVALID_ARGUMENT;
    }
    short_string(name, g.name.as_bytes());
    NVAPI_OK
}

/// `NvAPI_Status NvAPI_GPU_GetPCIIdentifiers(NvPhysicalGpuHandle
/// hPhysicalGpu, NvU32 *pDeviceId, NvU32 *pSubSystemId, NvU32
/// *pRevisionId, NvU32 *pExtDeviceId)`: the device id with the vendor's in
/// its low half and the subsystem id as the hardware id spells it
/// (inferred), the revision, and the device id alone.
extern "system" fn GpuGetPciIdentifiers(h: u64, device: u64, subsys: u64, revision: u64, ext: u64) -> NvStatus {
    let g = match gpu_of(h) {
        Ok(g) => g,
        Err(e) => return e,
    };
    if device == 0 || subsys == 0 || revision == 0 || ext == 0 {
        return NVAPI_INVALID_ARGUMENT;
    }
    ptr::write_u32(device, u32::from(g.id.device) << 16 | u32::from(g.id.vendor));
    ptr::write_u32(subsys, g.id.subsys);
    ptr::write_u32(revision, u32::from(g.id.revision));
    ptr::write_u32(ext, u32::from(g.id.device));
    NVAPI_OK
}

/// `NvAPI_Status NvAPI_GPU_GetPhysicalFrameBufferSize(NvPhysicalGpuHandle
/// hPhysicalGpu, NvU32 *pSize)`: in KB, from the class key's
/// `HardwareInformation.qwMemorySize`; `NVAPI_NOT_SUPPORTED` without it.
extern "system" fn GpuGetPhysicalFrameBufferSize(h: u64, size: u64) -> NvStatus {
    let g = match gpu_of(h) {
        Ok(g) => g,
        Err(e) => return e,
    };
    if size == 0 {
        return NVAPI_INVALID_ARGUMENT;
    }
    let Some(bytes) = g.memory else { return NVAPI_NOT_SUPPORTED };
    ptr::write_u32(size, u32::try_from(bytes / 1024).unwrap_or(u32::MAX));
    NVAPI_OK
}

/// Log an unknown interface id, once per id.
fn log_unknown(id: u32) {
    let mut seen = UNKNOWN.lock();
    let (ids, n) = &mut *seen;
    if ids[..*n].contains(&id) || *n == ids.len() {
        return;
    }
    ids[*n] = id;
    *n += 1;
    drop(seen);
    let mut t = Text::<64>::default();
    let _ = core::fmt::Write::write_fmt(&mut t, format_args!("{id:#010x}"));
    guest_common::log::log(&[b"nvapi64: nvapi_QueryInterface(", t.as_bytes(), b") has no function: NULL"]);
}

/// `void *nvapi_QueryInterface(NvU32 id)`: the function of interface `id`,
/// NULL for one this DLL does not have.
#[unsafe(no_mangle)]
pub extern "system" fn nvapi_QueryInterface(id: u32) -> u64 {
    match id {
        INITIALIZE => guest_common::fn_addr!(Initialize),
        UNLOAD => guest_common::fn_addr!(Unload),
        GET_INTERFACE_VERSION_STRING => guest_common::fn_addr!(GetInterfaceVersionString),
        SYS_GET_DRIVER_AND_BRANCH_VERSION => guest_common::fn_addr!(SysGetDriverAndBranchVersion),
        ENUM_PHYSICAL_GPUS => guest_common::fn_addr!(EnumPhysicalGpus),
        ENUM_LOGICAL_GPUS => guest_common::fn_addr!(EnumLogicalGpus),
        GPU_GET_FULL_NAME => guest_common::fn_addr!(GpuGetFullName),
        GPU_GET_PCI_IDENTIFIERS => guest_common::fn_addr!(GpuGetPciIdentifiers),
        GPU_GET_PHYSICAL_FRAME_BUFFER_SIZE => guest_common::fn_addr!(GpuGetPhysicalFrameBufferSize),
        d3d12::GET_RAYTRACING_CAPS => guest_common::fn_addr!(d3d12::get_raytracing_caps),
        d3d12::GET_RAYTRACING_AS_PREBUILD_INFO_EX => guest_common::fn_addr!(d3d12::get_raytracing_as_prebuild_info_ex),
        d3d12::BUILD_RAYTRACING_AS_EX => guest_common::fn_addr!(d3d12::build_raytracing_as_ex),
        _ => {
            log_unknown(id);
            0
        }
    }
}
