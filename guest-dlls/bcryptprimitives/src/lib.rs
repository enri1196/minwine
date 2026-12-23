//! Our bcryptprimitives.dll (M9 Task 46, D736, D737): `ProcessPrng`, which
//! the Rust standard library and Go take their random seeds from. Its bytes
//! come from `\Device\CNG` through `IOCTL_KSEC_RNG`, the path our
//! `BCryptGenRandom` takes (D571): nothing is buffered or generated here.
//! Windows keeps a per-process generator seeded from the kernel (inferred,
//! D737); every byte here is the device's. The other exports of Windows'
//! DLL are absent.

#![no_std]
#![allow(non_snake_case)]

mod imports;

use cng::random;
use core::sync::atomic::{AtomicU64, Ordering};
use guest_common::ptr;
use imports as im;
use nt_types::NtStatus;
use nt_types::Ptr;
use nt_types::abi::{BuffPtr, IoStatusBlock, ObjectAttributes, UnicodeString};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

// cng links `alloc`; nothing here allocates (D682 item 3).
guest_common::explicit_allocators_only!();

const OBJ_CASE_INSENSITIVE: u32 = 0x40;
const SYNCHRONIZE_READ_DATA: u32 = 0x0010_0001;
const FILE_SHARE_READ_WRITE: u32 = 0x3;
const FILE_SYNCHRONOUS_IO_NONALERT: u32 = 0x20;

/// `\Device\CNG` as UTF-16.
static CNG_DEVICE: [u16; 11] = {
    let b = br"\Device\CNG";
    let mut out = [0u16; 11];
    let mut i = 0;
    while i < 11 {
        out[i] = b[i] as u16;
        i += 1;
    }
    out
};

/// The process's `\Device\CNG` handle, 0 until the first call.
static DEVICE: AtomicU64 = AtomicU64::new(0);

/// The device handle, opened at the first use as bcrypt opens it (D574
/// item 8); a thread that loses the race closes its own.
fn device() -> Result<u64, u32> {
    let h = DEVICE.load(Ordering::Acquire);
    if h != 0 {
        return Ok(h);
    }
    let mut name = UnicodeString::counted(BuffPtr::of(&CNG_DEVICE), CNG_DEVICE.len());
    let mut oa = ObjectAttributes::new(ptr::addr_of(&mut name), OBJ_CASE_INSENSITIVE);
    let mut iosb = IoStatusBlock::default();
    let mut opened = 0u64;
    let st = im::NtOpenFile(
        ptr::addr_of(&mut opened),
        SYNCHRONIZE_READ_DATA,
        ptr::addr_of(&mut oa),
        ptr::addr_of(&mut iosb),
        FILE_SHARE_READ_WRITE,
        FILE_SYNCHRONOUS_IO_NONALERT,
    );
    if st != NtStatus::SUCCESS.to_raw() {
        return Err(st);
    }
    match DEVICE.compare_exchange(0, opened, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => Ok(opened),
        Err(winner) => {
            im::NtClose(opened);
            Ok(winner)
        }
    }
}

/// `BOOL ProcessPrng(PBYTE pbData, SIZE_T cbData)`: always TRUE (Learn).
/// `cbData` 0 touches nothing. An unwritable buffer raises
/// `STATUS_ACCESS_VIOLATION`, as Windows faults; any other device failure
/// ends the process, since the call may not fail (D737).
#[unsafe(no_mangle)]
pub extern "system" fn ProcessPrng(data: Ptr, len: Ptr) -> u32 {
    let data = nt_types::wide(data);
    let len = nt_types::wide(len);
    if len == 0 {
        return 1;
    }
    let dev = match device() {
        Ok(d) => d,
        Err(_) => guest_common::rt::fail_fast(NtStatus::STACK_BUFFER_OVERRUN),
    };
    for (off, n) in random::requests_sized(len) {
        let mut iosb = IoStatusBlock::default();
        let st = im::NtDeviceIoControlFile(
            dev,
            0,
            0,
            0,
            ptr::addr_of(&mut iosb),
            random::IOCTL_KSEC_RNG,
            0,
            0,
            data.wrapping_add(off),
            n,
        );
        if st == NtStatus::ACCESS_VIOLATION.to_raw() {
            im::RtlRaiseStatus(st);
        }
        if st != NtStatus::SUCCESS.to_raw() {
            guest_common::rt::fail_fast(NtStatus::STACK_BUFFER_OVERRUN);
        }
    }
    1
}
