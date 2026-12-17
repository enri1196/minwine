//! tbs.dll's TPM Base Services rules (M11, D955), no_std and without
//! allocation so the guest DLL and the host tests share them.
//!
//! The codes and the documented answers are Microsoft Learn's
//! (`Tbsi_Context_Create`, `Tbsi_GetDeviceInfo`, `Tbsi_Get_TCG_Log`,
//! `Tbsip_Submit_Command`, `Tbsip_Context_Close`, `TPM_DEVICE_INFO`,
//! `TBS_CONTEXT_PARAMS2`). Where Learn names a code but not the case that
//! returns it, the choice here is D955's, inferred: no native run observed
//! tbs.dll.

#![no_std]

use nt_types::NtStatus;

/// `TBS_RESULT` codes (`winerror.h`).
pub mod result {
    pub const SUCCESS: u32 = 0;
    pub const INTERNAL_ERROR: u32 = 0x8028_4001;
    pub const BAD_PARAMETER: u32 = 0x8028_4002;
    pub const INVALID_OUTPUT_POINTER: u32 = 0x8028_4003;
    pub const INVALID_CONTEXT: u32 = 0x8028_4004;
    pub const INSUFFICIENT_BUFFER: u32 = 0x8028_4005;
    pub const IOERROR: u32 = 0x8028_4006;
    pub const INVALID_CONTEXT_PARAM: u32 = 0x8028_4007;
    pub const TOO_MANY_TBS_CONTEXTS: u32 = 0x8028_4009;
    pub const BUFFER_TOO_LARGE: u32 = 0x8028_400E;
    pub const TPM_NOT_FOUND: u32 = 0x8028_400F;
}

/// `TPM_VERSION_12`, `TPM_VERSION_20` (also `TBS_CONTEXT_VERSION_ONE` and
/// `_TWO`).
pub const TPM_VERSION_12: u32 = 1;
pub const TPM_VERSION_20: u32 = 2;

/// `TBS_CONTEXT_PARAMS2`'s bits: `requestRaw`, `includeTpm12`,
/// `includeTpm20`.
pub const REQUEST_RAW: u32 = 1;
pub const INCLUDE_TPM12: u32 = 2;
pub const INCLUDE_TPM20: u32 = 4;

/// `sizeof(TPM_DEVICE_INFO)`: four `UINT32`s.
pub const DEVICE_INFO_SIZE: u32 = 16;

/// `TBS_COMMAND_LOCALITY_ZERO`, the only locality Learn says is
/// supported.
pub const LOCALITY_ZERO: u32 = 0;
/// `TBS_COMMAND_PRIORITY_*`.
pub const PRIORITIES: [u32; 5] = [100, 200, 300, 400, 0x8000_0000];

/// The smallest TPM command: its header (tag, size, code).
pub const COMMAND_HEADER: u32 = 10;

/// The TPM versions a context asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub tpm12: bool,
    pub tpm20: bool,
}

impl Wanted {
    /// Does a TPM of `version` (`TPM_VERSION_*`) satisfy it?
    pub fn accepts(self, version: u32) -> bool {
        (version == TPM_VERSION_12 && self.tpm12) || (version == TPM_VERSION_20 && self.tpm20)
    }
}

/// `Tbsi_Context_Create`'s parameters: `version` and, for version 2, the
/// `TBS_CONTEXT_PARAMS2` bits. Version 1 asks for a TPM 1.2 only (Learn's
/// remarks); any other version is `TBS_E_INVALID_CONTEXT_PARAM`
/// (inferred). The other bits are ignored, `requestRaw` included: every
/// command goes to the TPM as it is (inferred).
pub fn wanted(version: u32, bits: u32) -> Result<Wanted, u32> {
    match version {
        TPM_VERSION_12 => Ok(Wanted { tpm12: true, tpm20: false }),
        TPM_VERSION_20 => Ok(Wanted { tpm12: bits & INCLUDE_TPM12 != 0, tpm20: bits & INCLUDE_TPM20 != 0 }),
        _ => Err(result::INVALID_CONTEXT_PARAM),
    }
}

