//! The program's image file, read through a mapping (D1440).
//!
//! A read would move the file pointer, which belongs to the program: its other
//! threads may be reading with it, and so may a second call here.

use core::cell::{OnceCell, RefCell};

use guest_common::handle::{FileHandle, Handle};
use guest_common::ptr::{GuestPtr, last_error, read_bytes_into, set_last_error};
use pe_core::certificates as certs;

use crate::imports as k;

const PAGE_READONLY: u32 = 2;
const FILE_MAP_READ: u32 = 4;
const CURRENT_PROCESS: Handle = Handle::from_wide(u64::MAX);
/// A view starts at a multiple of this (the allocation granularity).
const GRANULARITY: u64 = 1 << 16;
/// The most that one view shows: the headers take one, and most tables another.
const VIEW: u64 = 1 << 20;

/// A section, closed when dropped.
struct Section(Handle);

impl Section {
    /// `file`'s contents. `None` if it cannot be read: a handle for overlapped
    /// I/O is one that `ReadFile` refuses without an `OVERLAPPED`, and Windows
    /// reads with it (D884).
    fn of(file: FileHandle) -> Option<Section> {
        let mut got = 0u32;
        if k::ReadFile(file, GuestPtr::null(), 0, GuestPtr::of(&mut got), 0) == 0 {
            return None;
        }
        // A mapping sets the last error, to 0 when it succeeds; the function
        // that this reads for does not (inferred).
        let before = last_error();
        let h = k::CreateFileMappingW(file, 0, PAGE_READONLY, 0, 0, GuestPtr::null());
        set_last_error(before);
        (!h.is_null()).then(|| Section(h))
    }
}

impl Drop for Section {
    fn drop(&mut self) {
        k::CloseHandle(self.0);
    }
}

/// A mapped part of the file, unmapped when dropped.
struct View {
    at: u64,
    len: u64,
    start: GuestPtr<u8>,
}

impl View {
    /// The part around offset `at` of a file of `size` bytes.
    fn of(section: &Section, at: u64, size: u64) -> Option<View> {
        let at = at / GRANULARITY * GRANULARITY;
        let len = (size - at).min(VIEW);
        let start = k::MapViewOfFile(section.0, FILE_MAP_READ, (at >> 32) as u32, at as u32, len);
        (!start.is_null()).then(|| View { at, len, start })
    }

    /// The bytes from offset `at` that this part shows.
    fn from(&self, at: u64) -> Option<(GuestPtr<u8>, u64)> {
        let skipped = at.checked_sub(self.at).filter(|&n| n < self.len)?;
        Some((self.start.add(skipped as usize), self.len - skipped))
    }
}

impl Drop for View {
    fn drop(&mut self) {
        k::UnmapViewOfFile(self.start);
    }
}

/// A file as it was when it was opened here: its size is asked once. Nothing is
/// mapped before the first read.
pub struct Image {
    file: FileHandle,
    size: u64,
    section: OnceCell<Option<Section>>,
    view: RefCell<Option<View>>,
}

impl Image {
    /// `None` when `file` is no file (a closed or a bad handle).
    pub fn open(file: FileHandle) -> Option<Image> {
        let mut size = 0u64;
        (k::GetFileSizeEx(file, GuestPtr::of(&mut size)) != 0).then(|| Image {
            file,
            size,
            section: OnceCell::new(),
            view: RefCell::new(None),
        })
    }

    /// Hand the `len` bytes from offset `at` to `each`, part by part; false on
    /// the first that cannot be had, or that `each` refuses.
    fn parts(&self, mut at: u64, len: u64, mut each: impl FnMut(GuestPtr<u8>, usize) -> bool) -> bool {
        if at.checked_add(len).is_none_or(|end| end > self.size) {
            return false;
        }
        let Some(section) = self.section.get_or_init(|| Section::of(self.file)) else { return false };
        let mut view = self.view.borrow_mut();
        let end = at + len;
        while at < end {
            let Some((part, room)) = view.as_ref().and_then(|v| v.from(at)) else {
                *view = View::of(section, at, self.size);
                if view.is_none() {
                    return false;
                }
                continue;
            };
            let n = room.min(end - at);
            if !each(part, n as usize) {
                return false;
            }
            at += n;
        }
        true
    }

    /// Copy the `len` bytes from offset `at` to the program's `out`; false if
    /// they cannot be read, or `out` not written.
    pub fn copy_to(&self, at: u64, out: GuestPtr<u8>, len: u64) -> bool {
        let mut done = 0;
        self.parts(at, len, |part, n| {
            let copied = copy(part, out.add(done), n);
            done += n;
            copied
        })
    }
}

impl certs::File for Image {
    fn size(&self) -> Option<u64> {
        Some(self.size)
    }

    fn read_at(&self, at: u64, buf: &mut [u8]) -> bool {
        let mut done = 0;
        self.parts(at, buf.len() as u64, |part, n| {
            read_bytes_into(part, &mut buf[done..done + n]);
            done += n;
            true
        })
    }
}

/// Copy `len` bytes to the program's memory; false if it cannot be written. A
/// plain write would fault, and leave this call with the file still mapped.
fn copy(from: GuestPtr<u8>, to: GuestPtr<u8>, len: usize) -> bool {
    k::ReadProcessMemory(CURRENT_PROCESS, from, to, len as u64, GuestPtr::null()) != 0
}

/// Write `v` to the program's `to` in the same way.
pub fn put(mut v: u32, to: GuestPtr<u32>) -> bool {
    copy(GuestPtr::of(&mut v).cast(), to.cast(), size_of::<u32>())
}
