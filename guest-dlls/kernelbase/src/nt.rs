//! ntdll's functions with the types of their arguments (D1444), and the NT paths
//! and files that kernelbase's functions open. [`imports`] has the functions.

pub mod imports;

use guest_common::field;
use nt_types::abi::{
    BuffPtr, FileRenameInformation, IoStatusBlock, ObjectAttributes, Overlapped, SecurityAttributes, UnicodeString,
};
use nt_types::file::{access as acc, created, disposition, disposition_ex, info_class as ic, options as opt, share};
use nt_types::{NtStatus, Ptr, narrow, wide};

use self::imports as ntdll;
use crate::answer::*;
use crate::handle::{FileHandle, Handle};
use crate::memory::IsBadWritePtr;
use crate::owned::{File, Owned, set};
use crate::ptr::{FnPtr, GuestPtr, GuestSlice, Pod, copy_places, or_fault, start_of, start_of_mut};
use crate::text::zeroed;

pub const OBJ_INHERIT: u32 = 2;
pub const OBJ_CASE_INSENSITIVE: u32 = 0x40;

/// `FILE_BASIC_INFORMATION`: the times in 100 ns units since 1601; a 0 that is
/// set leaves the file its own.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Basic {
    pub created: u64,
    pub accessed: u64,
    pub written: u64,
    pub changed: u64,
    pub attributes: u32,
    pub _reserved: u32,
}

/// `FILE_STANDARD_INFORMATION`; the last three bytes are the delete-pending flag,
/// the directory flag and nothing.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Standard {
    pub allocated: u64,
    pub end_of_file: u64,
    pub links: u32,
    pub flags: [u8; 4],
}

/// `FILE_NETWORK_OPEN_INFORMATION`.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct NetworkOpen {
    pub created: u64,
    pub accessed: u64,
    pub written: u64,
    pub changed: u64,
    pub allocated: u64,
    pub end_of_file: u64,
    pub attributes: u32,
    pub _reserved: u32,
}

const _: () = assert!(size_of::<Basic>() == 40 && size_of::<Standard>() == 24 && size_of::<NetworkOpen>() == 56);

/// `PIO_APC_ROUTINE`: what runs on the thread when an operation has ended.
pub type IoApc = extern "system" fn(IoContext, GuestPtr<IoStatusBlock>, u32);

/// `LPOVERLAPPED_COMPLETION_ROUTINE`.
pub type Completion = extern "system" fn(Win32, u32, GuestPtr<Overlapped>);

/// `ApcContext`: what a file request hands on when it ends, to its APC, or to the
/// completion port of the file, where 0 is no packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct IoContext(Ptr);

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for IoContext {}

impl IoContext {
    pub const NONE: IoContext = IoContext(0);

    /// The packet that a completion port gets has the program's structure.
    pub const fn packet(of: GuestPtr<Overlapped>) -> IoContext {
        IoContext(of.arg())
    }

    /// The program's routine, for an APC of ours that calls it.
    pub const fn routine(routine: FnPtr<Completion>) -> IoContext {
        IoContext(narrow(routine.addr()))
    }

    /// The routine that [`IoContext::routine`] was made of.
    pub const fn as_routine(self) -> FnPtr<Completion> {
        FnPtr::new(wide(self.0))
    }
}

/// A pointer of the program's that only its own routine reads, which gets it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Param(Ptr);

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for Param {}

impl Param {
    pub const NONE: Param = Param(0);

    /// One that a field of a structure holds.
    pub const fn new(p: Ptr) -> Param {
        Param(p)
    }

    /// As a register holds it.
    pub const fn wide(self) -> u64 {
        nt_types::wide(self.0)
    }
}

/// What a completion port hands on with each packet: the program's own number
/// (`ULONG_PTR`), which nothing here looks at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct Key(pub Ptr);

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for Key {}

/// `OVERLAPPED_ENTRY`, which is `FILE_IO_COMPLETION_INFORMATION`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct OverlappedEntry {
    pub key: Key,
    pub overlapped: GuestPtr<Overlapped>,
    pub internal: Ptr,
    pub bytes: Ptr,
}

/// `TOKEN_PRIVILEGES`, which the SDK too declares with one privilege.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct TokenPrivileges {
    pub count: u32,
    /// The `LUID`, its low half first.
    pub luid: [u32; 2],
    pub attributes: u32,
}

/// `WIN32_MEMORY_RANGE_ENTRY`, which only ntdll reads.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct MemoryRange {
    pub at: GuestPtr<u8>,
    pub size: usize,
}

/// A `SID`, which only ntdll looks into.
pub enum Sid {}

/// How long a wait lasts, as the NT calls take it.
pub struct Timeout(Option<i64>);

