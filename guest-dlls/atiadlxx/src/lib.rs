//! Our atiadlxx.dll (M11, D848): the AMD Display Library, as far as AMD
//! GPU Services (AGS) 6.1 uses it. a target program Part I's `a third-party DLL`
//! loads it, reads the AMD adapters and the driver's versions, and checks
//! the Adrenalin version against the game's minimum.
//!
//! Every answer comes from the display adapters' class keys (D845), the one
//! place minwine describes the host's cards as a Windows driver would: the
//! names, PCI ids and location, the memory size, and the versions of the
//! Adrenalin release minwine answers as (D846, chosen, not observed). The
//! structures and return codes are the ADL SDK's (`adl_structures.h`,
//! `adl_defines.h`, MIT); what Windows' own DLL puts in the fields the SDK
//! leaves open is not observed (no native AMD run exists) and is labelled
//! where it is set.
//!
//! The DLL is in `System32` only on a host with an AMD card (D848).
//! Overdrive, display configuration and the ASIC queries the host cannot
//! answer return `ADL_ERR_NOT_SUPPORTED`.

#![no_std]
#![allow(non_snake_case)]

mod imports;
mod ptr;

use display_class::{Adapter, MAX_ADAPTERS};
use gpu_driver::{AMD, Text};
use guest_common::ptr::{self as gptr, GuestPtr};
use guest_common::sync::SpinLock;
use ptr::{
    ADL_MAX_PATH, AdapterInfo, AdapterInfoX2, DisplayDeviceA, MemoryInfo, MemoryInfo2, VersionsInfo, VersionsInfoX2,
    adl_string,
};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const ADL_OK: i32 = 0;
const ADL_ERR: i32 = -1;
const ADL_ERR_NOT_INIT: i32 = -2;
const ADL_ERR_INVALID_PARAM: i32 = -3;
const ADL_ERR_INVALID_ADL_IDX: i32 = -5;
const ADL_ERR_NOT_SUPPORTED: i32 = -8;
const ADL_ERR_NULL_POINTER: i32 = -9;

/// The SDK samples' `AMDVENDORID`: ADL's `iVendorID` is 1002, decimal.
const ADL_VENDOR_ID: i32 = 1002;

const CONTEXTS: usize = 16;

/// The live contexts: a context handle is the address of its marker, and
/// its slot holds the program's `ADL_MAIN_MALLOC_CALLBACK`.
static MARKERS: [u64; CONTEXTS] = [0; CONTEXTS];
static CALLBACKS: SpinLock<[u64; CONTEXTS]> = SpinLock::new([0; CONTEXTS]);

/// The malloc callback of the live context `ctx`.
fn callback_of(ctx: u64) -> Option<u64> {
    let base = MARKERS.as_ptr() as u64;
    if ctx < base || !(ctx - base).is_multiple_of(8) || (ctx - base) / 8 >= CONTEXTS as u64 {
        return None;
    }
    let cb = CALLBACKS.lock()[((ctx - base) / 8) as usize];
    (cb != 0).then_some(cb)
}

/// The AMD adapters, in class key order: ADL's adapter indices.
fn amd_adapters() -> ([Option<Adapter>; MAX_ADAPTERS], usize) {
    let mut a = [None; MAX_ADAPTERS];
    let n = display_class::adapters(AMD, &mut a);
    (a, n)
}

/// The AMD adapter of index `idx` under the live context `ctx`.
fn adapter_of(ctx: u64, idx: i32) -> Result<Adapter, i32> {
    callback_of(ctx).ok_or(ADL_ERR_NOT_INIT)?;
    let (a, n) = amd_adapters();
    usize::try_from(idx).ok().filter(|&i| i < n).and_then(|i| a[i]).ok_or(ADL_ERR_INVALID_ADL_IDX)
}

/// The primary display's GDI name (`\\.\DISPLAY1`), from user32.
fn primary_display() -> Text<32> {
    const PRIMARY_DEVICE: u32 = 4;
    let mut t = Text::default();
    for i in 0..16 {
        let mut dd = DisplayDeviceA::new();
        if imports::EnumDisplayDevicesA(0, i, GuestPtr::of(&mut dd).addr(), 0) == 0 {
            break;
        }
        if dd.state_flags & PRIMARY_DEVICE != 0 {
            let name = &dd.device_name;
            let n = name.iter().position(|&c| c == 0).unwrap_or(name.len());
            let _ = core::fmt::Write::write_str(&mut t, core::str::from_utf8(&name[..n]).unwrap_or(""));
            break;
        }
    }
    t
}

