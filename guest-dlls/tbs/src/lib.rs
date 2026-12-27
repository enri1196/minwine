//! Our tbs.dll (M11, D955, D1420): TPM Base Services over the host's TPM 2.0.
//!
//! A context is an open `\Device\TPM`, which the NT layer opens on the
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

extern crate alloc;

mod context;
mod device;
mod imports;

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use nt_types::NtStatus;
use nt_types::tpm::MAX_BUFFER;
use tbs_core::{LogAnswer, result};

use crate::context::{Call, HContext, Refused};
use crate::device::Device;
use crate::imports::HeapBlock;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

/// A `TBS_RESULT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct TbsResult(u32);

impl TbsResult {
    const SUCCESS: TbsResult = TbsResult(result::SUCCESS);
    const INTERNAL_ERROR: TbsResult = TbsResult(result::INTERNAL_ERROR);
    const BAD_PARAMETER: TbsResult = TbsResult(result::BAD_PARAMETER);
    const INVALID_OUTPUT_POINTER: TbsResult = TbsResult(result::INVALID_OUTPUT_POINTER);
    const INVALID_CONTEXT: TbsResult = TbsResult(result::INVALID_CONTEXT);
    const TOO_MANY_TBS_CONTEXTS: TbsResult = TbsResult(result::TOO_MANY_TBS_CONTEXTS);
    const TPM_NOT_FOUND: TbsResult = TbsResult(result::TPM_NOT_FOUND);

    /// A device that does not open.
    fn open_failed(status: NtStatus) -> TbsResult {
        TbsResult(tbs_core::open_failed(status))
    }

    /// A request that the open device refuses.
    fn command_failed(status: NtStatus) -> TbsResult {
        TbsResult(tbs_core::command_failed(status))
    }
}

fn answer(r: Result<(), TbsResult>) -> TbsResult {
    r.map_or_else(|e| e, |()| TbsResult::SUCCESS)
}

/// `TBS_CONTEXT_PARAMS2`; `TBS_CONTEXT_PARAMS`, version 1's, ends before
/// the bits.
#[repr(C)]
pub struct ContextParams {
    version: u32,
    bits: u32,
}

/// `TPM_DEVICE_INFO`: the bytes that `tbs_core::device_info` gives.
type DeviceInfo = [u8; tbs_core::DEVICE_INFO_SIZE as usize];

/// `TBS_RESULT Tbsi_Context_Create(PCTBS_CONTEXT_PARAMS pContextParams,
/// PTBS_HCONTEXT phContext)`: a context on a TPM of a version the
/// parameters ask for, else `TBS_E_TPM_NOT_FOUND` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn Tbsi_Context_Create(params: GuestPtr<ContextParams>, out: GuestPtr<HContext>) -> TbsResult {
    let create = || {
        if params.is_null() {
            return Err(TbsResult::BAD_PARAMETER);
        }
        if out.is_null() {
            return Err(TbsResult::INVALID_OUTPUT_POINTER);
        }
        let version = field!(params, ContextParams.version).read();
        let has_bits = version == tbs_core::TPM_VERSION_20;
        let bits = if has_bits { field!(params, ContextParams.bits).read() } else { 0 };
        // Without a TPM that is the answer, whatever version is asked for (native
        // run L1, D1423).
        let device = Device::open().map_err(TbsResult::open_failed)?;
        let wanted = tbs_core::wanted(version, bits).map_err(TbsResult)?;
        if !device.info().is_ok_and(|i| wanted.accepts(i.version)) {
            return Err(TbsResult::TPM_NOT_FOUND);
        }
        let context = context::open(device).map_err(|e| match e {
            Refused::NoMemory => TbsResult::INTERNAL_ERROR,
            Refused::TooMany => TbsResult::TOO_MANY_TBS_CONTEXTS,
        })?;
        out.cast().write(context.raw());
        Ok(())
    };
    answer(create())
}

/// `TBS_RESULT Tbsip_Context_Close(TBS_HCONTEXT hContext)`: the context's
/// device closed, which flushes its objects, once no call uses it;
/// `TBS_E_INVALID_CONTEXT` for anything else (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn Tbsip_Context_Close(context: HContext) -> TbsResult {
    if context::close(context) { TbsResult::SUCCESS } else { TbsResult::INVALID_CONTEXT }
}

