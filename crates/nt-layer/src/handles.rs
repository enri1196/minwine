//! The handle table (plan M3, M4).
//!
//! - Values are multiples of 4 starting at 4. As on Windows, the low two
//!   bits of a handle value are tag bits and are ignored on lookup.
//! - `-1` (current process) and `-2` (current thread) are pseudo-handles and
//!   are interpreted by the handlers, not stored here. Every other negative
//!   value is `STATUS_INVALID_HANDLE`.
//! - Each entry stores the object, the access granted when it was opened,
//!   and its handle flags (inherit, protect from close). Handlers check the
//!   granted access, and return `STATUS_OBJECT_TYPE_MISMATCH` for the wrong
//!   kind of object.
//! - Duplicated handles share one object (M4): a file's position, its
//!   directory scan and its delete-on-close state belong to the file
//!   object, as on Windows.
//! - The table is bounded (plan §8, invariant 5).
//! - With a fast-sync arena attached (D421), every handle to a fast event
//!   or semaphore also has an entry in the arena's guest-visible table,
//!   written when the handle is inserted and cleared when it is removed.

use std::fs::File;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use nt_types::file::access as a;
use nt_types::{Handle, NtStatus};

use crate::vfs::NtPath;

/// Granted access rights: an NT access mask with the generic rights
/// already mapped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Access(pub u32);

impl Access {
    pub const READ: Access = Access(a::FILE_READ_DATA);
    pub const WRITE: Access = Access(a::FILE_WRITE_DATA | a::FILE_APPEND_DATA);
    pub const SYNCHRONIZE: Access = Access(a::SYNCHRONIZE);

    pub const fn intersects(self, o: Access) -> bool {
        self.0 & o.0 != 0
    }

    pub const fn contains(self, o: Access) -> bool {
        self.0 & o.0 == o.0
    }
}

/// The std streams the NT layer wraps (plan §4.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StdStream {
    Stdin,
    Stdout,
    Stderr,
}

/// One entry of a directory scan: a validated name and its metadata.
#[derive(Debug)]
pub struct DirEntry {
    pub name: String,
    pub meta: sys::fs::Stat,
    /// The sparse flag (D302).
    pub sparse: bool,
}

/// The state of `NtQueryDirectoryFile` on a directory handle: the
/// matching entries, sorted, and how many were returned.
#[derive(Debug, Default)]
pub struct DirScan {
    pub entries: Vec<DirEntry>,
    pub next: usize,
}

/// Where a file lives on the host, for delete and rename: its directory
/// and its host name there.
#[derive(Debug)]
pub struct HostName {
    pub parent: File,
    pub name: Vec<u8>,
}

/// The pipe state of an anonymous pipe end (M9 Task 15, D282). The host
/// pipe has one direction, chosen by the server end's access at creation.
#[derive(Debug)]
pub struct PipeState {
    /// `FILE_PIPE_SERVER_END` (the end `NtCreateNamedPipeFile` made) or
    /// `FILE_PIPE_CLIENT_END`.
    pub server: bool,
    /// The server end reads (the `CreatePipe` case) and the client writes.
    pub server_reads: bool,
    pub inbound_quota: u32,
    pub outbound_quota: u32,
    pub max_instances: u32,
    /// Server end only: the client's descriptor until the client end is
    /// opened (taken once).
    pub client: Mutex<Option<std::os::fd::OwnedFd>>,
    /// `FileInternalInformation`: one id for both ends of an instance
    /// (D283), from [`next_pipe_instance`].
    pub instance: u64,
    /// A named pipe end (D284); `None` for an anonymous one.
    pub named: Option<crate::named::NamedEnd>,
    /// The Windows process ids of the instance's server and client ends as
    /// this end knows them (D347): an anonymous pipe's creator for both; a
    /// named server end its own (the client's is in the pipe's record); a
    /// named client end the server's (read at the connection) and its own.
    /// 0 is unknown (an end received from another process).
    pub ids: PipeIds,
    /// The attributes a program set through this end (D1261).
    pub attributes: Mutex<Vec<PipeAttribute>>,
}

