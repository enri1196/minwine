//! minwine's TPM device (M11, D955): `\Device\TPM`, which tbs.dll opens
//! once per TBS context, and the three codes its handle serves through
//! `NtDeviceIoControlFile`. The device name, the codes and the layout of
//! [`info`] are minwine's own: how Windows' tbs.dll reaches tpm.sys is not
//! observed (inferred). The NT layer opens the host's TPM 2.0 resource
//! manager behind it; a host whose TPM cannot be opened answers the open
//! with an error, and tbs.dll then answers as a PC without a TPM.

/// The device's NT name.
pub const DEVICE: &str = r"\Device\TPM";

/// The most bytes a command or a response has (the Linux resource
/// manager's `TPM_BUFSIZE`).
pub const MAX_BUFFER: usize = 4096;

/// The codes: `CTL_CODE(FILE_DEVICE_UNKNOWN, 0xA00 + n, METHOD_BUFFERED,
/// access)`.
pub mod ioctl {
    const fn code(function: u32, access: u32) -> u32 {
        0x0022_0000 | (access << 14) | (function << 2)
    }
    /// Input: a TPM command. Output: its response, which must fit
    /// ([`MAX_BUFFER`](super::MAX_BUFFER) always does);
    /// `STATUS_BUFFER_TOO_SMALL` otherwise. Read and write access.
    pub const SUBMIT: u32 = code(0xA00, 3);
    /// Output: the [`info`](super::info) record. Any access.
    pub const INFO: u32 = code(0xA01, 0);
    /// Output: the firmware's TCG event log, which must fit (its length is
    /// [`info::LOG_LENGTH`](super::info::LOG_LENGTH));
    /// `STATUS_BUFFER_TOO_SMALL` otherwise, `STATUS_NOT_FOUND` when the
    /// host has none. Read access.
    pub const LOG: u32 = code(0xA02, 1);
}

/// [`ioctl::INFO`]'s record: four little-endian `u32`s.
pub mod info {
    /// `TPM_VERSION_12` (1) or `TPM_VERSION_20` (2); 0 unknown.
    pub const VERSION: usize = 0;
    /// A `TPM_IFTYPE_*` value.
    pub const INTERFACE: usize = 4;
    /// The implementation revision; 0 (Learn: reserved).
    pub const REVISION: usize = 8;
    /// The event log's length in bytes; 0 when the host has none.
    pub const LOG_LENGTH: usize = 12;
    pub const SIZE: usize = 16;
}

/// `tbs.h`'s `TPM_IFTYPE_*`.
pub mod iftype {
    pub const UNKNOWN: u32 = 0;
    pub const TPM_1: u32 = 1;
    pub const TRUSTZONE: u32 = 2;
    pub const HW: u32 = 3;
    pub const EMULATOR: u32 = 4;
    pub const SPB: u32 = 5;
}
