//! `\Device\TPM`: the requests to it, and the owner of an open one.

use core::ops::Deref;

use guest_common::handle::Handle;
use guest_common::ptr::{GuestPtr, GuestSlice};
use nt_types::NtStatus;
use nt_types::abi::{BuffPtr, IoStatusBlock, ObjectAttributes, UnicodeString};
use nt_types::tpm::{info, ioctl};

use crate::imports as im;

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

/// What the device says of the host's TPM.
#[derive(Clone, Copy, Debug)]
pub struct Info {
    pub version: u32,
    pub interface: u32,
    pub revision: u32,
    /// The size of the firmware's event log in bytes, 0 for none.
    pub log_length: u32,
}

/// An open `\Device\TPM`, which someone else closes.
#[derive(Clone, Copy, Debug)]
pub struct Tpm(Handle);

const NONE: GuestSlice<u8> = GuestSlice::new(GuestPtr::null(), 0);

impl Tpm {
    /// One request; the bytes it wrote to `output`.
    fn request(self, code: u32, input: GuestSlice<u8>, output: GuestSlice<u8>) -> Result<u32, NtStatus> {
        let mut iosb = IoStatusBlock::default();
        let status = im::NtDeviceIoControlFile(
            self.0,
            Handle::NULL,
            0,
            0,
            GuestPtr::of(&mut iosb),
            code,
            input.ptr(),
            input.len() as u32,
            output.ptr(),
            output.len() as u32,
        );
        if status == NtStatus::SUCCESS { Ok(nt_types::wide(iosb.information) as u32) } else { Err(status) }
    }

    pub fn info(self) -> Result<Info, NtStatus> {
        let mut b = [0u8; info::SIZE];
        self.request(ioctl::INFO, NONE, GuestPtr::of(&mut b).into())?;
        let word = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        Ok(Info {
            version: word(info::VERSION),
            interface: word(info::INTERFACE),
            revision: word(info::REVISION),
            log_length: word(info::LOG_LENGTH),
        })
    }

    /// The firmware's event log into `out`; its length.
    pub fn log(self, out: GuestSlice<u8>) -> Result<u32, NtStatus> {
        self.request(ioctl::LOG, NONE, out)
    }

    /// `command` sent, and the response into `response`; its length.
    pub fn submit(self, command: GuestSlice<u8>, response: GuestSlice<u8>) -> Result<u32, NtStatus> {
        self.request(ioctl::SUBMIT, command, response)
    }
}

/// An open `\Device\TPM` that closes when it is dropped, which flushes the
/// TPM's objects made through it.
#[derive(Debug)]
pub struct Device(Tpm);

impl Device {
    /// The host's TPM, or the status why there is none.
    pub fn open() -> Result<Device, NtStatus> {
        let mut name = UnicodeString::counted(BuffPtr::of(&TPM_DEVICE), TPM_DEVICE.len());
        let mut oa = ObjectAttributes::new(GuestPtr::of(&mut name).addr(), OBJ_CASE_INSENSITIVE);
        let mut iosb = IoStatusBlock::default();
        let mut h = Handle::NULL;
        let status = im::NtOpenFile(
            GuestPtr::of(&mut h),
            READ_WRITE_SYNC,
            GuestPtr::of(&mut oa),
            GuestPtr::of(&mut iosb),
            FILE_SHARE_READ_WRITE,
            FILE_SYNCHRONOUS_IO_NONALERT,
        );
        if status == NtStatus::SUCCESS { Ok(Device(Tpm(h))) } else { Err(status) }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        im::NtClose(self.0.0);
    }
}

impl Deref for Device {
    type Target = Tpm;
    fn deref(&self) -> &Tpm {
        &self.0
    }
}