/// One of [`PipeState::attributes`]: what it belongs to (0 the pipe, 1 the
/// connection, 2 the handle: `PIPE_ATTRIBUTE_TYPE`), its name and its value.
#[derive(Debug)]
pub struct PipeAttribute {
    pub kind: u32,
    pub name: Vec<u8>,
    pub value: Vec<u8>,
}

/// [`PipeState::ids`] (D347).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PipeIds {
    pub server: u32,
    pub client: u32,
}

/// A new pipe instance id: a process-wide counter (D283).
pub fn next_pipe_instance() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl PipeState {
    /// Does this end read? An anonymous end reads or writes; a named
    /// end of a duplex pipe does both (D284).
    pub fn reads(&self) -> bool {
        match &self.named {
            Some(n) if n.config == nt_types::file::pipe::FULL_DUPLEX => true,
            _ => self.server == self.server_reads,
        }
    }

    /// Does this end write?
    pub fn writes(&self) -> bool {
        match &self.named {
            Some(n) if n.config == nt_types::file::pipe::FULL_DUPLEX => true,
            _ => self.server != self.server_reads,
        }
    }

    /// The quota of the direction the bytes flow: inbound when the server
    /// reads, outbound when it writes.
    pub fn flow_quota(&self) -> u32 {
        if self.server_reads { self.inbound_quota } else { self.outbound_quota }
    }
}

/// A host file or directory opened through the virtual FS.
#[derive(Debug)]
pub struct FileObject {
    pub file: File,
    /// Original open rights and sharing survive narrowed duplicate handles.
    pub opened_access: u32,
    pub share_access: u32,
    /// Serialize synchronous data operations without holding the NT-layer lock.
    pub io: Arc<Mutex<()>>,
    /// The normalized path it was opened by (renames update it): the base
    /// for relative opens.
    pub path: Mutex<NtPath>,
    pub is_dir: bool,
    /// The file pointer: the I/O manager keeps it for a synchronous file
    /// object; an asynchronous one's requests carry explicit offsets (D255,
    /// D260).
    pub position: AtomicU64,
    /// The create options `FileModeInformation` reports.
    pub mode: u32,
    /// Set when the open may delete or rename (DELETE access, or
    /// delete-on-close).
    pub host: Mutex<Option<HostName>>,
    /// Opened with `FILE_DELETE_ON_CLOSE` (its catalog record carries the
    /// delete, D293).
    pub delete_on_close: AtomicBool,
    pub scan: Mutex<Option<DirScan>>,
    /// An asynchronous file object's own notification event (D260): a wait
    /// on its handle waits for it; each read or write resets it at
    /// submission and sets it when the request's event would be set. `None`
    /// for a synchronous file object, which is always signalled (D255).
    pub signal: Option<crate::sync::SyncObject>,
    /// The completion port and key it posts to (D267 item 3), once set.
    pub completion: Mutex<Option<crate::ports::Association>>,
    /// The notification modes (`FILE_SKIP_*`, D267 item 4): or-ed in, never
    /// cleared.
    pub completion_modes: std::sync::atomic::AtomicU32,
    /// The position lives in the open file description's offset, which an
    /// inheriting child shares (D271); set once, at export or import.
    shared_position: AtomicBool,
    /// An anonymous pipe end (D282); `None` for a file or directory.
    pub pipe: Option<PipeState>,
    /// Its byte-range lock state across processes (D289).
    pub ranges: crate::locks::Ranges,
    /// Its record in the prefix's share catalog (D293, D295): a file or
    /// directory of the drives.
    pub share: Option<crate::share::Rec>,
    /// A directory's change-notification watch, made by its first
    /// `NtNotifyChangeDirectoryFile` (D297).
    pub watch: Mutex<Option<Arc<crate::dirnotify::Watch>>>,
    /// A HID collection's end (D942); `None` for anything else.
    pub hid: Option<crate::hid::HidEnd>,
    /// A `\Device\TPM` handle's end (D955); `None` for anything else.
    pub tpm: Option<crate::tpm::TpmEnd>,
    /// A serial port's end (D1305); `None` for anything else.
    pub(crate) serial: Option<crate::serial::SerialEnd>,
    /// A mailslot's end (D1301); `None` for anything else.
    pub(crate) mailslot: Option<crate::base::mailslot::Mailslot>,
    /// A file of the `--system32` overlay itself
    /// ([`crate::vfs::Opened::overlay`]).
    pub overlay: bool,
    /// Where the next `NtQueryEaFile` begins (D1301): the entries it gave.
    pub ea_scan: std::sync::atomic::AtomicU32,
}

