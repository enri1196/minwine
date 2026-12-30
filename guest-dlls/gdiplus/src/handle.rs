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
    /// `HRGN`.
    HRgn;
    /// `HICON`.
    HIcon;
    /// `HWND`.
    Hwnd;
}

const GENERIC_READ: u32 = 0x8000_0000;
const FILE_SHARE_READ: u32 = 1;
const OPEN_EXISTING: u32 = 3;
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

    /// The memory device context `dc`, which [`into_dc`](Self::into_dc) gave.
    pub fn of(dc: HDc) -> MemoryDc {
        MemoryDc(dc)
    }

    pub fn dc(&self) -> HDc {
        self.0
    }

    /// The device context, which stays.
    pub fn into_dc(self) -> HDc {
        core::mem::ManuallyDrop::new(self).0
    }
}

impl Drop for MemoryDc {
    fn drop(&mut self) {
        if !self.0.is_null() {
            im::DeleteDC(self.0);
        }
    }
}

/// A region of gdiplus's own, deleted when dropped.
pub struct OwnRgn(HRgn);

impl OwnRgn {
    /// The region `rgn`, which was just made.
    pub fn new(rgn: HRgn) -> Result<OwnRgn, Status> {
        if rgn.is_null() { Err(Status::OutOfMemory) } else { Ok(OwnRgn(rgn)) }
    }

    pub fn rgn(&self) -> HRgn {
        self.0
    }

    pub fn into_rgn(self) -> HRgn {
        core::mem::ManuallyDrop::new(self).0
    }
}

impl Drop for OwnRgn {
    fn drop(&mut self) {
        im::DeleteObject(Handle::from_wide(self.0.wide()));
    }
}

/// A bitmap of gdiplus's own, deleted when dropped.
pub struct OwnBitmap(HBitmap);

impl OwnBitmap {
    pub fn new(bitmap: HBitmap) -> Option<OwnBitmap> {
        (!bitmap.is_null()).then_some(OwnBitmap(bitmap))
    }

    pub fn bitmap(&self) -> HBitmap {
        self.0
    }

    pub fn into_bitmap(self) -> HBitmap {
        core::mem::ManuallyDrop::new(self).0
    }
}

impl Drop for OwnBitmap {
    fn drop(&mut self) {
        im::DeleteObject(Handle::from_wide(self.0.wide()));
    }
}

/// A file being read, closed when dropped.
pub struct OldFile(Handle);

impl OldFile {
    pub fn open(name: GuestPtr<u16>) -> Result<OldFile, Status> {
        let file =
            im::CreateFileW(name, GENERIC_READ, FILE_SHARE_READ, GuestPtr::null(), OPEN_EXISTING, 0, Handle::NULL);
        // Learn: an unreadable file is FileNotFound, whatever the reason
        // (inferred).
        if file == INVALID_HANDLE_VALUE { Err(Status::FileNotFound) } else { Ok(OldFile(file)) }
    }

    pub fn len(&self) -> Result<u64, Status> {
        let mut len = 0u64;
        if im::GetFileSizeEx(self.0, GuestPtr::of(&mut len)) == 0 { Err(Status::Win32Error) } else { Ok(len) }
    }

    /// Read `len` bytes to `to`.
    pub fn read(&self, to: GuestPtr<u8>, len: u32) -> Result<(), Status> {
        let mut read = 0u32;
        let ok = im::ReadFile(self.0, to, len, GuestPtr::of(&mut read), GuestPtr::null()) != 0;
        if ok && read == len { Ok(()) } else { Err(Status::Win32Error) }
    }
}

impl Drop for OldFile {
    fn drop(&mut self) {
        im::CloseHandle(self.0);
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
