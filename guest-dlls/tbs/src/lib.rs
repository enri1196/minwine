//! Our tbs.dll (M11, D955): TPM Base Services over the host's TPM 2.0.
//!
//! A context is a handle to `\Device\TPM`, which the NT layer opens on the
//! host's resource manager (`/dev/tpmrm0`), so each context has its own
//! session space and closing it flushes the context's objects, as Learn
//! says of `Tbsip_Context_Close`. Commands go to the TPM as they are.
//!
//! When the host's TPM cannot be used (none, or this user may not open it
//! or its event log), the device does not open and every call that needs
//! the TPM answers `TBS_E_TPM_NOT_FOUND`: the answer of a Windows PC
//! without a TPM. Nothing is invented.
//!
//! The codes and their documented cases are Learn's; the rules in
//! `tbs_core` that Learn does not state are D955's, inferred (no native
//! run observed tbs.dll).

#![no_std]
#![allow(non_snake_case)]

mod imports;

use guest_common::ptr;
use guest_common::sync::SpinLock;
use imports as im;
use nt_types::NtStatus;
use nt_types::abi::{BuffPtr, IoStatusBlock, ObjectAttributes, UnicodeString};
use nt_types::tpm::{MAX_BUFFER, info, ioctl};
use nt_types::{Ptr, SPtr};
use tbs_core::{LogAnswer, result};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const OBJ_CASE_INSENSITIVE: u32 = 0x40;
/// `FILE_READ_DATA | FILE_WRITE_DATA | SYNCHRONIZE`.
const READ_WRITE_SYNC: u32 = 0x0010_0003;
const FILE_SHARE_READ_WRITE: u32 = 0x3;
const FILE_SYNCHRONOUS_IO_NONALERT: u32 = 0x20;

/// `\Device\TPM` as UTF-16.
static TPM_DEVICE: [u16; 11] = {
    let b = nt_types::tpm::DEVICE.as_bytes();
    let mut out = [0u16; 11];
    let mut i = 0;
    while i < 11 {
        out[i] = b[i] as u16;
        i += 1;
    }
    out
};

/// The most open contexts (inferred: Learn names
/// `TBS_E_TOO_MANY_TBS_CONTEXTS` without a number).
const CONTEXTS: usize = 64;
/// `TBS_HCONTEXT` values are this tag and the slot plus one (opaque to
/// the caller; never 0).
const TAG: u64 = 0x7B50_0000;

/// The contexts' device handles; 0 for a free slot.
static TABLE: SpinLock<[u64; CONTEXTS]> = SpinLock::new([0; CONTEXTS]);

/// The device handle of context `h`.
fn device_of(h: u64) -> Option<u64> {
    let slot = h.checked_sub(TAG + 1).filter(|&s| s < CONTEXTS as u64)? as usize;
    Some(TABLE.lock()[slot]).filter(|&d| d != 0)
}

/// Open `\Device\TPM`: the host's TPM, or the status why there is none.
fn open() -> Result<u64, NtStatus> {
    let mut name = UnicodeString::counted(BuffPtr::of(&TPM_DEVICE), TPM_DEVICE.len());
    let mut oa = ObjectAttributes::new(ptr::addr_of(&mut name), OBJ_CASE_INSENSITIVE);
    let mut iosb = IoStatusBlock::default();
    let mut h = 0u64;
    let st = im::NtOpenFile(
        ptr::addr_of(&mut h),
        READ_WRITE_SYNC,
        ptr::addr_of(&mut oa),
        ptr::addr_of(&mut iosb),
        FILE_SHARE_READ_WRITE,
        FILE_SYNCHRONOUS_IO_NONALERT,
    );
    if st != NtStatus::SUCCESS.to_raw() { Err(NtStatus(st)) } else { Ok(h) }
}

/// One device request into `output`; the bytes it wrote, or the status.
fn control(dev: u64, code: u32, input: u64, input_len: u32, output: u64, output_len: u32) -> Result<u32, NtStatus> {
    let mut iosb = IoStatusBlock::default();
    let st =
        im::NtDeviceIoControlFile(dev, 0, 0, 0, ptr::addr_of(&mut iosb), code, input, input_len, output, output_len);
    if st != NtStatus::SUCCESS.to_raw() {
        return Err(NtStatus(st));
    }
    Ok(nt_types::wide(iosb.information) as u32)
}

/// The device's information record: (TPM version, interface type,
/// revision, log length).
fn device_info(dev: u64) -> Result<[u32; 4], NtStatus> {
    let mut b = [0u8; info::SIZE];
    control(dev, ioctl::INFO, 0, 0, ptr::addr_of(&mut b) as u64, info::SIZE as u32)?;
    let w = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    Ok([w(info::VERSION), w(info::INTERFACE), w(info::REVISION), w(info::LOG_LENGTH)])
}

/// `TBS_RESULT Tbsi_Context_Create(PCTBS_CONTEXT_PARAMS pContextParams,
/// PTBS_HCONTEXT phContext)`: a context on a TPM of a version the
/// parameters ask for, else `TBS_E_TPM_NOT_FOUND` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn Tbsi_Context_Create(params: Ptr, out: Ptr) -> u32 {
    let params = nt_types::wide(params);
    let out = nt_types::wide(out);
    if params == 0 {
        return result::BAD_PARAMETER;
    }
    if out == 0 {
        return result::INVALID_OUTPUT_POINTER;
    }
    let version = ptr::read_u32(params);
    // `TBS_CONTEXT_PARAMS2`: the version, then the bits.
    let bits = if version == tbs_core::TPM_VERSION_20 { ptr::GuestPtr::<u32>::new(params).add(1).read() } else { 0 };
    let wanted = match tbs_core::wanted(version, bits) {
        Ok(w) => w,
        Err(e) => return e,
    };
    let dev = match open() {
        Ok(d) => d,
        Err(s) => return tbs_core::open_failed(s),
    };
    let matches = device_info(dev).is_ok_and(|i| wanted.accepts(i[0]));
    if !matches {
        im::NtClose(dev);
        return result::TPM_NOT_FOUND;
    }
    let slot = {
        let mut t = TABLE.lock();
        let free = t.iter().position(|&d| d == 0);
        if let Some(s) = free {
            t[s] = dev;
        }
        free
    };
    let Some(slot) = slot else {
        im::NtClose(dev);
        return result::TOO_MANY_TBS_CONTEXTS;
    };
    ptr::write_ptr(out, TAG + 1 + slot as u64);
    result::SUCCESS
}

