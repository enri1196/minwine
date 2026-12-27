//! Original shcore (M9 Task 25, D339, D340): the DPI functions of the
//! shell's scaling API; `CommandLineToArgvW` (D435), which shell32
//! forwards here. DPI awareness and monitors are the host's, behind
//! the private window bridge (`nt_types::window`); this DLL marshals the
//! arguments and writes the outputs, so a bad output pointer faults in
//! guest code as on Windows (run r2: GetScaleFactorForMonitor with a NULL
//! output raises an access violation). The shell's registry, stream, thread
//! and string helpers, which shlwapi forwards here, are in [`reg`], [`stream`],
//! [`thread`] and [`text`] (D1324).
#![no_std]
#![allow(non_snake_case)]
mod argv;
mod imports;
mod late;
mod ptr;
mod reg;
mod stream;
mod text;
mod thread;

use nt_types::Ptr;
use nt_types::{RawCall, Sysno, window as op};

guest_common::dll_entry!();

/// One bridge call: the value and the Win32 error (0 for none).
fn call_e(operation: u32, args: &[u64]) -> (u64, u32) {
    let mut request = op::WindowCall::default();
    request.args[..args.len()].copy_from_slice(args);
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(operation), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    if status != nt_types::NtStatus::SUCCESS {
        return (0, 998);
    }
    (result.value, result.error)
}

const S_OK: u32 = 0;
const E_INVALIDARG: u32 = 0x8007_0057;
/// `HRESULT_FROM_WIN32(ERROR_INVALID_ADDRESS)`: a NULL output (run r2).
const E_INVALID_ADDRESS: u32 = 0x8007_01E7;
const E_NOT_SUPPORTED: u32 = 0x8007_0032;

/// `HRESULT GetDpiForMonitor(HMONITOR, MONITOR_DPI_TYPE, UINT *x, UINT *y)`
/// (run r2): the effective and angular DPI are the monitor's; the raw DPI
/// is ERROR_NOT_SUPPORTED with both 0 (minwine takes no physical size from
/// a scale, D340); another type or monitor leaves the outputs alone.
#[unsafe(no_mangle)]
pub extern "system" fn GetDpiForMonitor(monitor: Ptr, kind: u32, x: Ptr, y: Ptr) -> u32 {
    let monitor = nt_types::wide(monitor);
    let x = nt_types::wide(x);
    let y = nt_types::wide(y);
    if x == 0 || y == 0 {
        return E_INVALID_ADDRESS;
    }
    let (v, _) = call_e(op::MONITOR_DPI, &[monitor, u64::from(kind)]);
    let hr = (v >> 32) as u32;
    let dpi = v as u32;
    match hr {
        S_OK => {
            ptr::write_u32(x, dpi);
            ptr::write_u32(y, dpi);
        }
        E_NOT_SUPPORTED => {
            ptr::write_u32(x, 0);
            ptr::write_u32(y, 0);
        }
        _ => {}
    }
    hr
}

/// `HRESULT GetScaleFactorForMonitor(HMONITOR, DEVICE_SCALE_FACTOR *)`:
/// S_OK always, 100 for a monitor that does not exist (run r2).
#[unsafe(no_mangle)]
pub extern "system" fn GetScaleFactorForMonitor(monitor: Ptr, out: Ptr) -> u32 {
    let monitor = nt_types::wide(monitor);
    let out = nt_types::wide(out);
    let (v, _) = call_e(op::MONITOR_DPI, &[monitor, 100]);
    ptr::write_u32(out, v as u32);
    S_OK
}

/// `DEVICE_SCALE_FACTOR GetScaleFactorForDevice(DISPLAY_DEVICE_TYPE)`: the
/// primary monitor's.
#[unsafe(no_mangle)]
pub extern "system" fn GetScaleFactorForDevice(device: u32) -> u32 {
    call_e(op::MONITOR_DPI, &[u64::from(device), 101]).0 as u32
}

/// `HRESULT GetProcessDpiAwareness(HANDLE, PROCESS_DPI_AWARENESS *)`: this
/// process (NULL or the current-process pseudo-handle); any other handle
/// is E_INVALIDARG with -1 written (run r1, bad-handle).
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessDpiAwareness(process: nt_types::SPtr, out: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let out = nt_types::wide(out);
    if process != 0 && process != u64::MAX {
        ptr::write_u32(out, u32::MAX);
        return E_INVALIDARG;
    }
    let (v, _) = call_e(op::DPI, &[op::dpi::PROCESS]);
    ptr::write_u32(out, v as u32);
    S_OK
}

/// `HRESULT SetProcessDpiAwareness(PROCESS_DPI_AWARENESS)` (run r1):
/// E_INVALIDARG for a value above 2, E_ACCESSDENIED once the awareness is
/// set by any means.
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDpiAwareness(value: u32) -> u32 {
    call_e(op::DPI, &[op::dpi::SET_SHCORE, u64::from(value)]).0 as u32
}
