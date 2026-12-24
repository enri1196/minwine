//! `SHFileOperationW` and `SHFileOperationA` (D1136): `shell::fileop` over
//! the prefix's files. There is no Recycle Bin: `FOF_ALLOWUNDO` deletes for
//! good, as Windows does on a drive without one, and asks first unless
//! `FOF_NOCONFIRMATION`. There is no progress window, no error box and no
//! name-mapping handle.

use core::mem::size_of;

use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of};
use nt_types::abi::Win32FindDataW;
use nt_types::{Ptr, SPtr};
use shell::fileop::{self, Answer, Disk, Entry, Question};
use shell::known::{self, PathBuf};

use crate::imports as k;
use crate::terminated;

nt_types::abi_struct! {
    #[layout(size = 56, x86 = 24, no_padding)]
    /// `SHFILEOPSTRUCTW`/`A`, as far as it is read and written.
    /// `shellapi.h` packs it to 1 for x86 (30 bytes), so
    /// `fAnyOperationsAborted` is unaligned there: a byte array.
    #[repr(C)]
    struct FileOp {
        hwnd: SPtr = 0 | 0,
        func: u32 = 8 | 4,
        pad: [u8; nt_types::pick(4, 0)] = 12 | 8,
        from: Ptr = 16 | 8,
        to: Ptr = 24 | 12,
        flags: u16 = 32 | 16,
        pad2: [u8; nt_types::pick(2, 0)] = 34 | 18,
        aborted: [u8; 4] = 36 | 18,
        rest: [u8; nt_types::pick(16, 2)] = 40 | 22,
    }
}
const _: () = assert!(size_of::<FileOp>() == nt_types::pick(56, 24));

const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const ERROR_ALREADY_EXISTS: u32 = 183;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_FILENAME_EXCED_RANGE: u32 = 206;
const MOVEFILE_REPLACE_EXISTING: u32 = 1;
const MOVEFILE_COPY_ALLOWED: u32 = 2;
const MB_YESNO: u32 = 4;
const MB_YESNOCANCEL: u32 = 3;
const MB_ICONWARNING: u32 = 0x30;
const IDYES: i32 = 6;
const IDNO: i32 = 7;

/// The prefix's files, and the caller's two lists of names.
struct Prefix {
    hwnd: u64,
    from: u64,
    to: u64,
    wide: bool,
}

fn status(ok: u32) -> Result<(), u32> {
    if ok != 0 { Ok(()) } else { Err(k::GetLastError()) }
}

impl Prefix {
    /// String `i` of the double-NUL-terminated `list` as a full path.
    fn nth(&self, list: u64, i: usize, out: &mut PathBuf) -> Result<bool, u32> {
        out.clear();
        if list == 0 {
            return Ok(false);
        }
        let mut at = 0;
        let unit = |n: usize| {
            if self.wide {
                GuestPtr::<u16>::new(list).add(n).read()
            } else {
                u16::from(GuestPtr::<u8>::new(list).add(n).read())
            }
        };
        for _ in 0..i {
            while unit(at) != 0 {
                at += 1;
            }
            at += 1;
            if unit(at) == 0 {
                return Ok(false);
            }
        }
        if unit(at) == 0 {
            return Ok(false);
        }
        let cap = (known::PATH_UNITS - 1) as u32;
        let mut name = PathBuf::new();
        let src = if self.wide {
            GuestPtr::<u16>::new(list).add(at).addr()
        } else {
            let src = GuestPtr::<u8>::new(list).add(at).addr();
            if k::MultiByteToWideChar(0, 0, src, -1, addr_of(&mut name.u), cap as i32) <= 0 {
                return Err(ERROR_FILENAME_EXCED_RANGE);
            }
            addr_of(&mut name.u)
        };
        let n = k::GetFullPathNameW(src, cap, addr_of(&mut out.u), 0);
        if n == 0 || n >= cap {
            return Err(ERROR_FILENAME_EXCED_RANGE);
        }
        out.len = n as usize;
        Ok(true)
    }
}

fn entry(d: &Win32FindDataW, e: &mut Entry) {
    e.attributes = d.file_attributes;
    e.name = d.file_name;
}

impl Disk for Prefix {
    fn source(&mut self, i: usize, out: &mut PathBuf) -> Result<bool, u32> {
        self.nth(self.from, i, out)
    }

    fn target(&mut self, i: usize, out: &mut PathBuf) -> Result<bool, u32> {
        self.nth(self.to, i, out)
    }

    fn attributes(&mut self, path: &mut PathBuf) -> Option<u32> {
        Some(k::GetFileAttributesW(terminated(path))).filter(|&a| a != INVALID_FILE_ATTRIBUTES)
    }