/// `TBS_RESULT Tbsip_Context_Close(TBS_HCONTEXT hContext)`: the context's
/// device handle closed, which flushes its objects; `TBS_E_INVALID_CONTEXT`
/// for anything else (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn Tbsip_Context_Close(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    let dev = {
        let Some(slot) = h.checked_sub(TAG + 1).filter(|&s| s < CONTEXTS as u64) else {
            return result::INVALID_CONTEXT;
        };
        let mut t = TABLE.lock();
        core::mem::take(&mut t[slot as usize])
    };
    if dev == 0 {
        return result::INVALID_CONTEXT;
    }
    im::NtClose(dev);
    result::SUCCESS
}

/// `TBS_RESULT Tbsi_GetDeviceInfo(UINT32 Size, PVOID Info)`: the
/// `TPM_DEVICE_INFO` record of the TPM, or `TBS_E_TPM_NOT_FOUND` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn Tbsi_GetDeviceInfo(size: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if let Err(e) = tbs_core::device_info_check(size, out != 0) {
        return e;
    }
    let dev = match open() {
        Ok(d) => d,
        Err(s) => return tbs_core::open_failed(s),
    };
    let i = device_info(dev);
    im::NtClose(dev);
    match i {
        Ok([version, interface, revision, _]) => {
            ptr::write_bytes(ptr::GuestPtr::new(out), &tbs_core::device_info(version, interface, revision));
            result::SUCCESS
        }
        Err(s) => tbs_core::command_failed(s),
    }
}

/// `TBS_RESULT Tbsi_Get_TCG_Log(TBS_HCONTEXT hContext, PBYTE pOutputBuf,
/// PUINT32 pOutputBufLen)`: the firmware's event log, or its size for a
/// zero-length request; `*pOutputBufLen` is left alone on failure (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn Tbsi_Get_TCG_Log(h: SPtr, buf: Ptr, len_ptr: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buf = nt_types::wide(buf);
    let len_ptr = nt_types::wide(len_ptr);
    let Some(dev) = device_of(h) else { return result::INVALID_CONTEXT };
    if len_ptr == 0 {
        return result::BAD_PARAMETER;
    }
    let given = ptr::read_u32(len_ptr);
    let log = match device_info(dev) {
        Ok(i) => i[3],
        Err(s) => return tbs_core::command_failed(s),
    };
    match tbs_core::log_answer(buf != 0, given, Some(log)) {
        LogAnswer::Size(n) => {
            ptr::write_u32(len_ptr, n);
            result::SUCCESS
        }
        LogAnswer::Copy(n) => match control(dev, ioctl::LOG, 0, 0, buf, n) {
            Ok(got) => {
                ptr::write_u32(len_ptr, got);
                result::SUCCESS
            }
            Err(NtStatus::NOT_FOUND) => result::INTERNAL_ERROR,
            Err(s) => tbs_core::command_failed(s),
        },
        LogAnswer::Fail(e) => e,
    }
}

/// `TBS_RESULT Tbsip_Submit_Command(TBS_HCONTEXT hContext, TBS_COMMAND_LOCALITY
/// Locality, TBS_COMMAND_PRIORITY Priority, PCBYTE pabCommand, UINT32
/// cbCommand, PBYTE pabResult, PUINT32 pcbResult)`: the command sent to the
/// TPM and its response copied back; a buffer too small for it is
/// `TBS_E_INSUFFICIENT_BUFFER` with `*pcbResult` the size needed (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn Tbsip_Submit_Command(
    h: SPtr,
    locality: u32,
    priority: u32,
    command: Ptr,
    command_len: u32,
    out: Ptr,
    out_len_ptr: Ptr,
) -> u32 {
    let h = nt_types::wide_s(h);
    let command = nt_types::wide(command);
    let out = nt_types::wide(out);
    let out_len_ptr = nt_types::wide(out_len_ptr);
    let Some(dev) = device_of(h) else { return result::INVALID_CONTEXT };
    if let Err(e) = tbs_core::submit_check(
        locality,
        priority,
        command != 0,
        command_len,
        MAX_BUFFER as u32,
        out != 0,
        out_len_ptr != 0,
    ) {
        return e;
    }
    let Some(staging) = im::HeapBlock::new(MAX_BUFFER as u64) else { return result::INTERNAL_ERROR };
    let n = match control(dev, ioctl::SUBMIT, command, command_len, staging.addr(), MAX_BUFFER as u32) {
        Ok(n) => n,
        Err(s) => return tbs_core::command_failed(s),
    };
    match tbs_core::submit_answer(n, ptr::read_u32(out_len_ptr)) {
        Ok(n) => {
            ptr::copy(out, staging.addr(), u64::from(n));
            ptr::write_u32(out_len_ptr, n);
            result::SUCCESS
        }
        Err((e, need)) => {
            ptr::write_u32(out_len_ptr, need);
            e
        }
    }
}
