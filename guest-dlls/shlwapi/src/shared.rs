//! Memory that processes share by a handle, and item ID lists in streams (M11,
//! D1324, D1467).

use guest_common::com::IStream;
use shell::{hr, idlist};

use crate::handle::{Handle, Owned};
use crate::imports::{self as k, CoTaskBlock};
use crate::late;
use crate::ptr::{self, GuestPtr, GuestSlice, give, keeping};

const TRUE: u32 = 1;

/// What precedes the program's bytes in a shared section: so a block of no bytes is one
/// too, and they are where Windows has them (run C43).
const HEADER: u32 = 16;

/// A process that handles are duplicated from and to.
struct Process(Option<Owned<Handle>>);

impl Process {
    /// The process `id`; 0 is this one too (run C43).
    fn open(id: u32) -> Option<Process> {
        const PROCESS_DUP_HANDLE: u32 = 0x40;
        if id == 0 || id == k::GetCurrentProcessId() {
            return Some(Process(None));
        }
        Owned::new(k::OpenProcess(PROCESS_DUP_HANDLE, 0, id)).map(|process| Process(Some(process)))
    }

    fn is_this(&self) -> bool {
        self.0.is_none()
    }

    fn get(&self) -> Handle {
        self.0.as_ref().map_or(Handle::CURRENT_PROCESS, Owned::get)
    }

    /// `h`, which is this process's, as a handle of that one.
    fn given(&self, h: Handle) -> Option<Handle> {
        duplicate(Handle::CURRENT_PROCESS, h, self.get(), 0)
    }

    /// `h`, which is that process's, as one of this one.
    fn taken(&self, h: Handle, options: u32) -> Option<Owned<Handle>> {
        duplicate(self.get(), h, Handle::CURRENT_PROCESS, options).and_then(Owned::new)
    }
}

/// `h` of the process `from` as a handle of the process `to`.
fn duplicate(from: Handle, h: Handle, to: Handle, options: u32) -> Option<Handle> {
    const DUPLICATE_SAME_ACCESS: u32 = 2;
    let mut new = Handle::NULL;
    let done = k::DuplicateHandle(from, h, to, GuestPtr::of(&mut new), 0, 0, options | DUPLICATE_SAME_ACCESS);
    (done != 0).then_some(new)
}

/// The whole of a section, for reading and writing.
struct View(GuestPtr<u8>);

impl View {
    fn of(section: Handle) -> Option<View> {
        const FILE_MAP_WRITE: u32 = 2;
        let view = k::MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, 0);
        (!view.is_null()).then_some(View(view))
    }

    /// The program's part of it.
    fn data(&self) -> GuestPtr<u8> {
        self.0.add(HEADER as usize)
    }

    /// The program unmaps it from now on.
    fn into_data(self) -> GuestPtr<u8> {
        let data = self.data();
        core::mem::forget(self);
        data
    }

    /// The view whose [`View::into_data`] was `data`.
    fn from_data(data: GuestPtr<u8>) -> GuestPtr<u8> {
        data.sub(HEADER as usize)
    }
}

impl Drop for View {
    fn drop(&mut self) {
        k::UnmapViewOfFile(self.0);
    }
}

/// `HANDLE SHAllocShared(const void *pvData, DWORD dwSize, DWORD dwProcessId)`: a section
/// whose handle is the named process's.
#[unsafe(no_mangle)]
pub extern "system" fn SHAllocShared(data: GuestPtr<u8>, size: u32, process: u32) -> Handle {
    const PAGE_READWRITE: u32 = 4;
    let make = || {
        let owner = Process::open(process)?;
        let bytes = size.checked_add(HEADER)?;
        let none = GuestPtr::null();
        let section = k::CreateFileMappingW(Handle::INVALID, none, PAGE_READWRITE, 0, bytes, GuestPtr::null());
        let section = Owned::new(section)?;
        let (owner, section) = if data.is_null() {
            (owner, section)
        } else {
            let view = View::of(section.get())?;
            // The program's data may be bad.
            let (view, owner, section) = keeping((view, owner, section), |(view, ..)| {
                ptr::put(view.data(), GuestSlice::new(data, size as usize));
            })
            .0;
            drop(view);
            (owner, section)
        };
        if owner.is_this() { Some(section.into_handle()) } else { owner.given(section.get()) }
    };
    make().unwrap_or(Handle::NULL)
}