/// `Tbsi_GetDeviceInfo`'s argument check: a buffer of at least
/// [`DEVICE_INFO_SIZE`] bytes ("large enough to hold four 32-bit
/// values"), else `TBS_E_BAD_PARAMETER`, before the TPM is looked for
/// (inferred order).
pub fn device_info_check(size: u32, has_info: bool) -> Result<(), u32> {
    if !has_info || size < DEVICE_INFO_SIZE { Err(result::BAD_PARAMETER) } else { Ok(()) }
}

/// The `TPM_DEVICE_INFO` record: `structVersion` 1 (Learn's member text
/// says TPM_VERSION_20; the value written is inferred), the TPM's
/// version, its interface type and implementation revision.
pub fn device_info(version: u32, interface: u32, revision: u32) -> [u8; 16] {
    let mut b = [0u8; 16];
    for (i, v) in [1, version, interface, revision].into_iter().enumerate() {
        b[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
    }
    b
}

/// What `Tbsi_Get_TCG_Log` does with a log of `log` bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogAnswer {
    /// Write the length to `*pOutputBufLen` and succeed: a zero-length
    /// request ("Calling ... with a zero length buffer will return the size
    /// of the buffer required").
    Size(u32),
    /// Copy the log and write its length.
    Copy(u32),
    /// Fail with this code, `*pOutputBufLen` untouched ("If the function
    /// fails, this parameter does not receive a value").
    Fail(u32),
}

/// `Tbsi_Get_TCG_Log`'s answer for an output buffer (`has_buffer`) of
/// `given` bytes. A NULL buffer with a nonzero length is
/// `TBS_E_BAD_PARAMETER` (Learn allows NULL only with 0; the code is
/// inferred); a host without a log is `TBS_E_INTERNAL_ERROR` (Learn's note
/// for a platform that gives the OS no log).
pub fn log_answer(has_buffer: bool, given: u32, log: Option<u32>) -> LogAnswer {
    if !has_buffer && given != 0 {
        return LogAnswer::Fail(result::BAD_PARAMETER);
    }
    let Some(len) = log.filter(|&l| l != 0) else { return LogAnswer::Fail(result::INTERNAL_ERROR) };
    if given == 0 {
        LogAnswer::Size(len)
    } else if given < len {
        LogAnswer::Fail(result::INSUFFICIENT_BUFFER)
    } else {
        LogAnswer::Copy(len)
    }
}

/// `Tbsip_Submit_Command`'s argument checks, after the context's
/// (inferred order and codes, D955): locality zero, a documented
/// priority, a command of at least its header, at most `max` bytes
/// (`TBS_E_BUFFER_TOO_LARGE`), and both result pointers
/// (`TBS_E_INVALID_OUTPUT_POINTER`).
pub fn submit_check(
    locality: u32,
    priority: u32,
    has_command: bool,
    command_len: u32,
    max: u32,
    has_result: bool,
    has_result_len: bool,
) -> Result<(), u32> {
    if locality != LOCALITY_ZERO || !PRIORITIES.contains(&priority) || !has_command || command_len < COMMAND_HEADER {
        return Err(result::BAD_PARAMETER);
    }
    if command_len > max {
        return Err(result::BUFFER_TOO_LARGE);
    }
    if !has_result || !has_result_len {
        return Err(result::INVALID_OUTPUT_POINTER);
    }
    Ok(())
}

/// `Tbsip_Submit_Command`'s answer for a response of `len` bytes and a
/// result buffer of `given`: copy it, or `TBS_E_INSUFFICIENT_BUFFER` with
/// `*pcbResult` set to the size needed (Learn).
pub fn submit_answer(len: u32, given: u32) -> Result<u32, (u32, u32)> {
    if len > given { Err((result::INSUFFICIENT_BUFFER, len)) } else { Ok(len) }
}

/// The TBS code of a failed device request: opening the device (no usable
/// TPM: `TBS_E_TPM_NOT_FOUND`, whatever the host's reason), or a command
/// the host could not carry (`TBS_E_IOERROR`).
pub fn open_failed(_status: NtStatus) -> u32 {
    result::TPM_NOT_FOUND
}

