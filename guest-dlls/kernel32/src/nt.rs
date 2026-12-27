//! NT paths and the objects of ntdll that kernel32's functions open (D1304).

use nt_types::NtStatus;
use nt_types::abi::{IoStatusBlock, ObjectAttributes, UnicodeString};
use nt_types::file::{access as acc, options as opt, share};

use crate::handle::{FileHandle, Handle};
use crate::imports;
use crate::owned::Owned;
use crate::ptr::{FnPtr, GuestPtr, GuestSlice};

pub const OBJ_INHERIT: u32 = 2;
pub const OBJ_CASE_INSENSITIVE: u32 = 0x40;

/// `NtCurrentProcess()`.
pub const CURRENT_PROCESS: Handle = Handle::from_wide(u64::MAX);

/// `PIO_APC_ROUTINE`: what runs when an operation ends; kernel32 has none.
pub type IoApc = extern "system" fn(nt_types::Ptr, GuestPtr<IoStatusBlock>, u32);

/// `Ok` for a success, else the status itself.
pub fn success(status: NtStatus) -> Result<(), NtStatus> {
    if status.is_success() { Ok(()) } else { Err(status) }
}

/// An NT path from a DOS one, freed on drop.
pub struct NtPath(UnicodeString);

impl NtPath {
    /// The NT path of the NUL-terminated DOS path at `dos`, or the status.
    pub fn new(dos: GuestPtr<u16>) -> Result<NtPath, NtStatus> {
        if dos.is_null() {
            return Err(NtStatus::OBJECT_NAME_INVALID);
        }
        let mut path = UnicodeString::default();
        let at = GuestPtr::of(&mut path);
        let status = imports::RtlDosPathNameToNtPathName_U_WithStatus(dos, at, GuestPtr::null(), GuestPtr::null());
        // Only a success gives something to free.
        if status == NtStatus::SUCCESS { Ok(NtPath(path)) } else { Err(status) }
    }

    /// The attributes that name the path's object.
    pub fn attributes(&mut self) -> ObjectAttributes {
        ObjectAttributes::new(GuestPtr::of(&mut self.0).addr(), OBJ_CASE_INSENSITIVE)
    }

    /// The path itself.
    pub fn text(&self) -> GuestSlice<u16> {
        GuestSlice::new(self.0.buffer.into(), usize::from(self.0.length) / 2)
    }
}

impl Drop for NtPath {
    fn drop(&mut self) {
        imports::RtlFreeUnicodeString(GuestPtr::of(&mut self.0));
    }
}

/// Open the directory at the DOS path `path`.
pub fn directory(path: GuestPtr<u16>, access: u32, options: u32) -> Result<Owned, NtStatus> {
    let mut path = NtPath::new(path)?;
    let mut attributes = path.attributes();
    let (mut h, mut iosb) = (Handle::NULL, IoStatusBlock::default());
    let options =
        options | opt::FILE_DIRECTORY_FILE | opt::FILE_OPEN_FOR_BACKUP_INTENT | opt::FILE_SYNCHRONOUS_IO_NONALERT;
    success(imports::NtOpenFile(
        GuestPtr::of(&mut h),
        access | acc::SYNCHRONIZE,
        GuestPtr::of(&mut attributes),
        GuestPtr::of(&mut iosb),
        share::VALID,
        options,
    ))?;
    Owned::new(h).map_err(|_| NtStatus::INVALID_HANDLE)
}

/// Send the control `code` with `input`; what it answers goes to `output`.
pub fn control(file: FileHandle, code: u32, input: GuestSlice<u8>, output: GuestSlice<u8>) -> NtStatus {
    let mut iosb = IoStatusBlock::default();
    imports::NtFsControlFile(
        file,
        Handle::NULL,
        FnPtr::null(),
        0,
        GuestPtr::of(&mut iosb),
        code,
        input.ptr(),
        input.len() as u32,
        output.ptr(),
        output.len() as u32,
    )
}