/// `void *SHLockShared(HANDLE hData, DWORD dwProcessId)`
#[unsafe(no_mangle)]
pub extern "system" fn SHLockShared(h: Handle, process: u32) -> GuestPtr<u8> {
    let view = || {
        let section = Process::open(process)?.taken(h, 0)?;
        View::of(section.get()).map(View::into_data)
    };
    view().unwrap_or(GuestPtr::null())
}

/// `BOOL SHUnlockShared(void *pvData)`
#[unsafe(no_mangle)]
pub extern "system" fn SHUnlockShared(data: GuestPtr<u8>) -> u32 {
    k::UnmapViewOfFile(View::from_data(data))
}

/// `BOOL SHFreeShared(HANDLE hData, DWORD dwProcessId)`: closes the handle in the process
/// that has it. Of another process Windows says TRUE also when there is no such handle or
/// no such process (run C43).
#[unsafe(no_mangle)]
pub extern "system" fn SHFreeShared(h: Handle, process: u32) -> u32 {
    const DUPLICATE_CLOSE_SOURCE: u32 = 1;
    match Process::open(process) {
        Some(owner) if owner.is_this() => k::CloseHandle(h),
        owner => {
            drop(owner.and_then(|owner| owner.taken(h, DUPLICATE_CLOSE_SOURCE)));
            TRUE
        }
    }
}

/// An `ITEMIDLIST`, as its bytes.
type List = GuestPtr<u8>;

/// `HRESULT_FROM_WIN32(ERROR_INVALID_DATA)`.
const INVALID_DATA: u32 = 0x8007_000D;

/// The bytes of a list of the program's: its items go by their sizes to the one of size 0
/// (run C43 has an item of size 1 in one).
fn length(list: List) -> Option<u32> {
    let mut n = 0usize;
    loop {
        let size = u16::from_le_bytes([list.add(n).read(), list.add(n + 1).read()]);
        n += usize::from(size);
        if size == 0 {
            return u32::try_from(n + 2).ok();
        }
    }
}

/// `HRESULT IStream_WritePidl(IStream *pstm, PCUIDLIST_RELATIVE pidlWrite)`: the list's
/// size as a DWORD, 0 for no list, then the list (run C43).
#[unsafe(no_mangle)]
pub extern "system" fn IStream_WritePidl(stream: GuestPtr<IStream>, list: List) -> u32 {
    let size = if list.is_null() { Some(0) } else { length(list) };
    let Some(mut size) = size else { return hr::E_INVALIDARG };
    match late::IStream_Write(stream, GuestPtr::of(&mut size).cast(), size_of::<u32>() as u32) {
        hr::S_OK if size != 0 => late::IStream_Write(stream, list, size),
        r => r,
    }
}

/// `HRESULT IStream_ReadPidl(IStream *pstm, PIDLIST_RELATIVE *ppidlOut)`: what
/// `IStream_WritePidl` wrote, in task memory. No list is an error, as is one that is not
/// as long as its size says, but for bytes after its end (run C43).
#[unsafe(no_mangle)]
pub extern "system" fn IStream_ReadPidl(stream: GuestPtr<IStream>, out: GuestPtr<List>) -> u32 {
    /// The end alone.
    const SMALLEST: u32 = 2;
    /// A list of 49,154 bytes is read, and one of 65,538 refused before it is (run C46); that
    /// the limit is that of 16 bits is inferred.
    const LARGEST: u32 = 0xFFFF;
    out.write(GuestPtr::null());
    let mut size = 0u32;
    let r = late::IStream_Read(stream, GuestPtr::of(&mut size).cast(), size_of::<u32>() as u32);
    if r != hr::S_OK {
        return r;
    }
    if !(SMALLEST..=LARGEST).contains(&size) {
        return INVALID_DATA;
    }
    let Some(block) = CoTaskBlock::new(size.into()) else { return hr::E_OUTOFMEMORY };
    // The stream may be the program's own.
    let (block, r) = keeping(block, |block| late::IStream_Read(stream, block.ptr(), size));
    if r != hr::S_OK {
        return r;
    }
    let list = GuestSlice::new(block.ptr::<u8>(), size as usize);
    if idlist::size(list.len(), |i| u16::from_le_bytes([list.get(i), list.get(i + 1)])).is_none() {
        return INVALID_DATA;
    }
    let list = block.into_ptr();
    give(out, list, || drop(CoTaskBlock::from_ptr(list)));
    hr::S_OK
}