/// Adapter `i`'s `AdapterInfo`.
fn adapter_info(i: usize, a: &Adapter, primary: &Text<32>) -> AdapterInfo {
    let mut b = AdapterInfo::ZERO;
    b.size = size_of::<AdapterInfo>() as i32;
    b.adapter_index = i as i32;
    // ADL's UDID is the device's PCI id with `_` for the first `\`;
    // Windows' has the device instance after it (not reproduced).
    let mut udid = Text::<ADL_MAX_PATH>::default();
    let _ = a.id.write(&mut udid);
    let mut udid_bytes = [0u8; ADL_MAX_PATH];
    let n = udid.as_bytes().len();
    udid_bytes[..n].copy_from_slice(udid.as_bytes());
    if let Some(sep) = udid_bytes[..n].iter().position(|&c| c == b'\\') {
        udid_bytes[sep] = b'_';
    }
    b.udid = adl_string(&udid_bytes[..n]);
    b.bus_number = a.bus as i32;
    b.device_number = a.slot as i32;
    b.function_number = a.function as i32;
    b.vendor_id = ADL_VENDOR_ID;
    b.adapter_name = adl_string(a.name.as_bytes());
    // The display adapter (class key 0000) drives the primary display
    // (D825); the others name none.
    if a.index == 0 {
        b.display_name = adl_string(primary.as_bytes());
    }
    b.present = 1;
    b.exist = 1;
    // The driver's key: the adapter's class key (inferred from published
    // ADL dumps).
    let mut path = Text::<ADL_MAX_PATH>::default();
    let _ = core::fmt::Write::write_str(&mut path, "\\Registry\\Machine\\System\\CurrentControlSet\\");
    let _ = gpu_driver::class_key(a.index, &mut path);
    b.driver_path = adl_string(path.as_bytes());
    let mut pnp = Text::<ADL_MAX_PATH>::default();
    let _ = a.id.write(&mut pnp);
    b.pnp_string = adl_string(pnp.as_bytes());
    b
}

/// Allocate `size` bytes through the context's callback.
fn allocate(callback: u64, size: usize) -> Option<u64> {
    let p = gptr::call1(callback, size as u64);
    (p != 0).then_some(p)
}

/// `int ADL2_Main_Control_Create(ADL_MAIN_MALLOC_CALLBACK callback, int
/// iEnumConnectedAdapters, ADL_CONTEXT_HANDLE *context)`.
#[unsafe(no_mangle)]
pub extern "system" fn ADL2_Main_Control_Create(callback: u64, _connected: i32, context: u64) -> i32 {
    if context == 0 {
        return ADL_ERR_NULL_POINTER;
    }
    if callback == 0 {
        return ADL_ERR_INVALID_PARAM;
    }
    let mut slots = CALLBACKS.lock();
    let Some(i) = slots.iter().position(|&c| c == 0) else { return ADL_ERR };
    slots[i] = callback;
    drop(slots);
    gptr::write_u64(context, MARKERS.as_ptr() as u64 + 8 * i as u64);
    ADL_OK
}

/// `int ADL2_Main_Control_Destroy(ADL_CONTEXT_HANDLE context)`.
#[unsafe(no_mangle)]
pub extern "system" fn ADL2_Main_Control_Destroy(context: u64) -> i32 {
    if callback_of(context).is_none() {
        return ADL_ERR_NOT_INIT;
    }
    CALLBACKS.lock()[((context - MARKERS.as_ptr() as u64) / 8) as usize] = 0;
    ADL_OK
}

/// `int ADL2_Adapter_NumberOfAdapters_Get(ADL_CONTEXT_HANDLE context, int
/// *lpNumAdapters)`.
#[unsafe(no_mangle)]
pub extern "system" fn ADL2_Adapter_NumberOfAdapters_Get(context: u64, count: u64) -> i32 {
    if callback_of(context).is_none() {
        return ADL_ERR_NOT_INIT;
    }
    if count == 0 {
        return ADL_ERR_NULL_POINTER;
    }
    gptr::write_u32(count, amd_adapters().1 as u32);
    ADL_OK
}