impl Timeout {
    /// `ms` milliseconds from now, or for ever (`INFINITE`).
    pub fn new(ms: u32) -> Timeout {
        Timeout((ms != u32::MAX).then_some(from_now(ms)))
    }

    /// For the call: NULL for ever.
    pub fn arg(&mut self) -> GuestPtr<i64> {
        self.0.as_mut().map_or(GuestPtr::null(), GuestPtr::of)
    }
}

/// `ms` milliseconds from now as an NT time.
pub fn from_now(ms: u32) -> i64 {
    -(i64::from(ms) * 10_000)
}

/// `s`, all ASCII, as UTF-16.
pub const fn units<const N: usize>(s: &str) -> [u16; N] {
    let (from, mut to, mut i) = (s.as_bytes(), [0; N], 0);
    assert!(from.len() == N);
    while i < N {
        to[i] = from[i] as u16;
        i += 1;
    }
    to
}

/// `bInheritHandle` of the program's security attributes, as object attributes. Only
/// that member is read.
pub fn inherit(security: GuestPtr<SecurityAttributes>) -> u32 {
    let inherited = !security.is_null() && field!(security, SecurityAttributes.inherit_handle).read() != 0;
    if inherited { OBJ_INHERIT } else { 0 }
}

/// `text` as a counted string, for a call that copies it: `STATUS_NAME_TOO_LONG`
/// for one that has no length of 16 bits.
pub fn string(text: &[u16]) -> N<UnicodeString> {
    if text.len() >= 0x7FFF {
        return Err(NtStatus::NAME_TOO_LONG);
    }
    Ok(UnicodeString::counted(BuffPtr::of(text), text.len()))
}

/// An NT path from a DOS one, freed on drop. It is absolute, and a copy: it names
/// the same place whatever becomes of the program's text and current directory.
pub struct NtPath(UnicodeString);

impl NtPath {
    /// The NT path of the NUL-terminated DOS path at `dos`, or the status.
    pub fn new(dos: GuestPtr<u16>) -> N<NtPath> {
        if dos.is_null() {
            return Err(NtStatus::OBJECT_NAME_INVALID);
        }
        let mut path = UnicodeString::default();
        let at = GuestPtr::of(&mut path);
        let status = ntdll::RtlDosPathNameToNtPathName_U_WithStatus(dos, at, GuestPtr::null(), GuestPtr::null());
        // Only a success gives something to free.
        if status == NtStatus::SUCCESS { Ok(NtPath(path)) } else { Err(status) }
    }

    /// The path itself.
    pub fn text(&self) -> GuestSlice<u16> {
        GuestSlice::new(self.0.buffer.into(), usize::from(self.0.length) / 2)
    }

    /// The path as a counted string, which is good while this is there.
    pub fn counted(&self) -> UnicodeString {
        self.0
    }

    /// The attributes that name the path's object.
    pub fn attributes(&mut self, flags: u32) -> ObjectAttributes {
        ObjectAttributes::new(GuestPtr::of(&mut self.0).addr(), flags)
    }

    /// Open what is there, for synchronous use, sharing everything.
    pub fn open(&mut self, access: u32, options: u32) -> N<File> {
        let (mut attributes, mut h) = (self.attributes(OBJ_CASE_INSENSITIVE), FileHandle::NULL);
        let mut iosb = IoStatusBlock::default();
        let status = ntdll::NtOpenFile(
            GuestPtr::of(&mut h),
            access | acc::SYNCHRONIZE,
            GuestPtr::of(&mut attributes),
            GuestPtr::of(&mut iosb),
            share::VALID,
            options | opt::FILE_SYNCHRONOUS_IO_NONALERT,
        );
        opened(status, h)
    }
}

impl Drop for NtPath {
    fn drop(&mut self) {
        ntdll::RtlFreeUnicodeString(GuestPtr::of(&mut self.0));
    }
}

/// Open the DOS path `dos`, for synchronous use, sharing everything.
pub fn open(dos: GuestPtr<u16>, access: u32, options: u32) -> N<File> {
    NtPath::new(dos)?.open(access, options)
}

/// Delete the file or the directory at `path` itself, not what a link there leads
/// to.
pub fn delete(path: &mut NtPath, directory: bool) -> NtStatus {
    let kind = if directory { opt::FILE_DIRECTORY_FILE } else { opt::FILE_NON_DIRECTORY_FILE };
    let options = kind | opt::FILE_OPEN_REPARSE_POINT | opt::FILE_OPEN_FOR_BACKUP_INTENT;
    match path.open(acc::DELETE | acc::FILE_READ_ATTRIBUTES, options) {
        Ok(file) => mark_deleted(&file),
        Err(status) => status,
    }
}

/// Mark `file` (open with `DELETE`) for deletion: POSIX semantics first, then the
/// classic disposition, as Windows 10's `DeleteFileW` does. The POSIX delete asks
/// for the image section check, so a mapped image still refuses it
/// (`ERROR_ACCESS_DENIED`, D445). A file that is only for reading is refused too.
pub fn mark_deleted(file: &File) -> NtStatus {
    dispose(file, 0)
}