    fn find_first(&mut self, pattern: &mut PathBuf, e: &mut Entry) -> Option<u64> {
        let mut d = Win32FindDataW::default();
        let h = k::FindFirstFileW(terminated(pattern), addr_of(&mut d));
        entry(&d, e);
        (h != INVALID_HANDLE_VALUE).then_some(h)
    }

    fn find_next(&mut self, find: u64, e: &mut Entry) -> bool {
        let mut d = Win32FindDataW::default();
        let ok = k::FindNextFileW(find, addr_of(&mut d)) != 0;
        entry(&d, e);
        ok
    }

    fn find_close(&mut self, find: u64) {
        k::FindClose(find);
    }

    fn mkdir(&mut self, path: &mut PathBuf) -> Result<(), u32> {
        // Missing parents too, as the target of a copy may be.
        let r = crate::mkdir::make_all(path, 0);
        if r == ERROR_ALREADY_EXISTS && self.attributes(path).is_some_and(|a| a & fileop::ATTR_DIRECTORY != 0) {
            return Ok(());
        }
        if r == 0 { Ok(()) } else { Err(r) }
    }

    fn rmdir(&mut self, path: &mut PathBuf) -> Result<(), u32> {
        status(k::RemoveDirectoryW(terminated(path)))
    }

    fn delete(&mut self, path: &mut PathBuf) -> Result<(), u32> {
        let p = terminated(path);
        match status(k::DeleteFileW(p)) {
            Err(ERROR_ACCESS_DENIED) if k::GetFileAttributesW(p) & fileop::ATTR_READONLY != 0 => {
                status(k::SetFileAttributesW(p, FILE_ATTRIBUTE_NORMAL))?;
                status(k::DeleteFileW(p))
            }
            r => r,
        }
    }

    fn copy(&mut self, from: &mut PathBuf, to: &mut PathBuf) -> Result<(), u32> {
        status(k::CopyFileW(terminated(from), terminated(to), 0))
    }

    fn rename(&mut self, from: &mut PathBuf, to: &mut PathBuf) -> Result<(), u32> {
        let (from, to) = (terminated(from), terminated(to));
        let dir = k::GetFileAttributesW(from) & fileop::ATTR_DIRECTORY != 0;
        let flags = if dir { 0 } else { MOVEFILE_REPLACE_EXISTING | MOVEFILE_COPY_ALLOWED };
        status(k::MoveFileExW(from, to, flags))
    }

    fn ask(&mut self, q: Question, path: &mut PathBuf) -> Answer {
        let (head, caption, kind) = match q {
            Question::Delete => ("Permanently delete this item?\n\n", "Delete", MB_YESNO),
            Question::Replace => ("The destination already has this file. Replace it?\n\n", "Replace", MB_YESNOCANCEL),
        };
        let mut text = PathBuf::new();
        // A path too long for the box is cut, never the question.
        let _ = text.push_str(head) && path.units().iter().all(|&c| text.push(c));
        let mut caption = crate::z(caption);
        let owner = if k::IsWindow(self.hwnd) != 0 { self.hwnd } else { 0 };
        // Without a display there is no box, and nobody said yes.
        match k::MessageBoxW(owner, terminated(&mut text), caption.ptr(), kind | MB_ICONWARNING) {
            IDYES => Answer::Yes,
            IDNO if q == Question::Replace => Answer::No,
            _ => Answer::Cancel,
        }
    }
}

fn operate(op: Ptr, wide: bool) -> i32 {
    let op = GuestPtr::<FileOp>::new(nt_types::wide(op));
    let mut disk = Prefix {
        hwnd: nt_types::wide_s(field!(op, FileOp.hwnd).read()),
        from: nt_types::wide(field!(op, FileOp.from).read()),
        to: nt_types::wide(field!(op, FileOp.to).read()),
        wide,
    };
    let r = fileop::run(&mut disk, field!(op, FileOp.func).read(), field!(op, FileOp.flags).read());
    field!(op, FileOp.aborted).write(u32::from(r.aborted).to_le_bytes());
    r.code as i32
}

/// `int SHFileOperationW(LPSHFILEOPSTRUCTW lpFileOp)`: 0, or a `DE_` code
/// or Win32 error.
#[unsafe(no_mangle)]
pub extern "system" fn SHFileOperationW(op: Ptr) -> i32 {
    operate(op, true)
}

/// `int SHFileOperationA(LPSHFILEOPSTRUCTA lpFileOp)`: as `W`, the lists in
/// the process code page.
#[unsafe(no_mangle)]
pub extern "system" fn SHFileOperationA(op: Ptr) -> i32 {
    operate(op, false)
}