pub fn command_failed(status: NtStatus) -> u32 {
    match status {
        NtStatus::INSUFFICIENT_RESOURCES | NtStatus::NO_MEMORY => result::INTERNAL_ERROR,
        _ => result::IOERROR,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_parameters() {
        let one = wanted(1, 0).unwrap();
        assert!(one.accepts(TPM_VERSION_12) && !one.accepts(TPM_VERSION_20), "version 1 is TPM 1.2 only");
        // PsPcSdk.dll's parameters: version 2, includeTpm12 | includeTpm20.
        let both = wanted(2, 6).unwrap();
        assert!(both.accepts(TPM_VERSION_12) && both.accepts(TPM_VERSION_20));
        let twenty = wanted(2, INCLUDE_TPM20 | REQUEST_RAW).unwrap();
        assert!(!twenty.accepts(TPM_VERSION_12) && twenty.accepts(TPM_VERSION_20));
        assert!(!wanted(2, 0).unwrap().accepts(TPM_VERSION_20), "nothing asked for, nothing matches");
        assert_eq!(wanted(0, 4), Err(result::INVALID_CONTEXT_PARAM));
        assert_eq!(wanted(3, 4), Err(result::INVALID_CONTEXT_PARAM));
        assert!(!both.accepts(0), "an unknown TPM version matches nothing");
    }

    #[test]
    fn device_info_record_and_checks() {
        assert_eq!(device_info_check(16, true), Ok(()));
        assert_eq!(device_info_check(15, true), Err(result::BAD_PARAMETER));
        assert_eq!(device_info_check(64, false), Err(result::BAD_PARAMETER));
        let b = device_info(2, 3, 0);
        assert_eq!(b, [1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn the_log_size_protocol() {
        assert_eq!(log_answer(false, 0, Some(1000)), LogAnswer::Size(1000));
        assert_eq!(log_answer(true, 0, Some(1000)), LogAnswer::Size(1000));
        assert_eq!(log_answer(true, 999, Some(1000)), LogAnswer::Fail(result::INSUFFICIENT_BUFFER));
        assert_eq!(log_answer(true, 1000, Some(1000)), LogAnswer::Copy(1000));
        assert_eq!(log_answer(true, 0x40000, Some(1000)), LogAnswer::Copy(1000));
        assert_eq!(log_answer(false, 10, Some(1000)), LogAnswer::Fail(result::BAD_PARAMETER));
        assert_eq!(log_answer(true, 0x40000, None), LogAnswer::Fail(result::INTERNAL_ERROR));
        assert_eq!(log_answer(true, 0x40000, Some(0)), LogAnswer::Fail(result::INTERNAL_ERROR));
    }

    #[test]
    fn submit_checks_and_answers() {
        assert_eq!(submit_check(0, 200, true, 10, 4096, true, true), Ok(()));
        assert_eq!(submit_check(1, 200, true, 10, 4096, true, true), Err(result::BAD_PARAMETER));
        assert_eq!(submit_check(0, 201, true, 10, 4096, true, true), Err(result::BAD_PARAMETER));
        assert_eq!(submit_check(0, 0x8000_0000, true, 10, 4096, true, true), Ok(()));
        assert_eq!(submit_check(0, 100, false, 10, 4096, true, true), Err(result::BAD_PARAMETER));
        assert_eq!(submit_check(0, 100, true, 9, 4096, true, true), Err(result::BAD_PARAMETER));
        assert_eq!(submit_check(0, 100, true, 4097, 4096, true, true), Err(result::BUFFER_TOO_LARGE));
        assert_eq!(submit_check(0, 100, true, 12, 4096, false, true), Err(result::INVALID_OUTPUT_POINTER));
        assert_eq!(submit_check(0, 100, true, 12, 4096, true, false), Err(result::INVALID_OUTPUT_POINTER));
        assert_eq!(submit_answer(10, 4096), Ok(10));
        assert_eq!(submit_answer(30, 20), Err((result::INSUFFICIENT_BUFFER, 30)));
    }

    #[test]
    fn device_failures() {
        for s in [NtStatus::ACCESS_DENIED, NtStatus::OBJECT_NAME_NOT_FOUND, NtStatus::NO_SUCH_DEVICE] {
            assert_eq!(open_failed(s), result::TPM_NOT_FOUND, "no usable TPM, whatever the reason");
        }
        assert_eq!(command_failed(NtStatus::IO_DEVICE_ERROR), result::IOERROR);
        assert_eq!(command_failed(NtStatus::INSUFFICIENT_RESOURCES), result::INTERNAL_ERROR);
    }
}