/// [`mark_deleted`], also of a file that is only for reading.
pub fn mark_moved(file: &File) -> NtStatus {
    dispose(file, disposition_ex::IGNORE_READONLY_ATTRIBUTE)
}

fn dispose(file: &File, more: u32) -> NtStatus {
    let flags = disposition_ex::DELETE | disposition_ex::POSIX_SEMANTICS | disposition_ex::FORCE_IMAGE_SECTION_CHECK;
    let flags = flags | more;
    match file.set(ic::FILE_DISPOSITION_INFORMATION_EX, flags) {
        NtStatus::NOT_IMPLEMENTED | NtStatus::INVALID_PARAMETER => file.set(ic::FILE_DISPOSITION_INFORMATION, 1u8),
        status => status,
    }
}

/// Give `file` the path `to` through `class`, `FileRenameInformation` or
/// `FileLinkInformation` (one layout), replacing a file there when `replace`.
pub fn name(file: &File, to: &NtPath, replace: bool, class: u32) -> NtStatus {
    set_name(file.handle(), class, FileRenameInformation { flags: replace.into(), ..Default::default() }, to.text())
}

/// Set the naming information `class` of `file`, which is `head` with the length
/// of `name`, then `name`: `STATUS_NO_MEMORY` when that cannot be built.
pub fn set_name(file: FileHandle, class: u32, head: FileRenameInformation, name: GuestSlice<u16>) -> NtStatus {
    let start = size_of::<FileRenameInformation>();
    // Where `FILE_RENAME_INFORMATION.FileName` is.
    const { assert!(size_of::<FileRenameInformation>() == if size_of::<usize>() == 8 { 20 } else { 12 }) }
    let Ok(mut info) = zeroed::<u8>(start + name.byte_len()) else { return NtStatus::NO_MEMORY };
    let (length, at) = (info.len(), start_of_mut(&mut info));
    at.cast().write(FileRenameInformation { file_name_length: name.byte_len() as u32, ..head });
    let own = GuestSlice::new(at.add(start).cast::<u16>(), name.len());
    name.iter().enumerate().for_each(|(i, unit)| own.set(i, unit));
    set(file, class, at, length)
}

/// The file that a call with `status` has opened.
fn opened(status: NtStatus, h: FileHandle) -> N<File> {
    if status == NtStatus::SUCCESS { Ok(File::new(h)) } else { Err(status) }
}

/// What `NtCreateFile` takes but the name.
#[derive(Clone, Copy, Debug)]
pub struct Create {
    pub access: u32,
    /// `FILE_ATTRIBUTE_*` of a file that is made.
    pub attributes: u32,
    pub share: u32,
    /// `FILE_CREATE` and the others.
    pub disposition: u32,
    pub options: u32,
}

impl Create {
    /// The file of `attributes`, and whether it was there before.
    pub fn file(self, attributes: &mut ObjectAttributes) -> N<(File, bool)> {
        let (mut h, mut iosb) = (FileHandle::NULL, IoStatusBlock::default());
        let status = ntdll::NtCreateFile(
            GuestPtr::of(&mut h),
            self.access,
            GuestPtr::of(attributes),
            GuestPtr::of(&mut iosb),
            GuestPtr::null(),
            self.attributes,
            self.share,
            self.disposition,
            self.options,
            GuestPtr::null(),
            0,
        );
        let was_there = matches!(wide(iosb.information), created::FILE_OPENED | created::FILE_OVERWRITTEN);
        opened(status, h).map(|file| (file, was_there))
    }
}

/// `OPEN_EXISTING` and the other dispositions of `CreateFileW`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Creation {
    New,
    Always,
    OpenExisting,
    OpenAlways,
    TruncateExisting,
}

impl Creation {
    pub fn of(creation: u32) -> Option<Creation> {
        Some(match creation {
            1 => Creation::New,
            2 => Creation::Always,
            3 => Creation::OpenExisting,
            4 => Creation::OpenAlways,
            5 => Creation::TruncateExisting,
            _ => return None,
        })
    }

    /// `NtCreateFile`'s.
    pub fn disposition(self) -> u32 {
        match self {
            Creation::New => disposition::FILE_CREATE,
            Creation::Always => disposition::FILE_OVERWRITE_IF,
            Creation::OpenExisting => disposition::FILE_OPEN,
            Creation::OpenAlways => disposition::FILE_OPEN_IF,
            Creation::TruncateExisting => disposition::FILE_OVERWRITE,
        }
    }
}

/// How an event is after a wait (`EVENT_TYPE`).
pub enum EventType {
    Notification = 0,
    /// Reset by the wait that it ends.
    Synchronization = 1,
}