/// `int ADL2_Adapter_AdapterInfoX2_Get(ADL_CONTEXT_HANDLE context,
/// AdapterInfo **lppAdapterInfo)`: every adapter's `AdapterInfo`, in an
/// array the context's callback allocates.
#[unsafe(no_mangle)]
pub extern "system" fn ADL2_Adapter_AdapterInfoX2_Get(context: u64, out: u64) -> i32 {
    let Some(callback) = callback_of(context) else { return ADL_ERR_NOT_INIT };
    if out == 0 {
        return ADL_ERR_NULL_POINTER;
    }
    let (a, n) = amd_adapters();
    if n == 0 {
        return ADL_ERR;
    }
    let Some(array) = allocate(callback, n * size_of::<AdapterInfo>()) else { return ADL_ERR };
    let primary = primary_display();
    for (i, adapter) in a.iter().flatten().enumerate() {
        GuestPtr::<AdapterInfo>::new(array).add(i).write(adapter_info(i, adapter, &primary));
    }
    gptr::write_u64(out, array);
    ADL_OK
}

/// `int ADL2_Adapter_AdapterInfoX4_Get(ADL_CONTEXT_HANDLE context, int
/// iAdapterIndex, int *numAdapters, AdapterInfoX2 **lppAdapterInfoX2)`:
/// adapter `iAdapterIndex`'s `AdapterInfoX2`, or every adapter's for -1.
/// `iInfoMask` is 0: no information bit is claimed.
#[unsafe(no_mangle)]
pub extern "system" fn ADL2_Adapter_AdapterInfoX4_Get(context: u64, index: i32, count: u64, out: u64) -> i32 {
    let Some(callback) = callback_of(context) else { return ADL_ERR_NOT_INIT };
    if count == 0 || out == 0 {
        return ADL_ERR_NULL_POINTER;
    }
    let (a, n) = amd_adapters();
    let range = match index {
        -1 => 0..n,
        i if i >= 0 && (i as usize) < n => i as usize..i as usize + 1,
        _ => return ADL_ERR_INVALID_ADL_IDX,
    };
    if range.is_empty() {
        return ADL_ERR;
    }
    let Some(array) = allocate(callback, range.len() * size_of::<AdapterInfoX2>()) else { return ADL_ERR };
    let primary = primary_display();
    for (slot, i) in range.clone().enumerate() {
        let Some(adapter) = &a[i] else { continue };
        let info = AdapterInfoX2 { info: adapter_info(i, adapter, &primary), info_mask: 0, info_value: 0 };
        GuestPtr::<AdapterInfoX2>::new(array).add(slot).write(info);
    }
    gptr::write_u32(count, range.len() as u32);
    gptr::write_u64(out, array);
    ADL_OK
}

/// `ADLMemoryInfo` / `ADLMemoryInfo2` of an adapter: the memory size of
/// its class key. The memory type and bandwidth are not known to the host
/// (empty, 0).
fn memory_info(context: u64, index: i32, info: u64, second: bool) -> i32 {
    let a = match adapter_of(context, index) {
        Ok(a) => a,
        Err(e) => return e,
    };
    if info == 0 {
        return ADL_ERR_NULL_POINTER;
    }
    let Some(bytes) = a.memory else { return ADL_ERR_NOT_SUPPORTED };
    let size = i64::try_from(bytes).unwrap_or(i64::MAX);
    let memory_type = [0; ADL_MAX_PATH];
    if second {
        GuestPtr::<MemoryInfo2>::new(info).write(MemoryInfo2 {
            memory_size: size,
            memory_type,
            memory_bandwidth: 0,
            hyper_memory_size: 0,
            invisible_memory_size: 0,
            visible_memory_size: size,
        });
    } else {
        GuestPtr::<MemoryInfo>::new(info).write(MemoryInfo { memory_size: size, memory_type, memory_bandwidth: 0 });
    }
    ADL_OK
}

/// `int ADL2_Adapter_MemoryInfo_Get(ADL_CONTEXT_HANDLE context, int
/// iAdapterIndex, ADLMemoryInfo *lpMemoryInfo)`.
#[unsafe(no_mangle)]
pub extern "system" fn ADL2_Adapter_MemoryInfo_Get(context: u64, index: i32, info: u64) -> i32 {
    memory_info(context, index, info, false)
}

