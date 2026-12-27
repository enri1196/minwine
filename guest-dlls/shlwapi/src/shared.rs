//! Memory that processes share by a handle, and item ID lists in streams (M11,
//! D1324).

use guest_common::exports;
use guest_common::ptr::{self, GuestPtr};
use nt_types::{SPtr, wide_s};
use shell::{hr, idlist};

use crate::base::addr_of;
use crate::imports::{self as k, CoTaskBlock};
use crate::late;

const PROCESS_DUP_HANDLE: u32 = 0x40;
const DUPLICATE_CLOSE_SOURCE: u32 = 1;
const DUPLICATE_SAME_ACCESS: u32 = 2;
const THIS_PROCESS: u64 = u64::MAX;

/// A handle to a process by its id, for duplicating handles.
struct Process(u64);

impl Process {
    fn open(id: u32) -> Option<Process> {
        if id == k::GetCurrentProcessId() {
            return Some(Process(THIS_PROCESS));
        }
        let h = k::OpenProcess(PROCESS_DUP_HANDLE, 0, id);
        (h != 0).then_some(Process(h))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        if self.0 != THIS_PROCESS {
            k::CloseHandle(self.0);
        }
    }
}

/// `h` of one process as a handle of another, 0 on failure.
fn duplicate(from: u64, h: u64, to: u64, options: u32) -> u64 {
    let mut new: SPtr = 0;
    let done = k::DuplicateHandle(from, h, to, addr_of(&mut new), 0, 0, options | DUPLICATE_SAME_ACCESS);
    if done == 0 { 0 } else { wide_s(new) }
}

exports! {
    /// `HANDLE SHAllocShared(const void *pvData, DWORD dwSize, DWORD
    /// dwProcessId)`: a section whose handle is the named process's.
    fn SHAllocShared(data: Ptr, size: u32, process: u32) -> u64 {
        const PAGE_READWRITE: u32 = 4;
        let Some(owner) = Process::open(process) else { return 0 };
        let section = k::CreateFileMappingW(THIS_PROCESS, 0, PAGE_READWRITE, 0, size, 0);
        if section == 0 {
            return 0;
        }
        if data != 0 {
            let view = map(section);
            if view == 0 {
                k::CloseHandle(section);
                return 0;
            }
            ptr::copy(view, data, u64::from(size));
            k::UnmapViewOfFile(view);
        }
        if owner.0 == THIS_PROCESS {
            return section;
        }
        duplicate(THIS_PROCESS, section, owner.0, DUPLICATE_CLOSE_SOURCE)
    }
    /// `void *SHLockShared(HANDLE hData, DWORD dwProcessId)`
    fn SHLockShared(h: SPtr, process: u32) -> u64 {
        let Some(owner) = Process::open(process) else { return 0 };
        let own = duplicate(owner.0, h, THIS_PROCESS, 0);
        if own == 0 {
            return 0;
        }
        let view = map(own);
        k::CloseHandle(own);
        view
    }
    /// `BOOL SHUnlockShared(void *pvData)`
    fn SHUnlockShared(view: Ptr) -> u32 {
        k::UnmapViewOfFile(view)
    }
    /// `BOOL SHFreeShared(HANDLE hData, DWORD dwProcessId)`: closes the handle
    /// in the process that has it.
    fn SHFreeShared(h: SPtr, process: u32) -> u32 {
        let Some(owner) = Process::open(process) else { return 0 };
        let own = duplicate(owner.0, h, THIS_PROCESS, DUPLICATE_CLOSE_SOURCE);
        if own == 0 { 0 } else { k::CloseHandle(own) }
    }

    /// `HRESULT IStream_WritePidl(IStream *pstm, PCUIDLIST_RELATIVE pidlWrite)`.
    /// The form in the stream is inferred, for Learn gives none: the list's size
    /// as a DWORD, 0 for no list, then the list.
    fn IStream_WritePidl(stream: Ptr, list: Ptr) -> u32 {
        let size = if list == 0 { Some(0) } else { idlist::size(usize::MAX - 2, words(list)) };
        let Some(mut size) = size.and_then(|n| u32::try_from(n).ok()) else { return hr::E_INVALIDARG };
        match late::IStream_Write(stream, addr_of(&mut size), 4) {
            hr::S_OK => late::IStream_Write(stream, list, size),
            r => r,
        }
    }
    /// `HRESULT IStream_ReadPidl(IStream *pstm, PIDLIST_RELATIVE *ppidlOut)`:
    /// what `IStream_WritePidl` wrote, in task memory (inferred). A list that
    /// does not end where its size says is `E_FAIL`.
    fn IStream_ReadPidl(stream: Ptr, out: Ptr) -> u32 {
        ptr::write_ptr(out, 0);
        let mut size = 0u32;
        let r = late::IStream_Read(stream, addr_of(&mut size), 4);
        if r != hr::S_OK || size == 0 {
            return r;
        }
        let Some(b) = CoTaskBlock::new(u64::from(size)) else { return hr::E_OUTOFMEMORY };
        let r = late::IStream_Read(stream, b.addr(), size);
        if r != hr::S_OK {
            return r;
        }
        if idlist::size(size as usize, words(b.addr())) != Some(size as usize) {
            return hr::E_FAIL;
        }
        ptr::write_ptr(out, b.into_raw());
        hr::S_OK
    }
}

/// The 16 bits at each byte offset of a list.
fn words(list: u64) -> impl Fn(usize) -> u16 {
    let bytes = GuestPtr::<u8>::new(list);
    move |i| u16::from_le_bytes([bytes.add(i).read(), bytes.add(i + 1).read()])
}

/// The whole of a section, for reading and writing.
fn map(section: u64) -> u64 {
    const FILE_MAP_WRITE: u32 = 2;
    k::MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, 0)
}
