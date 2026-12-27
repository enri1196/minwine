//! The handles gdiplus uses, each as a type of its own (D1356), and the owners
//! of what it opens itself.

use guest_common::handle::Handle;

use crate::imports as im;
use crate::ptr::{self, GuestPtr};
use crate::status::Status;

guest_common::handle_types! {
    /// `HDC`.
    HDc;
    /// `HBITMAP`.
    HBitmap;
    /// `HPALETTE`.
    HPalette;
}

const GENERIC_WRITE: u32 = 0x4000_0000;
const CREATE_ALWAYS: u32 = 2;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const INVALID_HANDLE_VALUE: Handle = Handle::from_wide(u64::MAX);

/// A memory device context, deleted when dropped; a NULL one without memory.
pub struct MemoryDc(HDc);

impl MemoryDc {
    pub fn new() -> MemoryDc {
        MemoryDc(im::CreateCompatibleDC(HDc::NULL))
    }

    pub fn dc(&self) -> HDc {
        self.0
    }
}

impl Drop for MemoryDc {
    fn drop(&mut self) {
        if !self.0.is_null() {
            im::DeleteDC(self.0);
        }
    }
}

/// A file being written, closed when dropped. The last error stays that of
/// what failed.
pub struct NewFile(Handle);

impl NewFile {
    /// The file `name`, empty, in place of one that is there.
    pub fn create(name: GuestPtr<u16>) -> Result<NewFile, Status> {
        let file = im::CreateFileW(
            name,
            GENERIC_WRITE,
            0,
            GuestPtr::null(),
            CREATE_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            Handle::NULL,
        );
        if file == INVALID_HANDLE_VALUE { Err(Status::Win32Error) } else { Ok(NewFile(file)) }
    }

    /// Write the `len` bytes at `bytes`.
    pub fn write(&self, bytes: GuestPtr<u8>, len: u32) -> Result<(), Status> {
        let mut written = 0u32;
        let ok = im::WriteFile(self.0, bytes, len, GuestPtr::of(&mut written), GuestPtr::null()) != 0;
        if ok && written == len { Ok(()) } else { Err(Status::Win32Error) }
    }
}

impl Drop for NewFile {
    fn drop(&mut self) {
        let error = ptr::last_error();
        im::CloseHandle(self.0);
        ptr::set_last_error(error);
    }
}