/// `TBS_RESULT Tbsi_GetDeviceInfo(UINT32 Size, PVOID Info)`: the
/// `TPM_DEVICE_INFO` record of the TPM, or `TBS_E_TPM_NOT_FOUND` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn Tbsi_GetDeviceInfo(size: u32, out: GuestPtr<DeviceInfo>) -> TbsResult {
    let get = || {
        tbs_core::device_info_check(size, !out.is_null()).map_err(TbsResult)?;
        let device = Device::open().map_err(TbsResult::open_failed)?;
        let info = device.info().map_err(TbsResult::command_failed)?;
        drop(device);
        ptr::write_bytes(out.cast(), &tbs_core::device_info(info.version, info.interface, info.revision));
        Ok(())
    };
    answer(get())
}

/// `TBS_RESULT Tbsi_Get_TCG_Log(TBS_HCONTEXT hContext, PBYTE pOutputBuf,
/// PUINT32 pOutputBufLen)`: the firmware's event log, or its size for a
/// zero-length request; `*pOutputBufLen` is left alone on failure (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn Tbsi_Get_TCG_Log(context: HContext, out: GuestPtr<u8>, length: GuestPtr<u32>) -> TbsResult {
    let get = || {
        if !context::is_open(context) {
            return Err(TbsResult::INVALID_CONTEXT);
        }
        if length.is_null() {
            return Err(TbsResult::BAD_PARAMETER);
        }
        let given = length.read();
        let call = Call::begin(context).ok_or(TbsResult::INVALID_CONTEXT)?;
        let info = call.info().map_err(TbsResult::command_failed)?;
        let got = match tbs_core::log_answer(!out.is_null(), given, Some(info.log_length)) {
            LogAnswer::Size(n) => n,
            LogAnswer::Copy(n) => call.log(GuestSlice::new(out, n as usize)).map_err(|status| match status {
                NtStatus::NOT_FOUND => TbsResult::INTERNAL_ERROR,
                status => TbsResult::command_failed(status),
            })?,
            LogAnswer::Fail(e) => return Err(TbsResult(e)),
        };
        drop(call);
        length.write(got);
        Ok(())
    };
    answer(get())
}

/// `TBS_RESULT Tbsip_Submit_Command(TBS_HCONTEXT hContext, TBS_COMMAND_LOCALITY
/// Locality, TBS_COMMAND_PRIORITY Priority, PCBYTE pabCommand, UINT32
/// cbCommand, PBYTE pabResult, PUINT32 pcbResult)`: the command sent to the
/// TPM and its response copied back; a buffer too small for it is
/// `TBS_E_INSUFFICIENT_BUFFER` with `*pcbResult` the size needed (Learn).
/// `*pcbResult` is read before the command is sent.
#[unsafe(no_mangle)]
pub extern "system" fn Tbsip_Submit_Command(
    context: HContext,
    locality: u32,
    priority: u32,
    command: GuestPtr<u8>,
    command_length: u32,
    out: GuestPtr<u8>,
    out_length: GuestPtr<u32>,
) -> TbsResult {
    let submit = || {
        if !context::is_open(context) {
            return Err(TbsResult::INVALID_CONTEXT);
        }
        tbs_core::submit_check(
            locality,
            priority,
            !command.is_null(),
            command_length,
            MAX_BUFFER as u32,
            !out.is_null(),
            !out_length.is_null(),
        )
        .map_err(TbsResult)?;
        let given = out_length.read();
        let staging = HeapBlock::new(MAX_BUFFER as u64).ok_or(TbsResult::INTERNAL_ERROR)?;
        let response = GuestSlice::new(GuestPtr::new(staging.addr()), MAX_BUFFER);
        let call = Call::begin(context).ok_or(TbsResult::INVALID_CONTEXT)?;
        let sent = call.submit(GuestSlice::new(command, command_length as usize), response);
        drop(call);
        match tbs_core::submit_answer(sent.map_err(TbsResult::command_failed)?, given) {
            Ok(n) => {
                ptr::copy(out.addr(), staging.addr(), u64::from(n));
                out_length.write(n);
                Ok(())
            }
            Err((e, need)) => {
                out_length.write(need);
                Err(TbsResult(e))
            }
        }
    };
    answer(submit())
}