/// The host descriptor, for an asynchronous executor (D257), which keeps
/// the object alive while an operation uses it.
impl std::os::fd::AsFd for FileObject {
    fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
        self.file.as_fd()
    }
}

impl FileObject {
    pub fn new(file: File, path: NtPath, is_dir: bool, mode: u32, host: Option<HostName>) -> Self {
        FileObject {
            file,
            opened_access: 0,
            share_access: nt_types::file::share::VALID,
            io: Arc::new(Mutex::new(())),
            path: Mutex::new(path),
            is_dir,
            position: AtomicU64::new(0),
            mode,
            host: Mutex::new(host),
            delete_on_close: AtomicBool::new(false),
            scan: Mutex::new(None),
            signal: None,
            completion: Mutex::new(None),
            completion_modes: std::sync::atomic::AtomicU32::new(0),
            shared_position: AtomicBool::new(false),
            pipe: None,
            ranges: crate::locks::Ranges::default(),
            share: None,
            watch: Mutex::new(None),
            hid: None,
            tpm: None,
            serial: None,
            mailslot: None,
            overlay: false,
            ea_scan: std::sync::atomic::AtomicU32::new(0),
        }
    }

    pub fn position(&self) -> u64 {
        if self.shared_position.load(Ordering::Acquire) {
            use std::io::Seek;
            return (&self.file).stream_position().unwrap_or(0);
        }
        self.position.load(Ordering::Relaxed)
    }

    pub fn set_position(&self, p: u64) {
        if self.shared_position.load(Ordering::Acquire) {
            use std::io::{Seek, SeekFrom};
            let _ = (&self.file).seek(SeekFrom::Start(p));
            return;
        }
        self.position.store(p, Ordering::Relaxed)
    }

    /// Move the position into the open file description (an export to a
    /// child, D271): from now on every process that holds the description
    /// reads and moves the same position. Serialized with this process's
    /// synchronous I/O by the file's I/O mutex.
    pub fn share_position(&self) {
        let _io = self.io.lock().unwrap_or_else(|p| p.into_inner());
        if !self.shared_position.load(Ordering::Acquire) {
            use std::io::{Seek, SeekFrom};
            let _ = (&self.file).seek(SeekFrom::Start(self.position.load(Ordering::Relaxed)));
            self.shared_position.store(true, Ordering::Release);
        }
    }

    /// An imported file object: its position is the description's (D271).
    pub fn adopt_shared_position(&mut self) {
        self.shared_position.store(true, Ordering::Release);
    }

    /// Does the position live in the open file description?
    pub fn position_is_shared(&self) -> bool {
        self.shared_position.load(Ordering::Acquire)
    }