/// `int ADL2_Adapter_MemoryInfo2_Get(ADL_CONTEXT_HANDLE context, int
/// iAdapterIndex, ADLMemoryInfo2 *lpMemoryInfo2)`: all of it visible.
#[unsafe(no_mangle)]
pub extern "system" fn ADL2_Adapter_MemoryInfo2_Get(context: u64, index: i32, info: u64) -> i32 {
    memory_info(context, index, info, true)
}

/// The versions of the display adapter's driver (D846): `strDriverVer`,
/// `strCatalystVersion` (empty: not published), `strCrimsonVersion` and
/// `strCatalystWebLink` (empty) for the X2 form.
fn versions(context: u64, info: u64, x2: bool) -> i32 {
    if callback_of(context).is_none() {
        return ADL_ERR_NOT_INIT;
    }
    if info == 0 {
        return ADL_ERR_NULL_POINTER;
    }
    let (a, n) = amd_adapters();
    let Some(adapter) = a[..n].iter().flatten().next() else { return ADL_ERR };
    let driver_ver = adl_string(adapter.release_version.as_bytes());
    let empty = [0; ADL_MAX_PATH];
    if x2 {
        GuestPtr::<VersionsInfoX2>::new(info).write(VersionsInfoX2 {
            driver_ver,
            catalyst_version: empty,
            crimson_version: adl_string(adapter.software_version.as_bytes()),
            catalyst_web_link: empty,
        });
    } else {
        GuestPtr::<VersionsInfo>::new(info).write(VersionsInfo {
            driver_ver,
            catalyst_version: empty,
            catalyst_web_link: empty,
        });
    }
    ADL_OK
}

/// `int ADL2_Graphics_Versions_Get(ADL_CONTEXT_HANDLE context,
/// ADLVersionsInfo *lpVersionsInfo)`.
#[unsafe(no_mangle)]
pub extern "system" fn ADL2_Graphics_Versions_Get(context: u64, info: u64) -> i32 {
    versions(context, info, false)
}

/// `int ADL2_Graphics_VersionsX2_Get(ADL_CONTEXT_HANDLE context,
/// ADLVersionsInfoX2 *lpVersionsInfo)`.
#[unsafe(no_mangle)]
pub extern "system" fn ADL2_Graphics_VersionsX2_Get(context: u64, info: u64) -> i32 {
    versions(context, info, true)
}

/// The functions AGS 6.1 looks up whose answers the host does not have:
/// the ASIC's family, compute units and clocks, Overdrive, and the display
/// configuration. Each is `ADL_ERR_NOT_SUPPORTED`, whatever its arguments.
macro_rules! not_supported {
    ($($name:ident),* $(,)?) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $name() -> i32 {
            ADL_ERR_NOT_SUPPORTED
        }
    )*};
}

not_supported! {
    ADL2_Adapter_ASICFamilyType_Get,
    ADL2_Adapter_Graphic_Core_Info_Get,
    ADL2_GcnAsicInfo_Get,
    ADL_Adapter_ObservedGameClockInfo_Get,
    ADL2_Overdrive_Caps,
    ADL2_Overdrive6_Capabilities_Get,
    ADL2_Overdrive6_StateInfo_Get,
    ADL2_OverdriveN_Capabilities_Get,
    ADL2_OverdriveN_SystemClocks_Get,
    ADL2_OverdriveN_MemoryClocks_Get,
    ADL2_OverdriveN_PowerLimit_Get,
    ADL2_OverdriveN_CapabilitiesX2_Get,
    ADL2_OverdriveN_SystemClocksX2_Get,
    ADL2_OverdriveN_MemoryClocksX2_Get,
    ADL2_Overdrive8_Init_Setting_Get,
    ADL2_Display_DisplayMapConfig_Get,
    ADL2_Display_SLSMapIndex_Get,
    ADL2_Display_SLSMapConfig_Get,
    ADL2_Display_Modes_Get,
    ADL2_Display_SourceContentAttribute_Get,
    ADL2_Display_SourceContentAttribute_Set,
    ADL2_Display_DDCInfo2_Get,
    ADL2_Display_DisplayInfo_Get,
    ADL2_Display_FreeSync_Cap,
}