/// An event without a name that is not set.
pub fn event(kind: EventType) -> N<Owned> {
    let mut event = Handle::NULL;
    success(ntdll::NtCreateEvent(GuestPtr::of(&mut event), EVENT_ALL_ACCESS, GuestPtr::null(), kind as u32, 0))?;
    Ok(Owned::new(event))
}

const EVENT_ALL_ACCESS: u32 = 0x1F_0003;

/// The process's PEB lock, held.
pub struct PebLock(());

impl PebLock {
    pub fn take() -> PebLock {
        ntdll::RtlAcquirePebLock();
        PebLock(())
    }
}

impl Drop for PebLock {
    fn drop(&mut self) {
        ntdll::RtlReleasePebLock();
    }
}

/// The value at `at`, `None` where nothing can be read: unlike a read, it does not fault.
pub fn peek<T: Pod + Default>(at: GuestPtr<T>) -> Option<T> {
    let mut value = T::default();
    let to = GuestPtr::of(&mut value).cast();
    let status = ntdll::NtReadVirtualMemory(CURRENT_PROCESS, at.cast(), to, size_of::<T>(), GuestPtr::null());
    (status == NtStatus::SUCCESS).then_some(value)
}

/// [`or_fault`] catches here, which takes no call of the kernel's.
const CATCHES: bool = cfg!(not(target_arch = "x86"));

/// `ERROR_NOACCESS` where no `T` can be written.
pub fn writable<T: Pod>(at: GuestPtr<T>) -> R<()> {
    let well =
        if CATCHES { or_fault(|| at.probe_write()).is_some() } else { IsBadWritePtr(at.cast(), size_of::<T>()) == 0 };
    if well { Ok(()) } else { Err(NOACCESS) }
}

/// The program's `from`, copied to `to`; `ERROR_NOACCESS` where nothing can be read.
pub fn take<T: Pod>(from: GuestSlice<T>, to: GuestPtr<T>) -> R<()> {
    if from.is_empty() {
        return Ok(());
    }
    if CATCHES {
        return or_fault(|| copy_places(to, from.ptr(), from.len())).ok_or(NOACCESS);
    }
    let (at, bytes) = (from.ptr().cast(), from.byte_len());
    let status = ntdll::NtReadVirtualMemory(CURRENT_PROCESS, at, to.cast(), bytes, GuestPtr::null());
    if status == NtStatus::SUCCESS { Ok(()) } else { Err(NOACCESS) }
}

/// `from`, copied to the program's `to`; `ERROR_NOACCESS` where nothing can be written.
pub fn give<T: Pod>(to: GuestPtr<T>, from: &[T]) -> R<()> {
    if from.is_empty() {
        return Ok(());
    }
    if CATCHES {
        return or_fault(|| copy_places(to, start_of(from), from.len())).ok_or(NOACCESS);
    }
    let (at, bytes) = (start_of(from).cast(), size_of_val(from));
    let status = ntdll::NtWriteVirtualMemory(CURRENT_PROCESS, to.cast(), at, bytes, GuestPtr::null());
    if status == NtStatus::SUCCESS { Ok(()) } else { Err(NOACCESS) }
}

/// `NtCurrentProcess()`.
pub const CURRENT_PROCESS: Handle = Handle::from_wide(u64::MAX);
/// `NtCurrentThread()`.
pub const CURRENT_THREAD: Handle = Handle::from_wide(u64::MAX - 1);

/// The information `class` of `thread`, which is a `T`.
pub fn thread_information<T: Pod + Default>(thread: Handle, class: u32) -> N<T> {
    let mut info = T::default();
    let (at, length) = (GuestPtr::of(&mut info).cast(), size_of::<T>() as u32);
    success(ntdll::NtQueryInformationThread(thread, class, at, length, GuestPtr::null()))?;
    Ok(info)
}

/// Set the information `class` of `thread` to `info`.
pub fn set_thread_information<T: Pod>(thread: Handle, class: u32, mut info: T) -> NtStatus {
    ntdll::NtSetInformationThread(thread, class, GuestPtr::of(&mut info).cast(), size_of::<T>() as u32)
}

/// The information `class` of `process`, which is a `T`.
pub fn process_information<T: Pod + Default>(process: Handle, class: u32) -> N<T> {
    let mut info = T::default();
    let (at, length) = (GuestPtr::of(&mut info).cast(), size_of::<T>() as u32);
    success(ntdll::NtQueryInformationProcess(process, class, at, length, GuestPtr::null()))?;
    Ok(info)
}

/// Set the information `class` of `process` to `info`.
pub fn set_process_information<T: Pod>(process: Handle, class: u32, mut info: T) -> NtStatus {
    ntdll::NtSetInformationProcess(process, class, GuestPtr::of(&mut info).cast(), size_of::<T>() as u32)
}