    /// The current path.
    pub fn nt_path(&self) -> NtPath {
        self.path.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
}

/// Which open of a device a handle is to, for the devices that keep no more of
/// one: each open makes a file object of its own, which duplicates share.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeviceFile(pub u64);

impl DeviceFile {
    /// An open no other of the family has, by this process's host id.
    pub fn new() -> DeviceFile {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        DeviceFile(u64::from(std::process::id()) << 32 | u64::from(n))
    }
}

/// Objects a handle can refer to. Grows with the milestones (files in M3,
/// events/mutexes/semaphores/threads in M6).
#[derive(Clone, Debug)]
pub enum Object {
    StdStream(StdStream),
    File(Arc<FileObject>),
    /// `\Device\Null`.
    NullDevice(DeviceFile),
    /// `\Device\NamedPipe\`, the pipe file system's root (D282): the
    /// directory anonymous pipes are created in. Stateless.
    NamedPipeRoot(DeviceFile),
    /// `\Device\CNG` (D575): no host descriptor, the open's options.
    CngDevice(crate::cng::CngDevice),
    /// A console's input buffer or screen buffer (M9 Task 40, D651).
    Console(crate::console::ConsoleHandle),
    /// A Winsock socket (M9 Task 46, D749): a host IPv4 or IPv6 socket.
    Socket(Arc<crate::sockets::Socket>),
    /// A real handle to the current process, from duplicating `-1` (M4).
    Process,
    /// A thread (M6): from host registration, `NtOpenThread`, or
    /// duplicating `-2`.
    Thread(Arc<crate::threads::ThreadObject>),
    /// An event, mutex or semaphore (M6).
    Sync(Arc<crate::waits::SyncHandle>),
    /// A file or pagefile section (D170).
    Section(Arc<crate::sections::SectionObject>),
    /// A completion port (D267).
    IoCompletion(Arc<crate::ports::PortObject>),
    /// A child process this process created (D278).
    Child(Arc<crate::process::ChildProcess>),
    /// A child's initial thread (D278).
    ChildThread(Arc<crate::process::ChildProcess>),
    /// A registry key (D305).
    Key(Arc<crate::registry::KeyObject>),
    /// A token (D543, D1300).
    Token(Arc<crate::tokens::TokenObject>),
    /// A job (D798).
    Job(Arc<crate::jobs::Job>),
    /// A shared GPU object (D938): a host descriptor the GPU driver
    /// exported, for Vulkan's Win32 external handles.
    GpuShared(Arc<crate::gpushare::SharedGpuObject>),
    /// A keyed event (D978).
    KeyedEvent(Arc<crate::keyed::KeyedEvent>),
    /// An object directory or symbolic link of `\KnownDlls` (D984).
    Namespace(crate::objdir::NsObject),
    /// An object of the base API's calls (D1300).
    Base(Arc<crate::base::BaseObject>),
}

/// `PROCESS_ALL_ACCESS` and `THREAD_ALL_ACCESS` (10.0.19045).
pub const PROCESS_ALL_ACCESS: u32 = 0x001F_FFFF;
pub const THREAD_ALL_ACCESS: u32 = 0x001F_FFFF;

#[derive(Debug)]
pub struct Entry {
    pub object: Object,
    pub access: Access,
    /// `HANDLE_FLAG_INHERIT`: the handle goes to a child created with
    /// inheritance (D271).
    pub inherit: bool,
    /// `HANDLE_FLAG_PROTECT_FROM_CLOSE`: `NtClose` refuses it.
    pub protect: bool,
}

#[derive(Debug)]
pub struct HandleTable {
    slots: Vec<Option<Entry>>,
    live: usize,
    limit: usize,
    /// The fast-sync arena whose table mirrors this one (D421).
    fast: Option<Arc<crate::fastsync::Arena>>,
}

/// The arena entry of a handle table entry: its object's slot, kind and
/// the rights the handle grants, for a fast event or semaphore; 0 for
/// everything else (D421).
fn fast_entry(e: &Entry) -> u64 {
    use nt_types::fastsync as fs;
    let Object::Sync(s) = &e.object else { return 0 };
    if !matches!(s.kind, nt_abi::SyncKind::Event | nt_abi::SyncKind::Semaphore) {
        return 0;
    }
    let Some(slot) = crate::sync::Engine::fast_slot(&s.obj) else { return 0 };
    fs::Entry {
        kind: slot.kind,
        // EVENT_MODIFY_STATE and SEMAPHORE_MODIFY_STATE are one bit.
        modify: e.access.0 & nt_types::sync::event::MODIFY_STATE != 0,
        synchronize: e.access.0 & a::SYNCHRONIZE != 0,
        slot: slot.index,
        tag: slot.tag,
    }
    .encode()
}

impl HandleTable {
    pub const DEFAULT_LIMIT: usize = 4096;

