//! The shell's scaling API (M9 Task 25, D339, D340).

use com::hr;
use nt_types::{NtStatus, RawCall, Sysno, window as op};

use crate::handle::{HMonitor, Handle, THIS_PROCESS};
use crate::imports as k;
use crate::ptr::{self, GuestPtr};

/// `ERROR_BAD_ARGUMENTS` as an `HRESULT`: a kind of DPI there is not (run C38).
const E_BAD_ARGUMENTS: u32 = hr::from_win32(160);
/// `ERROR_INVALID_ADDRESS`: an output that cannot be written (run r2, C38).
const E_INVALID_ADDRESS: u32 = hr::from_win32(487);
const E_NOT_SUPPORTED: u32 = hr::from_win32(50);

/// One bridge call: its value, 0 when it failed.
fn bridge<const N: usize>(operation: u32, args: [u64; N]) -> u64 {
    let mut request = op::WindowCall::default();
    request.args[..N].copy_from_slice(&args);
    let mut result = op::WindowResult::default();
    // raw-address: the arguments of a system call
    let args = [operation.into(), GuestPtr::of(&mut request).addr(), GuestPtr::of(&mut result).addr()];
    let status = ptr::gate_call(&RawCall::new(Sysno::MinwineWindow, &args));
    if status == NtStatus::SUCCESS { result.value } else { 0 }
}

/// `value` to `out`; false, and no fault, when it cannot be written.
fn written(out: GuestPtr<u32>, mut value: u32) -> bool {
    let from = GuestPtr::of(&mut value);
    k::NtWriteVirtualMemory(THIS_PROCESS, out, from, size_of::<u32>() as u64, GuestPtr::null()) == NtStatus::SUCCESS
}

/// `HRESULT GetDpiForMonitor(HMONITOR, MONITOR_DPI_TYPE, UINT *x, UINT *y)` (runs r2
/// and C38): the effective and angular DPI are the monitor's; the raw DPI is
/// `ERROR_NOT_SUPPORTED` with both 0 (minwine takes no physical size from a scale,
/// D340); another type or monitor leaves the outputs alone.
#[unsafe(no_mangle)]
pub extern "system" fn GetDpiForMonitor(monitor: HMonitor, kind: u32, x: GuestPtr<u32>, y: GuestPtr<u32>) -> u32 {
    const MDT_RAW_DPI: u32 = 2;
    if kind > MDT_RAW_DPI {
        return E_BAD_ARGUMENTS;
    }
    let value = bridge(op::MONITOR_DPI, [monitor.wide(), kind.into()]); // raw-address: the bridge's form
    let (answer, dpi) = ((value >> 32) as u32, value as u32);
    let dpi = match answer {
        hr::S_OK => dpi,
        E_NOT_SUPPORTED => 0,
        failed => return failed,
    };
    if !x.is_null() && written(y, dpi) && written(x, dpi) { answer } else { E_INVALID_ADDRESS }
}

/// `HRESULT GetScaleFactorForMonitor(HMONITOR, DEVICE_SCALE_FACTOR *)`: S_OK always,
/// 100 for a monitor that does not exist (run r2).
#[unsafe(no_mangle)]
pub extern "system" fn GetScaleFactorForMonitor(monitor: HMonitor, out: GuestPtr<u32>) -> u32 {
    const SCALE: u64 = 100;
    out.write(bridge(op::MONITOR_DPI, [monitor.wide(), SCALE]) as u32); // raw-address: the bridge's form
    hr::S_OK
}

/// `DEVICE_SCALE_FACTOR GetScaleFactorForDevice(DISPLAY_DEVICE_TYPE)`: the primary
/// monitor's, whatever `device` is. Windows faults for one that there is not (run
/// C37).
#[unsafe(no_mangle)]
pub extern "system" fn GetScaleFactorForDevice(device: u32) -> u32 {
    const DEVICE_SCALE: u64 = 101;
    bridge(op::MONITOR_DPI, [device.into(), DEVICE_SCALE]) as u32
}

/// Is `process` this one? A handle has to allow the question (run C38).
fn is_own(process: Handle) -> bool {
    process.is_null() || process == THIS_PROCESS || k::GetProcessId(process) == k::GetCurrentProcessId()
}

/// `HRESULT GetProcessDpiAwareness(HANDLE, PROCESS_DPI_AWARENESS *)`: this process's,
/// by NULL, the pseudo-handle or a real one; any other handle is `E_INVALIDARG` with
/// -1 written (runs r1 and C38). Windows answers for another process too, which the
/// bridge has no operation for.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessDpiAwareness(process: Handle, out: GuestPtr<u32>) -> u32 {
    if !is_own(process) {
        out.write(u32::MAX);
        return hr::E_INVALIDARG;
    }
    out.write(bridge(op::DPI, [op::dpi::PROCESS]) as u32);
    hr::S_OK
}

/// `HRESULT SetProcessDpiAwareness(PROCESS_DPI_AWARENESS)` (run r1): `E_INVALIDARG`
/// for a value above 2, `E_ACCESSDENIED` once the awareness is set by any means.
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDpiAwareness(value: u32) -> u32 {
    bridge(op::DPI, [op::dpi::SET_SHCORE, value.into()]) as u32
}