    pub fn new(limit: usize) -> Self {
        Self { slots: Vec::new(), live: 0, limit, fast: None }
    }

    /// Mirror the table into `arena` (D421): every entry now, and every
    /// change from now on.
    pub fn attach_fast(&mut self, arena: Arc<crate::fastsync::Arena>) {
        for (i, e) in self.slots.iter().enumerate() {
            arena.publish(i, e.as_ref().map_or(0, fast_entry));
        }
        self.fast = Some(arena);
    }

    fn publish(&self, i: usize) {
        if let Some(arena) = &self.fast {
            arena.publish(i, self.slots[i].as_ref().map_or(0, fast_entry));
        }
    }

    fn index(h: Handle) -> Result<usize, NtStatus> {
        if h.is_negative() || h.0 < 4 {
            return Err(NtStatus::INVALID_HANDLE);
        }
        Ok(((h.0 & !3) / 4 - 1) as usize)
    }

    /// Insert an object, returning the lowest free handle value.
    pub fn insert(&mut self, object: Object, access: Access) -> Result<Handle, NtStatus> {
        self.insert_entry(Entry { object, access, inherit: false, protect: false })
    }

    /// Insert at exactly `h` (an inherited handle, D271): refused if `h` is
    /// not a valid value or is in use.
    pub fn insert_at(&mut self, h: Handle, entry: Entry) -> Result<(), NtStatus> {
        let i = Self::index(h)?;
        if h.0 & 3 != 0 || self.live >= self.limit || i >= self.limit * 4 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        if self.slots.len() <= i {
            self.slots.resize_with(i + 1, || None);
        }
        if self.slots[i].is_some() {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        self.slots[i] = Some(entry);
        self.live += 1;
        self.publish(i);
        Ok(())
    }

    /// Every handle value in use, lowest first.
    pub fn values(&self) -> Vec<Handle> {
        self.slots.iter().enumerate().filter(|(_, e)| e.is_some()).map(|(i, _)| Handle((i as u64 + 1) * 4)).collect()
    }

    /// Can one more handle be inserted?
    pub fn has_room(&self) -> bool {
        self.live < self.limit
    }

    pub fn insert_entry(&mut self, entry: Entry) -> Result<Handle, NtStatus> {
        if self.live >= self.limit {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        let i = match self.slots.iter().position(Option::is_none) {
            Some(i) => i,
            None => {
                self.slots.push(None);
                self.slots.len() - 1
            }
        };
        self.slots[i] = Some(entry);
        self.live += 1;
        self.publish(i);
        Ok(Handle((i as u64 + 1) * 4))
    }

    pub fn get(&self, h: Handle) -> Result<&Entry, NtStatus> {
        let i = Self::index(h)?;
        self.slots.get(i).and_then(Option::as_ref).ok_or(NtStatus::INVALID_HANDLE)
    }

    pub fn get_mut(&mut self, h: Handle) -> Result<&mut Entry, NtStatus> {
        let i = Self::index(h)?;
        self.slots.get_mut(i).and_then(Option::as_mut).ok_or(NtStatus::INVALID_HANDLE)
    }

    pub fn remove(&mut self, h: Handle) -> Result<Entry, NtStatus> {
        let i = Self::index(h)?;
        let e = self.slots.get_mut(i).and_then(Option::take).ok_or(NtStatus::INVALID_HANDLE)?;
        self.live -= 1;
        self.publish(i);
        Ok(e)
    }

    /// Outstanding I/O also retains Arc references; count actual handles
    /// when deciding whether a close releases the object's byte-range locks.
    pub fn contains_file(&self, file: &Arc<FileObject>) -> bool {
        self.slots.iter().flatten().any(|e| matches!(&e.object, Object::File(f) if Arc::ptr_eq(f, file)))
    }

    /// Is a handle to the socket `s` still open? (Blocked calls hold it
    /// too, D749.)
    pub fn contains_socket(&self, s: &Arc<crate::sockets::Socket>) -> bool {
        self.slots.iter().flatten().any(|e| matches!(&e.object, Object::Socket(q) if Arc::ptr_eq(q, s)))
    }

    /// Is a handle to the base object `o` still open?
    pub fn contains_base(&self, o: &Arc<crate::base::BaseObject>) -> bool {
        self.slots.iter().flatten().any(|e| matches!(&e.object, Object::Base(q) if Arc::ptr_eq(o, q)))
    }

    /// Is a handle to the key object `k` still open?
    pub fn contains_key(&self, k: &Arc<crate::registry::KeyObject>) -> bool {
        self.slots.iter().flatten().any(|e| matches!(&e.object, Object::Key(q) if Arc::ptr_eq(k, q)))
    }

    /// The open handles to keys.
    pub fn keys(&self) -> impl Iterator<Item = &Arc<crate::registry::KeyObject>> {
        self.slots.iter().flatten().filter_map(|e| match &e.object {
            Object::Key(k) => Some(k),
            _ => None,
        })
    }

    /// Is a handle to completion port `p` still open?
    pub fn contains_port(&self, p: &Arc<crate::ports::PortObject>) -> bool {
        self.slots.iter().flatten().any(|e| matches!(&e.object, Object::IoCompletion(q) if Arc::ptr_eq(p, q)))
    }

    pub fn len(&self) -> usize {
        self.live
    }

    pub fn is_empty(&self) -> bool {
        self.live == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj() -> Object {
        Object::StdStream(StdStream::Stdout)
    }

    #[test]
    fn values_are_multiples_of_four_from_four() {
        let mut t = HandleTable::new(8);
        assert_eq!(t.insert(obj(), Access::WRITE).unwrap(), Handle(4));
        assert_eq!(t.insert(obj(), Access::WRITE).unwrap(), Handle(8));
        t.remove(Handle(4)).unwrap();
        // Lowest free value is reused.
        assert_eq!(t.insert(obj(), Access::WRITE).unwrap(), Handle(4));
    }

    #[test]
    fn forged_and_stale_handles_are_invalid() {
        let mut t = HandleTable::new(8);
        let h = t.insert(obj(), Access::WRITE).unwrap();
        for bad in [0, 1, 2, 3, 0x1000, u64::MAX, u64::MAX - 1, u64::MAX - 2, 1 << 63] {
            assert_eq!(t.get(Handle(bad)).unwrap_err(), NtStatus::INVALID_HANDLE, "{bad:#x}");
        }
        t.remove(h).unwrap();
        assert_eq!(t.get(h).unwrap_err(), NtStatus::INVALID_HANDLE, "closed handle reused");
        assert_eq!(t.remove(h).unwrap_err(), NtStatus::INVALID_HANDLE, "double close");
    }

    #[test]
    fn tag_bits_are_ignored() {
        let mut t = HandleTable::new(8);
        let h = t.insert(obj(), Access::WRITE).unwrap();
        assert!(t.get(Handle(h.0 | 3)).is_ok());
    }

    #[test]
    fn table_is_bounded() {
        let mut t = HandleTable::new(2);
        t.insert(obj(), Access::WRITE).unwrap();
        t.insert(obj(), Access::WRITE).unwrap();
        assert_eq!(t.insert(obj(), Access::WRITE).unwrap_err(), NtStatus::INSUFFICIENT_RESOURCES);
    }
}
