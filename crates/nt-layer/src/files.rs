//! File handlers: read, write, the information classes, directory scans,
//! flush, volume information and byte-range locks (plan M3, M4).
//!
//! Every file is synchronous, so each file object has a file pointer.
//! Reads and writes use positional I/O on the host fd with the broker's
//! position, so two opens of the same file keep independent pointers, as
//! on Windows, while duplicated handles share one.
//!
//! What the guest learns about host files is limited to their names (as
//! the guest spelled them or the directory lists them), sizes, times and
//! the owner-write bit (`FILE_ATTRIBUTE_READONLY`). File ids are synthetic
//! ([`FileIds`]), and the volume is a fixed virtual one ([`VOLUME_SERIAL`],
//! [`VOLUME_BYTES`]): no host inode numbers, device numbers or disk sizes
//! (D58).

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Seek, Write};
use std::os::unix::fs::{FileExt, MetadataExt, PermissionsExt};
use std::sync::{Arc, Mutex};

use nt_abi::{NtReply, NtRequest};
use std::sync::atomic::Ordering;

use core::mem::offset_of;

use guest_mem::to_bytes;
use nt_types::abi::{
    FileAllInformation, FileAttributeTagInformation, FileBasicInformation, FileBothDirInformation,
    FileCompletionInformation, FileDirectoryInformation, FileFsAttributeInformation, FileFsDeviceInformation,
    FileFsFullSizeInformation, FileFsSizeInformation, FileFsVolumeInformation, FileFullDirInformation,
    FileIdBothDirInformation, FileIdFullDirInformation, FileIdInformation, FileNameInformation, FileNamesInformation,
    FileNetworkOpenInformation, FileRenameInformation, FileStandardInformation, FileStreamInformation, Plain,
};
use nt_types::file::{
    FILE_USE_FILE_POINTER_POSITION, FILE_WRITE_TO_END_OF_FILE, access as acc, attribute as attr, device,
    disposition_ex, fs_class, info_class as ic, options as opt, rename_ex,
};
use nt_types::{Handle, NtStatus};
use sys::fs::Stat;

use crate::console::ConsoleHandle;
use crate::handles::{DirEntry, DirScan, FileObject};
use crate::vfs::{self, NtPath, Vfs};
use crate::{Access, CallCtx, NtLayer, Object, StdStream, known_file_class, pending};
use nt_types::sync::event as event_access;

/// The outcome of a read that did not fail.
#[derive(Debug)]
pub(crate) enum ReadResult {
    Data(Vec<u8>),
    /// Part of a message that did not fit (`STATUS_BUFFER_OVERFLOW`, D284).
    Partial(Vec<u8>),
    /// Nothing to read at the offset (`STATUS_END_OF_FILE`).
    EndOfFile,
}

/// The serial number of the virtual C: volume (`GetVolumeInformation`).
pub const VOLUME_SERIAL: u32 = 0x4D57_494E;
/// The size of the virtual volume, and what is free on it (D58).
pub const VOLUME_BYTES: u64 = 64 << 30;
pub const VOLUME_FREE_BYTES: u64 = 32 << 30;
const SECTOR: u32 = 512;
const SECTORS_PER_CLUSTER: u32 = 8;
const CLUSTER: u64 = (SECTOR * SECTORS_PER_CLUSTER) as u64;

/// `FILE_CASE_PRESERVED_NAMES | FILE_UNICODE_ON_DISK |
/// FILE_SUPPORTS_SPARSE_FILES`: what the virtual file system really does
/// (names keep their case and are Unicode; sparse files since D302; there
/// are no ACLs, streams, compression or hard links).
const FS_ATTRIBUTES: u32 = 0x0000_0046;

/// Synthetic file ids: the guest sees small numbers in the order files are
/// first asked about, never host inode numbers.
#[derive(Debug, Default)]
pub struct FileIds {
    ids: HashMap<(u64, u64), u64>,
    /// Where the file of an id handed to the guest was last seen, for an
    /// open by id (D1120).
    homes: HashMap<u64, Home>,
}

/// The device and inode a file id stands for, and its path then: `dir`, or
/// `name` in it.
#[derive(Debug)]
struct Home {
    key: (u64, u64),
    dir: Arc<NtPath>,
    name: Option<Box<str>>,
}

impl FileIds {
    const FIRST: u64 = 0x1_0000;
    const MAX: usize = 1 << 20;

    pub fn id(&mut self, m: &Stat) -> u64 {
        self.id_of((m.dev(), m.ino()))
    }

    /// The id of a host file by its device and inode (a watch's cache of a
    /// name that is gone, D300).
    pub fn id_of(&mut self, key: (u64, u64)) -> u64 {
        let next = Self::FIRST + self.ids.len() as u64;
        if self.ids.len() >= Self::MAX {
            return *self.ids.get(&key).unwrap_or(&0);
        }
        *self.ids.entry(key).or_insert(next)
    }

    /// Remember that the file `m` (whose id the guest is given) is at `dir`,
    /// or at `name` in it.
    fn seen(&mut self, m: &Stat, dir: &Arc<NtPath>, name: Option<&str>) {
        let id = self.id(m);
        if id != 0 {
            self.homes.insert(id, Home { key: (m.dev(), m.ino()), dir: dir.clone(), name: name.map(Into::into) });
        }
    }

    /// The path and the identity (device, inode) of the file `id`, if the
    /// guest was given it (D1120).
    pub(crate) fn home(&self, id: u64) -> Option<(NtPath, (u64, u64))> {
        let h = self.homes.get(&id)?;
        let path = match &h.name {
            Some(n) => vfs::normalize_relative(&h.dir, n).ok()?,
            None => NtPath::clone(&h.dir),
        };
        Some((path, h.key))
    }

    /// The file `key` was renamed to `path`.
    fn moved(&mut self, key: (u64, u64), path: &NtPath) {
        if let Some(h) = self.ids.get(&key).and_then(|id| self.homes.get_mut(id)) {
            (h.dir, h.name) = (Arc::new(path.clone()), None);
        }
    }
}

/// The process's file-id table, shared with directory watches (D300): a
/// plain mutex, never held while another lock is taken.
pub type SharedIds = Arc<Mutex<FileIds>>;

/// The id of `m` in the shared table.
pub(crate) fn file_id(ids: &SharedIds, m: &Stat) -> u64 {
    ids.lock().unwrap_or_else(|p| p.into_inner()).id(m)
}

/// Live opens of the same inode serialize data operations. In particular,
/// two independent append handles must not select the same end-of-file.
#[derive(Debug, Default)]
pub(crate) struct IoLocks(HashMap<(u64, u64), std::sync::Weak<Mutex<()>>>);

impl IoLocks {
    /// The lock of the inode `key` (device, inode), from the open's own
    /// stat (D390).
    pub fn for_key(&mut self, key: (u64, u64)) -> Arc<Mutex<()>> {
        if let Some(lock) = self.0.get(&key).and_then(std::sync::Weak::upgrade) {
            return lock;
        }
        self.0.retain(|_, lock| lock.strong_count() > 0);
        let lock = Arc::new(Mutex::new(()));
        self.0.insert(key, Arc::downgrade(&lock));
        lock
    }
}

pub(crate) fn io_status(e: &std::io::Error) -> NtStatus {
    match e.kind() {
        ErrorKind::BrokenPipe => NtStatus::PIPE_BROKEN,
        ErrorKind::StorageFull | ErrorKind::FileTooLarge | ErrorKind::QuotaExceeded => NtStatus::DISK_FULL,
        ErrorKind::PermissionDenied => NtStatus::ACCESS_DENIED,
        _ => NtStatus::UNSUCCESSFUL,
    }
}

fn put(b: &mut [u8], off: usize, v: &[u8]) {
    b[off..off + v.len()].copy_from_slice(v);
}

/// Look up a handle for a file operation: pseudo-handles are processes or
/// threads, not files.
fn entry(b: &mut NtLayer, h: Handle) -> Result<&mut crate::handles::Entry, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    b.handles.get_mut(h)
}

/// A file object and the access its handle grants.
pub(crate) fn file_of(b: &mut NtLayer, h: Handle) -> Result<(Arc<FileObject>, Access), NtStatus> {
    let e = entry(b, h)?;
    match &e.object {
        Object::File(f) => Ok((f.clone(), e.access)),
        Object::Process
        | Object::Thread(_)
        | Object::Sync(_)
        | Object::Section(_)
        | Object::IoCompletion(_)
        | Object::Child(_)
        | Object::ChildThread(_)
        | Object::Key(_)
        | Object::Token(_)
        | Object::Job(_)
        | Object::GpuShared(_)
        | Object::KeyedEvent(_)
        | Object::Namespace(_)
        | Object::Base(_) => Err(NtStatus::OBJECT_TYPE_MISMATCH),
        Object::StdStream(_)
        | Object::NullDevice(_)
        | Object::NamedPipeRoot(_)
        | Object::CngDevice(_)
        | Object::Socket(_)
        | Object::Console(_) => Err(NtStatus::INVALID_DEVICE_REQUEST),
    }
}

/// The offset an explicit `ByteOffset` asks for, or `None` for the file
/// pointer.
fn explicit_offset(byte_offset: Option<i64>) -> Result<Option<u64>, NtStatus> {
    match byte_offset {
        None | Some(FILE_USE_FILE_POINTER_POSITION) => Ok(None),
        Some(o) if o >= 0 => Ok(Some(o as u64)),
        Some(_) => Err(NtStatus::INVALID_PARAMETER),
    }
}

/// An owned operation run without the NT-layer lock (D95). Handle
/// resolution and access checks run under the lock; stream locks, per-file
/// serialization and host I/O do not. Closing/reusing a handle cannot
/// redirect an already resolved operation.
///
/// A read or write is a pending request ([`crate::pending`], D255): this is
/// its blocking executor, which owns the request's staging until its one
/// terminal completion. Flush and the position/size classes stay plain
/// synchronous operations.
pub struct IoOp {
    target: Target,
    work: Work,
}

/// What an operation acts on, resolved under the lock.
struct Target {
    object: Object,
    access: Access,
    reader: Option<Arc<Mutex<Box<dyn Read + Send>>>>,
    writer: Option<Arc<Mutex<Box<dyn Write + Send>>>>,
    locks: Arc<crate::locks::Locks>,
    /// For a size change only (`Work::Other`).
    sections: Option<crate::sections::Registry>,
}

enum Work {
    /// A submitted read or write request.
    Data(pending::Job),
    /// A read or write of a synchronous file object that notifies nothing
    /// (D312): no request is recorded. `round`: its staging bound (D985).
    Direct { operation: pending::Operation, io_status: u64, buffer: u64, round: usize },
    /// A request whose outcome was known under the lock (a notify request
    /// with recorded changes, D297): published as it is.
    Done(pending::Completion),
    /// `NtFlushBuffersFile`, `NtSetInformationFile` (position, sizes).
    Other(NtRequest),
    /// A synchronous request its calling thread tries now, then waits for
    /// on the executor, where a cancel reaches it (D361).
    Wait { job: pending::Job, file: Arc<FileObject>, executor: Arc<dyn pending::Executor> },
    /// An asynchronous regular-file read its calling thread tries without
    /// waiting (D392): completed now when the page cache holds its bytes,
    /// else given to the executor and pended.
    Try { job: pending::Job, file: Arc<FileObject>, executor: Arc<dyn pending::Executor> },
    /// A console read (D652 item 3): it waits on its own thread, where a
    /// cancel reaches it.
    Console(Box<crate::console::input::ReadOp>),
}

/// A waited request (D361) its calling thread could not complete without
/// waiting: the NT layer hands it to the executor under its lock
/// ([`crate::NtLayer::hand_off`]).
#[derive(Debug)]
pub struct HandOff {
    pub(crate) job: pending::Job,
    pub(crate) file: Arc<FileObject>,
    pub(crate) executor: Arc<dyn pending::Executor>,
    /// A held asynchronous request (D392): pended on the executor, not
    /// waited for.
    pub(crate) asynchronous: bool,
}

impl HandOff {
    /// It ends cancelled, without reaching the executor.
    pub(crate) fn cancelled(self) -> IoWait {
        IoWait::Now(pending::Completion {
            id: self.job.id,
            result: Err(NtStatus::CANCELLED),
            staging: staging_of(self.job.operation),
        })
    }
}

/// What a waited request's caller waits for (D361).
#[derive(Debug)]
pub enum IoWait {
    /// Its terminal completion is known already (cancelled before the
    /// hand-off, refused by the executor, or no longer served).
    Now(pending::Completion),
    /// The executor has it; its completion comes to the waiter.
    Wait(Arc<pending::Waiter>),
    /// The executor has an asynchronous request (D392): the call returns
    /// `STATUS_PENDING` and the outcome is published from the executor.
    Pended,
}

impl IoWait {
    /// Wait without the NT-layer lock for the terminal completion, which the
    /// caller publishes as an immediate request's.
    pub fn run(self) -> pending::Completion {
        match self {
            IoWait::Now(c) => c,
            IoWait::Wait(w) => w.wait(),
            IoWait::Pended => unreachable!("only an asynchronous hand-off pends"),
        }
    }
}

/// The staging an operation gives back when it ends without running.
fn staging_of(op: pending::Operation) -> Vec<u8> {
    match op {
        pending::Operation::Write { data, .. } => data,
        pending::Operation::Read { .. }
        | pending::Operation::Listen
        | pending::Operation::Notify { .. }
        | pending::Operation::Control { .. }
        | pending::Operation::Random { .. }
        | pending::Operation::KeyNotify
        | pending::Operation::Flush
        | pending::Operation::Socket(_) => Vec::new(),
    }
}

/// Hand a waited request to its executor under the NT-layer lock (D361):
/// a cancel that came while the caller held it ends it now; otherwise the
/// executor's completion goes to the returned waiter.
pub(crate) fn hand_off(b: &mut NtLayer, h: HandOff) -> IoWait {
    let HandOff { job, file, executor, asynchronous } = h;
    let id = job.id;
    if asynchronous {
        return release_to_executor(b, job, file, executor);
    }
    let waiter = Arc::new(pending::Waiter::default());
    match b.pending.hand_off(id, waiter.clone()) {
        Ok(Ok(())) => {}
        Ok(Err(())) => {
            return IoWait::Now(pending::Completion {
                id,
                result: Err(NtStatus::CANCELLED),
                staging: staging_of(job.operation),
            });
        }
        Err(e) => unreachable!("a waited request held by its caller: {e:?}"),
    }
    match executor.submit(pending::AsyncJob { job, file }) {
        Ok(()) => IoWait::Wait(waiter),
        Err((back, status)) => {
            let _ = b.pending.take_waiter(id);
            IoWait::Now(pending::Completion { id, result: Err(status), staging: staging_of(back.job.operation) })
        }
    }
}

/// A held asynchronous request its caller could not complete (D392) goes
/// to the executor and pends, as it would have without the try; a cancel
/// that came meanwhile ends it now, and an executor that refuses it ends it
/// with the refusal, both as immediate requests.
fn release_to_executor(
    b: &mut NtLayer,
    job: pending::Job,
    file: Arc<FileObject>,
    executor: Arc<dyn pending::Executor>,
) -> IoWait {
    let id = job.id;
    match b.pending.release(id) {
        Ok(Ok(())) => {}
        Ok(Err(())) => {
            return IoWait::Now(pending::Completion {
                id,
                result: Err(NtStatus::CANCELLED),
                staging: staging_of(job.operation),
            });
        }
        Err(e) => unreachable!("a held request released by its caller: {e:?}"),
    }
    match executor.submit(pending::AsyncJob { job, file }) {
        Ok(()) => {
            b.pending.pend(id).expect("a submitted request of an asynchronous file object");
            IoWait::Pended
        }
        Err((back, status)) => {
            IoWait::Now(pending::Completion { id, result: Err(status), staging: staging_of(back.job.operation) })
        }
    }
}

/// The executor a synchronous request waits on (D361), if one runs: with
/// the ring disabled or failed there is none, and the blocking executor
/// runs the request as before (D257: synchronous file objects never
/// needed the ring).
pub(crate) fn wait_executor(b: &NtLayer) -> Option<Arc<dyn pending::Executor>> {
    b.executor.clone().filter(|e| e.ready().is_ok())
}

/// Record a synchronous request its calling thread waits for on the
/// executor (D361), submitted (its event reset) and held by the caller,
/// who tries it before the hand-off.
pub(crate) fn waited_op(
    b: &mut NtLayer,
    p: pending::Prepare,
    waited: pending::Waited,
    file: Arc<FileObject>,
    executor: Arc<dyn pending::Executor>,
) -> Result<IoOp, NtStatus> {
    let (object, access) = (p.file.clone(), p.access);
    let id = b.pending.prepare(p)?;
    b.pending.set_waited(id, waited).expect("a request just prepared");
    let mut job = b.submit_request(id);
    // A serial port's requests have an order (D1305).
    if file.serial.is_some() {
        crate::serial::begin(&file, &mut job);
    }
    Ok(io_op(b, object, access, Work::Wait { job, file, executor }))
}

impl std::fmt::Debug for IoOp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.work {
            Work::Data(job) => f.debug_struct("IoOp").field("job", job).finish_non_exhaustive(),
            Work::Direct { operation, .. } => f.debug_struct("IoOp").field("direct", operation).finish_non_exhaustive(),
            Work::Other(request) => f.debug_struct("IoOp").field("request", request).finish_non_exhaustive(),
            Work::Done(c) => f.debug_struct("IoOp").field("done", c).finish_non_exhaustive(),
            Work::Wait { job, .. } => f.debug_struct("IoOp").field("wait", job).finish_non_exhaustive(),
            Work::Try { job, .. } => f.debug_struct("IoOp").field("try", job).finish_non_exhaustive(),
            Work::Console(op) => f.debug_struct("IoOp").field("console", op).finish_non_exhaustive(),
        }
    }
}

fn io_op(b: &NtLayer, object: Object, access: Access, work: Work) -> IoOp {
    // A console handle reads and writes its console's terminal (D651
    // item 1).
    let reader = match &object {
        Object::StdStream(StdStream::Stdin) => Some(b.streams.stdin.clone()),
        _ => None,
    };
    let writer = match &object {
        Object::StdStream(StdStream::Stdout) => Some(b.streams.stdout.clone()),
        Object::StdStream(StdStream::Stderr) => Some(b.streams.stderr.clone()),
        Object::Console(ConsoleHandle { output: true, console: Some(c), .. }) => Some(c.writer()),
        _ => None,
    };
    IoOp {
        target: Target {
            sections: matches!(work, Work::Other(_)).then(|| b.sections.clone()),
            object,
            access,
            reader,
            writer,
            locks: b.locks.clone(),
        },
        work,
    }
}

/// A request the blocking executor runs (a synchronous notify request,
/// D297).
pub(crate) fn job_op(b: &NtLayer, object: Object, access: Access, job: pending::Job) -> IoOp {
    io_op(b, object, access, Work::Data(job))
}

/// A console read (D652 item 3).
pub(crate) fn console_op(b: &NtLayer, object: Object, access: Access, op: crate::console::input::ReadOp) -> IoOp {
    io_op(b, object, access, Work::Console(Box::new(op)))
}

/// A request whose terminal completion is already known (D297).
pub(crate) fn done_op(b: &NtLayer, object: Object, access: Access, c: pending::Completion) -> IoOp {
    io_op(b, object, access, Work::Done(c))
}

/// Flush and the position/size information classes.
pub(crate) fn prepare_io(b: &mut NtLayer, request: NtRequest) -> Result<IoOp, NtStatus> {
    let h = match &request {
        NtRequest::FlushBuffersFile { file, .. } | NtRequest::SetInformationFile { file, .. } => *file,
        _ => unreachable!("only synchronous flush and information operations"),
    };
    let (access, object) = entry(b, h).map(|e| (e.access, e.object.clone()))?;
    Ok(io_op(b, object, access, Work::Other(request)))
}

/// The sector size `FILE_NO_INTERMEDIATE_BUFFERING` I/O is a multiple of
/// (the virtual volume's, D58).
const SECTOR_SIZE: u64 = SECTOR as u64;

/// What [`prepare_data`] made of a read or write.
#[derive(Debug)]
pub enum Prepared {
    /// Run it on the calling thread without the NT-layer lock (D95, D255).
    Block(IoOp),
    /// The asynchronous executor has it (D257): the call returns
    /// `STATUS_PENDING` and the outcome comes by publication.
    Pending,
}

/// The event of a request's notification: an event with
/// `EVENT_MODIFY_STATE`, or none.
pub(crate) fn event_of(b: &mut NtLayer, notify: nt_abi::IoNotify) -> Result<Option<crate::sync::SyncObject>, NtStatus> {
    Ok(match notify.event {
        Handle::NULL => None,
        h => Some(crate::waits::sync_of(b, h, nt_abi::SyncKind::Event, event_access::MODIFY_STATE)?.obj.clone()),
    })
}

/// A file object's I/O mode (D260).
pub(crate) fn mode_of(object: &Object) -> pending::Mode {
    match object {
        Object::File(f) if f.mode & (opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT) == 0 => {
            pending::Mode::Asynchronous
        }
        _ => pending::Mode::Synchronous,
    }
}

/// Where an object that can have a completion port keeps it, and its
/// notification modes: a file object (D267) or a socket (D1657).
type CompletionCell<'a> = (&'a Mutex<Option<crate::ports::Association>>, &'a std::sync::atomic::AtomicU32);

fn completion_cell(object: &Object) -> Option<CompletionCell<'_>> {
    match object {
        Object::File(f) => Some((&f.completion, &f.completion_modes)),
        Object::Socket(s) => Some((&s.completion, &s.completion_modes)),
        _ => None,
    }
}

/// The APC routine and the completion port of a request's notification.
pub(crate) fn apc_and_port(
    object: &Object,
    notify: nt_abi::IoNotify,
    mode: pending::Mode,
) -> Result<(Option<pending::ApcDescriptor>, Option<pending::PortAssociation>), NtStatus> {
    let apc = (notify.apc_routine != 0)
        .then_some(pending::ApcDescriptor { routine: notify.apc_routine, context: notify.apc_context });
    // A file object with a completion port refuses an APC routine
    // (ReadFileEx/WriteFileEx), observed natively (D269).
    let cell = completion_cell(object);
    let ported = |c: &Mutex<Option<crate::ports::Association>>| c.lock().unwrap_or_else(|e| e.into_inner()).is_some();
    if apc.is_some() && cell.is_some_and(|(c, _)| ported(c)) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    // The file object's completion port, for a call with no APC routine and
    // a nonzero ApcContext (D267 item 5; kernelbase passes 0 for an event
    // with its low bit set, D260).
    let port = match cell {
        Some((c, modes)) if apc.is_none() && notify.apc_context != 0 => {
            c.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|a| pending::PortAssociation {
                port: a.port.clone(),
                key: a.key,
                context: notify.apc_context,
                skip_on_success: mode == pending::Mode::Asynchronous
                    && modes.load(Ordering::Relaxed)
                        & nt_types::file::completion_modes::SKIP_COMPLETION_PORT_ON_SUCCESS
                        != 0,
            })
        }
        _ => None,
    };
    Ok((apc, port))
}

/// `NtReadFile` and `NtWriteFile` (D255): resolve and check everything the
/// call can refuse before the operation begins, record the request, submit
/// it (which resets its event) and hand its job to the blocking executor.
///
/// The outcome of a synchronous transfer (D312), published under the
/// NT-layer lock as an immediate request's would be (D255, D263).
#[derive(Debug)]
pub struct Transfer {
    result: Result<(NtStatus, u64), NtStatus>,
    /// A read's data; empty for a write.
    data: Vec<u8>,
    io_status: u64,
    buffer: u64,
}

impl Transfer {
    /// A read's data to its buffer, then the `IO_STATUS_BLOCK`
    /// (Information, then Status). A failure without a transfer writes
    /// nothing; a faulting copy stops the copies and is the status.
    pub(crate) fn publish(self, out: &mut dyn pending::CopyOut) -> NtStatus {
        let status = self.copy_out(out);
        // A read's staging goes back for the thread's next read.
        if self.data.capacity() != 0 && self.data.capacity() <= READ_BUFFER_KEEP {
            READ_BUFFER.set(self.data);
        }
        status
    }

    fn copy_out(&self, out: &mut dyn pending::CopyOut) -> NtStatus {
        let (status, information) = match self.result {
            Ok(r) => r,
            Err(s) => return s,
        };
        let n = (information as usize).min(self.data.len());
        // The data, then the IO_STATUS_BLOCK's Information, then its Status
        // (D263), in one batch that stops at the first fault (D45).
        let iosb = nt_abi::IosbImage::new(self.io_status, status, information);
        let parts = [(self.buffer, &self.data[..n]), iosb.information(), iosb.status()];
        if out.write_parts(&parts).is_err() {
            return NtStatus::ACCESS_VIOLATION;
        }
        status
    }
}

/// A synchronous transfer the gateway runs without decoding a request
/// (D312): the resolved file object, run on the calling thread.
pub struct FastIo {
    file: Arc<FileObject>,
    /// A write handle without `FILE_WRITE_DATA` appends.
    append_only: bool,
    write: bool,
    length: usize,
    byte_offset: Option<i64>,
    io_status: u64,
    buffer: u64,
    /// A read's or write's largest round (D983, D985).
    round: usize,
}

impl std::fmt::Debug for FastIo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FastIo").field("write", &self.write).field("length", &self.length).finish_non_exhaustive()
    }
}

/// [`FastIo`] for `t` if [`prepare_data`] would make it a direct transfer
/// (D312) and nothing about it is unusual; `None` sends the call down the
/// ordinary path, which checks and reports everything itself. Nothing has
/// happened either way.
pub(crate) fn fast_io(b: &mut NtLayer, t: &nt_abi::Transfer, byte_offset: Option<i64>) -> Option<FastIo> {
    if t.notify.event != Handle::NULL || t.notify.apc_routine != 0 || t.file.is_pseudo() {
        return None;
    }
    let e = b.handles.get_mut(t.file).ok()?;
    let access = e.access;
    let Object::File(f) = &e.object else { return None };
    let sync = opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT;
    // A HID collection's reads and writes are a pipe's (D942): never fast.
    if f.pipe.is_some()
        || f.hid.is_some()
        || f.mailslot.is_some()
        || f.serial.is_some()
        || f.is_dir
        || f.mode & sync == 0
        || f.mode & opt::FILE_NO_INTERMEDIATE_BUFFERING != 0
    {
        return None;
    }
    let allowed = if t.write { access.intersects(Access::WRITE) } else { access.contains(Access::READ) };
    if !allowed || explicit_offset_or_special(byte_offset).is_err() {
        return None;
    }
    // A synchronous file object has no completion port (D269), so there is
    // no packet to post.
    let file = f.clone();
    // A read or write stages at most one round at a time (D983, D985).
    b.pending.admits(t.length.min(t.round)).ok()?;
    Some(FastIo {
        file,
        append_only: access.0 & acc::FILE_WRITE_DATA == 0,
        write: t.write,
        length: t.length,
        byte_offset,
        io_status: t.io_status,
        buffer: t.buffer,
        round: t.round.max(1),
    })
}

thread_local! {
    /// The calling thread's read staging for fast transfers, kept between
    /// calls up to [`READ_BUFFER_KEEP`] bytes.
    static READ_BUFFER: std::cell::Cell<Vec<u8>> = const { std::cell::Cell::new(Vec::new()) };
}

/// The largest read staging a thread keeps.
const READ_BUFFER_KEEP: usize = 64 * 1024;

impl FastIo {
    /// The host read, or the write of `data` (the write's guest data), in
    /// the file's serialization, without the NT-layer lock.
    /// `locks` are the process's byte-range locks (the NT layer's, D289).
    /// A read goes straight into the guest's buffer (`mem`) for as much as
    /// the host's page cache holds (D827), and through the thread's staging
    /// for the rest, in rounds of at most `round` bytes (D983).
    pub fn run(self, data: &[u8], locks: &crate::locks::Locks, mem: &dyn guest_mem::GuestMemory) -> Transfer {
        let f = &*self.file;
        let _serial = f.io.lock().unwrap_or_else(|p| p.into_inner());
        if self.write {
            return self.write(f, data, locks, mem);
        }
        self.read(f, locks, mem)
    }

    /// The write of [`FastIo::run`]: `data` is its first round. A write of
    /// a regular file longer than one round copies each later round in from
    /// the guest's buffer as it runs (D985), at most one round at a time,
    /// from the file position the last one left. A fault in that copy is
    /// the write's `STATUS_ACCESS_VIOLATION`, with no `IO_STATUS_BLOCK`
    /// written; the rounds already written stay written.
    fn write(
        &self,
        f: &FileObject,
        data: &[u8],
        locks: &crate::locks::Locks,
        mem: &dyn guest_mem::GuestMemory,
    ) -> Transfer {
        let (mut done, mut offset, mut append_only) = (0usize, self.byte_offset, self.append_only);
        let mut next = Vec::new();
        let result = loop {
            let round = if done == 0 { data } else { &next[..] };
            match write_file(f, append_only, locks, round, offset) {
                Ok(n) => done += n,
                Err(s) => break Err(s),
            }
            if done >= self.length {
                break Ok((NtStatus::SUCCESS, done as u64));
            }
            next.resize((self.length - done).min(self.round), 0);
            if mem.read(self.buffer + done as u64, &mut next).is_err() {
                break Err(NtStatus::ACCESS_VIOLATION);
            }
            offset = Some(f.position() as i64);
            append_only = false;
        };
        Transfer { result, data: Vec::new(), io_status: self.io_status, buffer: self.buffer }
    }

    /// The read of [`FastIo::run`]. A synchronous read of a regular file
    /// returns every byte asked for up to the end of the file, however long
    /// the read (D983): a round that filled its part goes on with the next
    /// part from the file position it left. A staged round that is not the
    /// last is copied to the guest before the next begins; the last one's
    /// staging is the [`Transfer`]'s.
    fn read(&self, f: &FileObject, locks: &crate::locks::Locks, mem: &dyn guest_mem::GuestMemory) -> Transfer {
        let mut done = 0;
        let mut offset = self.byte_offset;
        loop {
            let want = (self.length - done).min(self.round);
            let at = self.buffer + done as u64;
            let (round, data, data_at) = match read_direct(f, locks, want, offset, at, mem) {
                Direct::Done(r) => (r, Vec::new(), at),
                Direct::Staged { offset, direct } => {
                    let buf = READ_BUFFER.take();
                    let r = match read_file(f, locks, want - direct, offset, buf) {
                        Ok(ReadResult::Data(buf)) => (Ok((NtStatus::SUCCESS, (direct + buf.len()) as u64)), buf),
                        Ok(ReadResult::Partial(buf)) => {
                            (Ok((NtStatus::BUFFER_OVERFLOW, (direct + buf.len()) as u64)), buf)
                        }
                        // The cached part was the whole file's rest.
                        Ok(ReadResult::EndOfFile) if direct > 0 => (Ok((NtStatus::SUCCESS, direct as u64)), Vec::new()),
                        Ok(ReadResult::EndOfFile) => (Ok((NtStatus::END_OF_FILE, 0)), Vec::new()),
                        Err(s) => (Err(s), Vec::new()),
                    };
                    (r.0, r.1, at + direct as u64)
                }
            };
            let result = match round {
                // A full round with more to read: its staging to the guest
                // now (a fault is the read's status, as the last copy's is),
                // then the next round from where this one left the file.
                Ok((NtStatus::SUCCESS, n)) if n as usize == want && done + want < self.length => {
                    if mem.write(data_at, &data).is_err() {
                        Err(NtStatus::ACCESS_VIOLATION)
                    } else {
                        done += want;
                        offset = Some(f.position() as i64);
                        continue;
                    }
                }
                // The end of the file after earlier rounds: what they read.
                Ok((NtStatus::END_OF_FILE, _)) if done > 0 => Ok((NtStatus::SUCCESS, done as u64)),
                Ok((status, n)) => Ok((status, done as u64 + n)),
                Err(s) => Err(s),
            };
            return Transfer { result, data, io_status: self.io_status, buffer: data_at };
        }
    }
}

/// What [`read_direct`] did.
enum Direct {
    /// The whole read, its status and size.
    Done(Result<(NtStatus, u64), NtStatus>),
    /// `direct` bytes are in the guest's buffer; the rest is staged from
    /// `offset`, the explicit offset of the next byte (the file position's
    /// when none was given and nothing was read).
    Staged { offset: Option<i64>, direct: usize },
}

/// A synchronous read of a regular file straight into the guest's buffer,
/// as far as the host's page cache holds the data (D827). Its checks,
/// offsets and position are [`read_file`]'s; a fault or an error hands the
/// whole read to [`read_file`], which reports it as it always has (the data
/// staged, then a faulting copy to the guest is the status).
fn read_direct(
    f: &FileObject,
    locks: &crate::locks::Locks,
    length: usize,
    byte_offset: Option<i64>,
    buffer: u64,
    mem: &dyn guest_mem::GuestMemory,
) -> Direct {
    use std::os::fd::AsFd;
    let staged = Direct::Staged { offset: byte_offset, direct: 0 };
    if f.is_dir || length == 0 {
        return staged;
    }
    let Ok(start) = explicit_offset(byte_offset).map(|o| o.unwrap_or(f.position())) else { return staged };
    if locks.check(f, start, length as u64, false).is_err() {
        return staged;
    }
    let room = usize::try_from((i64::MAX as u64).saturating_sub(start)).unwrap_or(usize::MAX);
    let want = length.min(room);
    let mut n = 0;
    while n < want {
        match mem.read_fd_cached(f.file.as_fd(), buffer + n as u64, want - n, start + n as u64) {
            guest_mem::ReadInto::Read(0) => break,
            guest_mem::ReadInto::Read(k) => n += k,
            guest_mem::ReadInto::WouldBlock if n > 0 => {
                f.set_position(start + n as u64);
                return Direct::Staged { offset: Some((start + n as u64) as i64), direct: n };
            }
            guest_mem::ReadInto::WouldBlock | guest_mem::ReadInto::Fault | guest_mem::ReadInto::Error(_) => {
                return staged;
            }
        }
    }
    if n == 0 {
        return Direct::Done(Ok((NtStatus::END_OF_FILE, 0)));
    }
    f.set_position(start + n as u64);
    Direct::Done(Ok((NtStatus::SUCCESS, n as u64)))
}

/// The order follows the I/O manager's: the file handle and its access,
/// then the event handle (an event with `EVENT_MODIFY_STATE`), then the
/// offset rules of the file object's mode, then the request bound.
pub(crate) fn prepare_data(b: &mut NtLayer, ctx: &CallCtx, request: NtRequest) -> Result<Prepared, NtStatus> {
    let (file, notify, io_status, buffer, operation) = match request {
        NtRequest::ReadFile { file, notify, io_status, buffer, length, byte_offset, .. } => {
            (file, notify, io_status.addr(), buffer.addr(), pending::Operation::Read { offset: byte_offset, length })
        }
        NtRequest::WriteFile { file, notify, io_status, data, buffer, length, byte_offset, .. } => (
            file,
            notify,
            io_status.addr(),
            buffer.addr(),
            pending::Operation::Write { offset: byte_offset, data, length },
        ),
        _ => unreachable!("only reads and writes"),
    };
    let (access, object) = entry(b, file).map(|e| (e.access, e.object.clone()))?;
    let (allowed, length, offset) = match &operation {
        pending::Operation::Read { offset, length } => (access.contains(Access::READ), *length, *offset),
        pending::Operation::Write { offset, length, .. } => (access.intersects(Access::WRITE), *length, *offset),
        pending::Operation::Listen => unreachable!("prepared by pipes::prepare_listen"),
        pending::Operation::Notify { .. } => unreachable!("prepared by dirnotify::prepare"),
        pending::Operation::Control { .. } => unreachable!("prepared by fsctl::prepare"),
        pending::Operation::Random { .. } => unreachable!("prepared by cng::prepare"),
        pending::Operation::KeyNotify => unreachable!("prepared by the registry"),
        pending::Operation::Flush => unreachable!("prepared by prepare_flush"),
        pending::Operation::Socket(_) => unreachable!("prepared by sockets::overlapped::prepare"),
    };
    if !allowed {
        return Err(NtStatus::ACCESS_DENIED);
    }
    if matches!(
        object,
        Object::Process
            | Object::Thread(_)
            | Object::Sync(_)
            | Object::Section(_)
            | Object::IoCompletion(_)
            | Object::Child(_)
            | Object::ChildThread(_)
            | Object::Key(_)
            | Object::Token(_)
            | Object::Job(_)
    ) {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    // A regular file's read or write moves the caller's whole length, in
    // rounds of at most `round` staged bytes (D985). Anything else keeps
    // one round: its read is shortened to it, as a pipe's or a console's
    // read may return less, and a longer write is refused, as before.
    let round = b.pending.round();
    let (operation, length) = match operation {
        pending::Operation::Read { offset, length } if length > round && !rounds_apply(&object) => {
            (pending::Operation::Read { offset, length: round }, round)
        }
        pending::Operation::Write { length, ref data, .. } if length > data.len() && !rounds_apply(&object) => {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        op => (op, length),
    };
    let event = event_of(b, notify)?;
    // A console input handle's read is the console's cooked read (D652
    // items 3 and 5); its write goes to the terminal below.
    if let (Object::Console(c @ ConsoleHandle { output: false, .. }), pending::Operation::Read { length, .. }) =
        (&object, &operation)
    {
        let (apc, _) = apc_and_port(&object, notify, pending::Mode::Synchronous)?;
        let op = crate::console::input::file_read(b, ctx, c.clone(), access, io_status, buffer, *length, event, apc)?;
        return Ok(Prepared::Block(op));
    }
    // A serial port's waits in the port's order; offsets mean nothing to it
    // (D1305).
    if let Object::File(f) = &object
        && f.serial.is_some()
    {
        let call = crate::serial::Call { notify, event, io_status, buffer, access };
        return crate::serial::prepare(b, ctx, f, call, operation);
    }
    let mode = mode_of(&object);
    // The I/O manager keeps a file position only for a synchronous file
    // object (documented for ZwReadFile/ZwWriteFile): an asynchronous one
    // needs an explicit offset, unless it is a pipe, where offsets mean
    // nothing (D282). A HID collection's reads and writes are a pipe's in
    // this (D942): no offsets, a read that waits for a report.
    // And a mailslot's (D1301).
    let hid = crate::hid::end_of(&object).is_some() || matches!(&object, Object::File(f) if f.mailslot.is_some());
    let is_pipe = crate::pipes::end_of(&object).is_some() || hid;
    if mode == pending::Mode::Asynchronous && !is_pipe && matches!(offset, None | Some(FILE_USE_FILE_POINTER_POSITION))
    {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    explicit_offset_or_special(offset)?;
    if let Object::File(f) = &object
        && f.mode & opt::FILE_NO_INTERMEDIATE_BUFFERING != 0
    {
        // Length and ByteOffset must be multiples of the sector size
        // (documented for ZwReadFile/ZwWriteFile). The file position stands
        // for an omitted offset; the end of file is not checked.
        let at = match offset {
            Some(FILE_WRITE_TO_END_OF_FILE) => None,
            Some(o) if o >= 0 => Some(o as u64),
            _ => Some(f.position()),
        };
        if !(length as u64).is_multiple_of(SECTOR_SIZE) || at.is_some_and(|o| !o.is_multiple_of(SECTOR_SIZE)) {
            return Err(NtStatus::INVALID_PARAMETER);
        }
    }
    // A pipe request that cannot begin fails at once, with no IOSB, not
    // pending (observed, D283).
    if let Object::File(f) = &object
        && let Some(s) = crate::pipes::fails_at_once(f, matches!(operation, pending::Operation::Write { .. }), length)
            .or_else(|| crate::hid::fails_at_once(f, matches!(operation, pending::Operation::Write { .. }), length))
            .or_else(|| crate::tpm::fails_at_once(f))
            .or_else(|| crate::base::mailslot::fails_at_once(f, matches!(operation, pending::Operation::Write { .. })))
    {
        return Err(s);
    }
    let (apc, port) = apc_and_port(&object, notify, mode)?;
    // A synchronous pipe end's read, which can wait without bound, is tried
    // on the calling thread and then waited for on the executor, where a
    // cancel reaches it (D361). Not in nonblocking mode (it never waits,
    // D282), and not without a ring (the blocking executor runs it).
    if let Object::File(f) = &object
        && mode == pending::Mode::Synchronous
        && is_pipe
        && matches!(operation, pending::Operation::Read { .. })
        && !(f.pipe.is_some() && sys::pipe::is_nonblocking(&f.file).unwrap_or(false))
        && let Some(executor) = wait_executor(b)
    {
        let p = pending::Prepare {
            initiator: *ctx,
            file: object.clone(),
            access,
            mode,
            operation,
            io_status,
            buffer,
            event,
            apc,
            port,
            cancellable: true,
        };
        // Its file object's last close leaves it waiting, as before (D361).
        let waited = pending::Waited { close_cancels: false, file_event: true };
        return Ok(Prepared::Block(waited_op(b, p, waited, f.clone(), executor)?));
    }
    // A synchronous file object's read or write that sets no event, queues
    // no APC and posts no packet completes on this thread before the call
    // returns, and nothing can reach it meanwhile (the blocking executor
    // cannot cancel): it needs no request (D312).
    if mode == pending::Mode::Synchronous
        && !is_pipe
        && matches!(object, Object::File(_))
        && event.is_none()
        && apc.is_none()
        && port.is_none()
    {
        b.pending.admits(operation.staging(round))?;
        return Ok(Prepared::Block(io_op(b, object, access, Work::Direct { operation, io_status, buffer, round })));
    }
    // The asynchronous executor takes what it can run without this lock's
    // file state (D257): an explicit offset, no append, no byte-range lock in
    // the process. The rest completes on the blocking executor before the
    // call returns, which Windows allows for an asynchronous file object.
    // A pipe end in nonblocking mode completes at once, as on Windows
    // (D282): its requests stay on the blocking executor.
    let executor = match &object {
        Object::File(f)
            if mode == pending::Mode::Asynchronous
                && !f.is_dir
                && !(f.pipe.is_some() && sys::pipe::is_nonblocking(&f.file).unwrap_or(false)) =>
        {
            b.executor.clone()
        }
        _ => None,
    };
    let is_write = matches!(operation, pending::Operation::Write { .. });
    let append_only = is_write && access.0 & acc::FILE_WRITE_DATA == 0;
    // A zero-length read pends like any other read; a zero-length write
    // completes before its call returns (D264, on native evidence).
    // A readiness request of a pipe end that is ready now completes before
    // its call returns (observed, D284): the blocking executor runs it. Not
    // ahead of an older read, whose data that is.
    let ready_now = match &object {
        Object::File(f) => {
            crate::pipes::poll_op(f, &operation).is_some() && crate::pipes::ready(f, length) && !b.pending.read_waits(f)
        }
        _ => false,
    };
    // A HID write is cut to its report on the blocking executor; a HID read
    // waits on the reactor whatever byte-range locks the process holds.
    let executor = executor.filter(|_| {
        !ready_now
            && (is_pipe || matches!(offset, Some(o) if o >= 0))
            && (length > 0 || !is_write)
            && !append_only
            && (b.locks.is_empty() || hid)
            && !(hid && is_write)
    });
    if let (Some(executor), Object::File(f)) = (executor, &object) {
        // No lock of this process is in the way (above); another process's
        // is checked now, before the request begins (D289).
        if f.pipe.is_none()
            && let Some(o) = offset.filter(|&o| o >= 0)
        {
            b.locks.check(f, o as u64, length as u64, is_write)?;
        }
        executor.ready()?;
        // A regular file's read is tried on the calling thread first: what
        // the page cache holds completes before the call returns, as NTFS
        // completes a cached read (D392). A zero-length read keeps pending
        // (D264); a read longer than one round goes to the executor's rounds
        // (D985).
        let try_first = b.try_cached_reads && !is_pipe && !is_write && length > 0 && length <= round;
        let id = b.pending.prepare(pending::Prepare {
            initiator: *ctx,
            file: object.clone(),
            access,
            mode,
            operation,
            io_status,
            buffer,
            event,
            apc,
            port,
            cancellable: true,
        })?;
        if try_first {
            b.pending.hold(id).expect("a prepared asynchronous request");
            let job = b.submit_request(id);
            let work = Work::Try { job, file: f.clone(), executor };
            return Ok(Prepared::Block(io_op(b, object, access, work)));
        }
        let job = b.submit_request(id);
        // Under the gateway the executor is woken once the NT-layer lock is
        // released (`pending::with_deferred_wake`, D869).
        return match pending::submit_job(&executor, pending::AsyncJob { job, file: f.clone() }) {
            Ok(()) => {
                b.pending.pend(id).expect("a submitted request of an asynchronous file object");
                Ok(Prepared::Pending)
            }
            Err((back, status)) => {
                // It never began: an immediate failure, with no guest write
                // and no notification (D255).
                let staging = match back.job.operation {
                    pending::Operation::Write { data, .. } => data,
                    pending::Operation::Read { .. }
                    | pending::Operation::Listen
                    | pending::Operation::Notify { .. }
                    | pending::Operation::Control { .. }
                    | pending::Operation::Random { .. }
                    | pending::Operation::KeyNotify
                    | pending::Operation::Flush
                    | pending::Operation::Socket(_) => Vec::new(),
                };
                let c = pending::Completion { id, result: Err(status), staging };
                let _ = b.complete_request(c, &mut pending::Recorder::default());
                Err(status)
            }
        };
    }
    let id = b.pending.prepare(pending::Prepare {
        initiator: *ctx,
        file: object.clone(),
        access,
        mode,
        operation,
        io_status,
        buffer,
        event,
        apc,
        port,
        cancellable: false,
    })?;
    let job = b.submit_request(id);
    Ok(Prepared::Block(io_op(b, object, access, Work::Data(job))))
}

/// `FSCTL_PIPE_LISTEN` (`ConnectNamedPipe`, D284): the instance's checks
/// under this lock, then a request that waits for a client: on the reactor
/// for an asynchronous server end (the call returns `STATUS_PENDING`), on
/// the blocking executor for a synchronous one. Its event, APC and port
/// follow D255 and D267 as a read's do.
pub(crate) fn prepare_listen(
    b: &mut NtLayer,
    ctx: &CallCtx,
    file: Handle,
    notify: nt_abi::IoNotify,
    io_status: guest_mem::GuestPtr<nt_abi::IoStatusBlock>,
) -> Result<Prepared, NtStatus> {
    if file.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let (access, object) = entry(b, file).map(|e| (e.access, e.object.clone()))?;
    let f = match &object {
        Object::File(f) if f.pipe.is_some() => f.clone(),
        Object::File(_)
        | Object::StdStream(_)
        | Object::NullDevice(_)
        | Object::NamedPipeRoot(_)
        | Object::CngDevice(_) => {
            return Err(NtStatus::INVALID_DEVICE_REQUEST);
        }
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    };
    let event = match notify.event {
        Handle::NULL => None,
        h => Some(crate::waits::sync_of(b, h, nt_abi::SyncKind::Event, event_access::MODIFY_STATE)?.obj.clone()),
    };
    crate::named::listen_check(&f)?;
    let mode = if f.mode & (opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT) == 0 {
        pending::Mode::Asynchronous
    } else {
        pending::Mode::Synchronous
    };
    let apc = (notify.apc_routine != 0)
        .then_some(pending::ApcDescriptor { routine: notify.apc_routine, context: notify.apc_context });
    if apc.is_some() && f.completion.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let port = if apc.is_none() && notify.apc_context != 0 {
        f.completion.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|a| pending::PortAssociation {
            port: a.port.clone(),
            key: a.key,
            context: notify.apc_context,
            skip_on_success: mode == pending::Mode::Asynchronous
                && f.completion_modes.load(Ordering::Relaxed)
                    & nt_types::file::completion_modes::SKIP_COMPLETION_PORT_ON_SUCCESS
                    != 0,
        })
    } else {
        None
    };
    let executor = b.executor.clone().filter(|_| mode == pending::Mode::Asynchronous);
    let prepare = |cancellable| pending::Prepare {
        initiator: *ctx,
        file: object.clone(),
        access,
        mode,
        operation: pending::Operation::Listen,
        io_status: io_status.addr(),
        buffer: 0,
        event: event.clone(),
        apc,
        port: port.clone(),
        cancellable,
    };
    if mode == pending::Mode::Asynchronous {
        // As every asynchronous request: no executor, no request (D257).
        let executor = executor.ok_or(NtStatus::NOT_SUPPORTED)?;
        executor.ready()?;
        let id = b.pending.prepare(prepare(true))?;
        let job = b.submit_request(id);
        return match executor.submit(pending::AsyncJob { job, file: f.clone() }) {
            Ok(()) => {
                b.pending.pend(id).expect("a submitted request of an asynchronous file object");
                Ok(Prepared::Pending)
            }
            Err((_, status)) => {
                let c = pending::Completion { id, result: Err(status), staging: Vec::new() };
                let _ = b.complete_request(c, &mut pending::Recorder::default());
                Err(status)
            }
        };
    }
    // A synchronous server end waits for its client on the executor, where
    // a cancel reaches it (D361); the last close ends it as before (D284).
    if let Some(executor) = wait_executor(b) {
        let waited = pending::Waited { close_cancels: true, file_event: true };
        return Ok(Prepared::Block(waited_op(b, prepare(true), waited, f, executor)?));
    }
    let id = b.pending.prepare(prepare(false))?;
    let job = b.submit_request(id);
    Ok(Prepared::Block(io_op(b, object, access, Work::Data(job))))
}

/// `NtFlushBuffersFile` of a file (D361): an `fdatasync` on the executor,
/// which the calling thread waits for and a cancel reaches. `None` for
/// what keeps the blocking executor: a pipe end (which waits for its
/// reader), a directory, a standard stream or the null device, or no ring.
pub(crate) fn prepare_flush(
    b: &mut NtLayer,
    ctx: &CallCtx,
    file: Handle,
    io_status: guest_mem::GuestPtr<nt_abi::IoStatusBlock>,
) -> Result<Option<IoWait>, NtStatus> {
    let (access, object) = entry(b, file).map(|e| (e.access, e.object.clone()))?;
    let Object::File(f) = &object else { return Ok(None) };
    if f.pipe.is_some() || f.mailslot.is_some() || f.is_dir || !access.intersects(Access::WRITE) {
        return Ok(None);
    }
    let Some(executor) = wait_executor(b) else { return Ok(None) };
    let p = pending::Prepare {
        initiator: *ctx,
        file: object.clone(),
        access,
        mode: pending::Mode::Synchronous,
        operation: pending::Operation::Flush,
        io_status: io_status.addr(),
        buffer: 0,
        event: None,
        apc: None,
        port: None,
        cancellable: true,
    };
    let id = b.pending.prepare(p)?;
    // A flush touches no event of the file object, and its close does not
    // stop it, as before (D361).
    let waited = pending::Waited { close_cancels: false, file_event: false };
    b.pending.set_waited(id, waited).expect("a request just prepared");
    let mut job = b.submit_request(id);
    if f.serial.is_some() {
        crate::serial::begin(f, &mut job);
    }
    // Nothing to try first: the hand-off is now, under this lock, so the
    // file's I/O mutex is never held while this lock is taken.
    let wait = hand_off(b, HandOff { job, file: f.clone(), executor, asynchronous: false });
    if f.serial.is_some() && matches!(wait, IoWait::Now(_)) {
        crate::serial::cancel(f, id);
    }
    Ok(Some(wait))
}

/// Does a read or write of `object` run in rounds when it is longer than
/// one (D985)? A regular file's: not a pipe end, a HID collection, the TPM,
/// a directory, anything but a file, or a host descriptor that is not a
/// regular file (a host pipe or device, which the reactor treats as a
/// stream). D983's synchronous transfer takes the same file objects
/// (`fast_io`). Asked only of a transfer longer than one round.
fn rounds_apply(object: &Object) -> bool {
    matches!(object, Object::File(f)
        if f.pipe.is_none() && f.hid.is_none() && f.tpm.is_none() && f.mailslot.is_none() && !f.is_dir
            && f.file.metadata().is_ok_and(|m| m.is_file()))
}

/// A `ByteOffset` the call accepts: a non-negative offset, or one of the
/// two special values.
fn explicit_offset_or_special(byte_offset: Option<i64>) -> Result<(), NtStatus> {
    match byte_offset {
        None | Some(FILE_USE_FILE_POINTER_POSITION) | Some(FILE_WRITE_TO_END_OF_FILE) => Ok(()),
        Some(o) if o >= 0 => Ok(()),
        Some(_) => Err(NtStatus::INVALID_PARAMETER),
    }
}

impl IoOp {
    /// [`IoOp::run_with`] for an operation that is never handed off (a
    /// waited request panics: it needs the NT layer, D361).
    /// A transfer longer than one round (D985) has no guest memory here:
    /// its later rounds fault.
    pub fn run(self) -> crate::Unblocked {
        let none = guest_mem::VecMemory::new();
        self.run_with(&mut |_| unreachable!("a waited request is run with its NT layer's hand-off (D361)"), &none)
    }

    /// Run it. A read or write ends with its request's terminal
    /// completion, which the caller publishes under the NT-layer lock. A
    /// waited request (D361) that cannot complete now goes to `hand_off`,
    /// which takes the NT-layer lock to give it to the executor. `mem`: the
    /// guest memory the rounds of a regular file's transfer longer than one
    /// round go to or come from before the last one (D985).
    pub fn run_with(
        self,
        hand_off: &mut dyn FnMut(HandOff) -> IoWait,
        mem: &dyn guest_mem::GuestMemory,
    ) -> crate::Unblocked {
        let IoOp { target, work } = self;
        if let Work::Wait { job, file, executor } = work {
            return crate::Unblocked::Io(wait(job, file, executor, hand_off));
        }
        if let Work::Console(op) = work {
            return crate::Unblocked::Io(op.run());
        }
        // Without the file's I/O lock, as the executor runs it: an explicit
        // offset, no append (D257).
        if let Work::Try { job, file, executor } = work {
            return match try_cached_read(job, file, executor, hand_off) {
                Ok(c) => crate::Unblocked::Io(c),
                Err(()) => crate::Unblocked::Reply(NtReply::Status(NtStatus::PENDING)),
            };
        }
        // Acquiring this lock can block behind another operation, so even
        // lock acquisition belongs outside the global NT-layer mutex. A
        // notify request transfers no file data and may wait for a change:
        // it never holds it (D297).
        let notify = match &work {
            Work::Data(job) => matches!(job.operation, pending::Operation::Notify { .. }),
            Work::Done(_) => true,
            Work::Direct { .. } | Work::Other(_) => false,
            Work::Wait { .. } | Work::Try { .. } | Work::Console(_) => unreachable!("run above"),
        };
        let _serial = match &target.object {
            Object::File(f) if !notify => Some(f.io.lock().unwrap_or_else(|p| p.into_inner())),
            _ => None,
        };
        let r = match work {
            Work::Done(c) => return crate::Unblocked::Io(c),
            Work::Data(job) => return crate::Unblocked::Io(target.execute(job, mem)),
            Work::Direct { operation, io_status, buffer, round } => {
                let is_read = matches!(operation, pending::Operation::Read { .. });
                let (result, staging) = target.read_write(operation, round, buffer, mem);
                let data = if is_read { staging } else { Vec::new() };
                // A read longer than one round hands back its last round,
                // which ends the transfer (D985).
                let buffer = match result {
                    Ok((_, n)) if n > data.len() as u64 => buffer + (n - data.len() as u64),
                    _ => buffer,
                };
                return crate::Unblocked::Transfer(Transfer { result, data, io_status, buffer });
            }
            Work::Other(NtRequest::FlushBuffersFile { io_status, .. }) => {
                target.flush().map(|()| NtReply::io(NtStatus::SUCCESS, 0, io_status))
            }
            Work::Other(NtRequest::SetInformationFile { io_status, class, data, .. }) => {
                target.set_position_or_size(class, &data).map(|()| NtReply::io(NtStatus::SUCCESS, 0, io_status))
            }
            Work::Other(_) => unreachable!("prepared synchronous operation"),
            Work::Wait { .. } | Work::Try { .. } | Work::Console(_) => unreachable!("run above"),
        };
        crate::Unblocked::Reply(r.unwrap_or_else(NtReply::Status))
    }
}

/// A waited request (D361): in its file's serialization (D95; a notify
/// request takes none, D297), tried without waiting, else handed to the
/// executor and waited for. Pipe ends and directories only: no other
/// thread takes their I/O mutex under the NT-layer lock, which the hand-off
/// takes.
fn wait(
    job: pending::Job,
    file: Arc<FileObject>,
    executor: Arc<dyn pending::Executor>,
    hand_off: &mut dyn FnMut(HandOff) -> IoWait,
) -> pending::Completion {
    if file.serial.is_some() {
        return crate::serial::wait(job, file, executor, hand_off);
    }
    let notify = matches!(job.operation, pending::Operation::Notify { .. });
    let _serial = (!notify).then(|| file.io.lock().unwrap_or_else(|p| p.into_inner()));
    let op = crate::pipes::poll_op(&file, &job.operation).or(match job.operation {
        pending::Operation::Read { length, .. } => Some(crate::pipes::PollOp::Read(length)),
        _ => None,
    });
    if let Some(op) = op {
        if let Some((result, staging)) = crate::pipes::poll_ready(&file, op) {
            return pending::Completion { id: job.id, result, staging };
        }
        // A peer that answers within the bound keeps the request off the
        // reactor: the writer then wakes this thread directly, not through
        // the reactor's (measured, D361). A cancel meanwhile is deferred to
        // the hand-off, at most this much later.
        let fd = crate::pipes::poll_fd(&file, op);
        // A failure found now ends a call that has waited: it goes through
        // the hand-off, whose executor finds it again and publishes it with
        // the pended rules (D363).
        if sys::notify::wait_readable(&*fd, Some(CALLER_WAIT)).unwrap_or(false)
            && let Some((result @ Ok(_), staging)) = crate::pipes::poll_ready(&file, op)
        {
            return pending::Completion { id: job.id, result, staging };
        }
    }
    hand_off(HandOff { job, file: file.clone(), executor, asynchronous: false }).run()
}

/// A held asynchronous read of a regular file (D392): the bytes the page
/// cache holds now complete it on this thread, as an immediate request
/// (`Ok`); anything else (nothing cached, a partly cached range, the end of
/// the file at its offset, a filesystem that cannot read without waiting,
/// an error) gives it to the executor, which runs it as it did before the
/// try (`Err`: the call returns `STATUS_PENDING`), unless the hand-off ends
/// it at once (a cancel meanwhile, a refusal: `Ok`).
fn try_cached_read(
    job: pending::Job,
    file: Arc<FileObject>,
    executor: Arc<dyn pending::Executor>,
    hand_off: &mut dyn FnMut(HandOff) -> IoWait,
) -> Result<pending::Completion, ()> {
    let pending::Operation::Read { offset: Some(offset), length } = job.operation else {
        unreachable!("only reads with an explicit offset are tried")
    };
    let offset = offset as u64;
    let mut buf = vec![0u8; length];
    let fd = std::os::fd::AsFd::as_fd(&file.file);
    let n = match sys::fs::pread_nowait(fd, &mut buf, offset) {
        Ok(n) if n == length => Some(n),
        // A short count is the cached prefix or the end of the file: only
        // the end (nothing more at all) completes it now.
        Ok(n) if n > 0 => {
            let mut probe = [0u8; 1];
            matches!(sys::fs::pread_nowait(fd, &mut probe, offset + n as u64), Ok(0)).then_some(n)
        }
        _ => None,
    };
    if let Some(n) = n {
        buf.truncate(n);
        return Ok(pending::Completion { id: job.id, result: Ok((NtStatus::SUCCESS, n as u64)), staging: buf });
    }
    match hand_off(HandOff { job, file, executor, asynchronous: true }) {
        IoWait::Now(c) => Ok(c),
        IoWait::Pended => Err(()),
        IoWait::Wait(_) => unreachable!("an asynchronous hand-off is not waited for"),
    }
}

/// How long a waited request's calling thread waits for readiness itself
/// before it hands the request to the reactor (D361).
const CALLER_WAIT: std::time::Duration = std::time::Duration::from_millis(1);

impl Target {
    /// The blocking executor (D95, D255): the host read or write, then the
    /// one terminal completion, which hands the staging back: a read's data,
    /// a write's data.
    fn execute(&self, job: pending::Job, mem: &dyn guest_mem::GuestMemory) -> pending::Completion {
        if let Object::File(f) = &self.object
            && f.serial.is_some()
        {
            return crate::serial::execute(f, job);
        }
        let (result, staging) = match job.operation {
            op @ (pending::Operation::Read { .. } | pending::Operation::Write { .. }) => {
                self.read_write(op, job.round, job.buffer, mem)
            }
            // ConnectNamedPipe on a synchronous server end (D284).
            pending::Operation::Listen => match &self.object {
                Object::File(f) => (crate::named::blocking_listen(f), Vec::new()),
                _ => (Err(NtStatus::OBJECT_TYPE_MISMATCH), Vec::new()),
            },
            // A notify request of a synchronous directory handle (D297).
            pending::Operation::Notify { length } => match &self.object {
                Object::File(f) => crate::dirnotify::blocking(f, length),
                _ => (Err(NtStatus::OBJECT_TYPE_MISMATCH), Vec::new()),
            },
            // A file system control code of a file (D302).
            pending::Operation::Control { code, input, length, source } => match &self.object {
                // A HID collection's IOCTL (D942).
                Object::File(f) if f.hid.is_some() => crate::hid::execute(f, code, &input, length),
                // The host TPM's codes (D955).
                Object::File(f) if f.tpm.is_some() => crate::tpm::execute(f, code, &input, length),
                Object::File(f) => crate::fsctl::execute(f, code, &input, length, source.as_ref()),
                _ => (Err(NtStatus::OBJECT_TYPE_MISMATCH), Vec::new()),
            },
            // `\Device\CNG`'s random bytes (D575).
            pending::Operation::Random { length, entropy } => match &self.object {
                Object::CngDevice(_) => crate::cng::execute(length, &entropy),
                _ => (Err(NtStatus::OBJECT_TYPE_MISMATCH), Vec::new()),
            },
            pending::Operation::KeyNotify | pending::Operation::Flush | pending::Operation::Socket(_) => {
                (Err(NtStatus::OBJECT_TYPE_MISMATCH), Vec::new())
            }
        };
        pending::Completion { id: job.id, result, staging }
    }

    /// The host read or write of a request: its result and staging (a
    /// read's data, a write's data). A regular file's transfer longer than
    /// `round` runs in rounds through `buffer` in `mem` (D985).
    fn read_write(
        &self,
        operation: pending::Operation,
        round: usize,
        buffer: u64,
        mem: &dyn guest_mem::GuestMemory,
    ) -> (Result<(NtStatus, u64), NtStatus>, Vec<u8>) {
        match operation {
            pending::Operation::Read { offset, length } if length > round && rounds_apply(&self.object) => {
                self.read_rounds(length, offset, round, buffer, mem)
            }
            pending::Operation::Write { offset, data, length } if length > data.len() && rounds_apply(&self.object) => {
                self.write_rounds(data, length, offset, round, buffer, mem)
            }
            pending::Operation::Read { offset, length } => match self.read(length, offset) {
                Ok(ReadResult::Data(buf)) => (Ok((NtStatus::SUCCESS, buf.len() as u64)), buf),
                Ok(ReadResult::Partial(buf)) => (Ok((NtStatus::BUFFER_OVERFLOW, buf.len() as u64)), buf),
                Ok(ReadResult::EndOfFile) => (Ok((NtStatus::END_OF_FILE, 0)), Vec::new()),
                Err(s) => (Err(s), Vec::new()),
            },
            pending::Operation::Write { offset, data, .. } => match self.write(&data, offset) {
                Ok(n) => (Ok((NtStatus::SUCCESS, n as u64)), data),
                Err(s) => (Err(s), data),
            },
            _ => unreachable!("only reads and writes"),
        }
    }

    /// A regular file's read longer than one round (D985), as D983's
    /// synchronous transfer reads: a round that filled its part goes to the
    /// guest at `buffer` before the next begins, from the file position it
    /// left; the last round is the staging handed back. A fault in a
    /// round's copy is the read's `STATUS_ACCESS_VIOLATION`; the end of the
    /// file after earlier rounds is `STATUS_SUCCESS` with what they read.
    fn read_rounds(
        &self,
        length: usize,
        offset: Option<i64>,
        round: usize,
        buffer: u64,
        mem: &dyn guest_mem::GuestMemory,
    ) -> (Result<(NtStatus, u64), NtStatus>, Vec<u8>) {
        let Object::File(f) = &self.object else { unreachable!("a regular file") };
        if !self.access.contains(Access::READ) {
            return (Err(NtStatus::ACCESS_DENIED), Vec::new());
        }
        let (mut done, mut offset, mut buf) = (0usize, offset, Vec::new());
        loop {
            let want = (length - done).min(round);
            match read_file(f, &self.locks, want, offset, buf) {
                Ok(ReadResult::Data(b)) if b.len() == want && done + want < length => {
                    if mem.write(buffer + done as u64, &b).is_err() {
                        return (Err(NtStatus::ACCESS_VIOLATION), Vec::new());
                    }
                    done += want;
                    offset = Some(f.position() as i64);
                    buf = b;
                }
                Ok(ReadResult::Data(b)) => return (Ok((NtStatus::SUCCESS, (done + b.len()) as u64)), b),
                Ok(ReadResult::Partial(b)) => return (Ok((NtStatus::BUFFER_OVERFLOW, (done + b.len()) as u64)), b),
                Ok(ReadResult::EndOfFile) if done > 0 => return (Ok((NtStatus::SUCCESS, done as u64)), Vec::new()),
                Ok(ReadResult::EndOfFile) => return (Ok((NtStatus::END_OF_FILE, 0)), Vec::new()),
                Err(s) => return (Err(s), Vec::new()),
            }
        }
    }

    /// A regular file's write longer than one round (D985): `data` is its
    /// first round; each later one is copied in from the guest at `buffer`
    /// when it runs, into the same staging, and written from the file
    /// position the last one left. A fault in that copy is the write's
    /// `STATUS_ACCESS_VIOLATION`; the rounds already written stay written.
    fn write_rounds(
        &self,
        mut data: Vec<u8>,
        length: usize,
        offset: Option<i64>,
        round: usize,
        buffer: u64,
        mem: &dyn guest_mem::GuestMemory,
    ) -> (Result<(NtStatus, u64), NtStatus>, Vec<u8>) {
        let Object::File(f) = &self.object else { unreachable!("a regular file") };
        let (mut done, mut offset) = (0usize, offset);
        loop {
            match self.write(&data, offset) {
                Ok(n) => done += n,
                Err(s) => return (Err(s), data),
            }
            if done >= length {
                return (Ok((NtStatus::SUCCESS, done as u64)), data);
            }
            data.resize((length - done).min(round), 0);
            if mem.read(buffer + done as u64, &mut data).is_err() {
                return (Err(NtStatus::ACCESS_VIOLATION), data);
            }
            offset = Some(f.position() as i64);
        }
    }

    fn read(&self, length: usize, byte_offset: Option<i64>) -> Result<ReadResult, NtStatus> {
        let (access, object) = (self.access, &self.object);
        if !access.contains(Access::READ) {
            return Err(NtStatus::ACCESS_DENIED);
        }
        match &object {
            // A console input handle's reads are the console's
            // (`console::input::file_read`, D652).
            Object::StdStream(StdStream::Stdin) => {
                let mut buf = vec![0u8; length];
                let n = loop {
                    match self.reader.as_ref().expect("stdin").lock().unwrap_or_else(|p| p.into_inner()).read(&mut buf)
                    {
                        Ok(n) => break n,
                        Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                        Err(e) => return Err(io_status(&e)),
                    }
                };
                buf.truncate(n);
                Ok(if n == 0 && length > 0 { ReadResult::EndOfFile } else { ReadResult::Data(buf) })
            }
            Object::StdStream(_) => Err(NtStatus::ACCESS_DENIED),
            Object::Console(ConsoleHandle { console: None, .. }) => Err(NtStatus::INVALID_HANDLE),
            Object::Console(_) => Err(NtStatus::ACCESS_DENIED),
            // ReadFile on a socket is a recorded limit (D749 item 1).
            Object::Socket(_) => Err(NtStatus::NOT_SUPPORTED),
            Object::NullDevice(_) => Ok(if length > 0 { ReadResult::EndOfFile } else { ReadResult::Data(Vec::new()) }),
            // An immediate failure: the IO_STATUS_BLOCK stays untouched
            // (`cng-read`, D575 item 3); a zero-length read as the null
            // device's (not observed).
            Object::CngDevice(_) if length > 0 => Err(NtStatus::END_OF_FILE),
            Object::CngDevice(_) => Ok(ReadResult::Data(Vec::new())),
            Object::NamedPipeRoot(_) => Err(NtStatus::INVALID_DEVICE_REQUEST),
            Object::File(f) if f.pipe.is_some() => crate::pipes::read(f, length),
            Object::File(f) if f.hid.is_some() => crate::hid::read(f, length),
            Object::File(f) if f.mailslot.is_some() => crate::base::mailslot::read(f, length),
            Object::Process
            | Object::Thread(_)
            | Object::Sync(_)
            | Object::Section(_)
            | Object::IoCompletion(_)
            | Object::Child(_)
            | Object::ChildThread(_)
            | Object::Key(_)
            | Object::Token(_)
            | Object::Job(_)
            | Object::GpuShared(_)
            | Object::KeyedEvent(_)
            | Object::Namespace(_)
            | Object::Base(_) => Err(NtStatus::OBJECT_TYPE_MISMATCH),
            Object::File(f) => read_file(f, &self.locks, length, byte_offset, Vec::new()),
        }
    }
}

/// A regular file's read into `buf` (emptied first; a reused buffer keeps
/// its allocation).
fn read_file(
    f: &FileObject,
    locks: &crate::locks::Locks,
    length: usize,
    byte_offset: Option<i64>,
    mut buf: Vec<u8>,
) -> Result<ReadResult, NtStatus> {
    if f.is_dir {
        return Err(NtStatus::INVALID_DEVICE_REQUEST);
    }
    let offset = explicit_offset(byte_offset)?.unwrap_or(f.position());
    if length == 0 {
        return Ok(ReadResult::Data(Vec::new()));
    }
    locks.check(f, offset, length as u64, false)?;
    // Nothing exists past the largest offset (pread refuses to go
    // there): a read that reaches it stops at it.
    let room = (i64::MAX as u64).saturating_sub(offset);
    buf.clear();
    buf.resize(length.min(usize::try_from(room).unwrap_or(usize::MAX)), 0);
    let mut n = 0;
    while n < buf.len() {
        let at = offset.checked_add(n as u64).ok_or(NtStatus::INVALID_PARAMETER)?;
        match f.file.read_at(&mut buf[n..], at) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(io_status(&e)),
        }
    }
    if n == 0 {
        return Ok(ReadResult::EndOfFile);
    }
    buf.truncate(n);
    f.set_position(offset + n as u64);
    Ok(ReadResult::Data(buf))
}

/// A regular file's write of `data`: at the end of file for an
/// append-only handle or `FILE_WRITE_TO_END_OF_FILE`, else at the offset or
/// the file position.
fn write_file(
    f: &FileObject,
    append_only: bool,
    locks: &crate::locks::Locks,
    data: &[u8],
    byte_offset: Option<i64>,
) -> Result<usize, NtStatus> {
    if f.is_dir {
        return Err(NtStatus::INVALID_DEVICE_REQUEST);
    }
    let end = || f.file.metadata().map(|m| m.len()).map_err(|e| io_status(&e));
    let offset = match byte_offset {
        _ if append_only => end()?,
        Some(FILE_WRITE_TO_END_OF_FILE) => end()?,
        other => explicit_offset(other)?.unwrap_or(f.position()),
    };
    let new_pos = offset.checked_add(data.len() as u64).filter(|&p| p <= i64::MAX as u64);
    let new_pos = new_pos.ok_or(NtStatus::INVALID_PARAMETER)?;
    locks.check(f, offset, data.len() as u64, true)?;
    f.file.write_all_at(data, offset).map_err(|e| io_status(&e))?;
    f.set_position(new_pos);
    Ok(data.len())
}

impl Target {
    fn write(&self, data: &[u8], byte_offset: Option<i64>) -> Result<usize, NtStatus> {
        let (access, object) = (self.access, &self.object);
        if !access.intersects(Access::WRITE) {
            return Err(NtStatus::ACCESS_DENIED);
        }
        let append_only = access.0 & acc::FILE_WRITE_DATA == 0;
        let sink = match &object {
            Object::StdStream(StdStream::Stdout | StdStream::Stderr) => self.writer.as_ref().expect("output").clone(),
            Object::StdStream(StdStream::Stdin) => return Err(NtStatus::ACCESS_DENIED),
            // Through the output code page and mode onto the shadow, then
            // to the terminal (D653 item 1).
            // WriteFile on a socket is a recorded limit (D749 item 1).
            Object::Socket(_) => return Err(NtStatus::NOT_SUPPORTED),
            Object::Console(c @ ConsoleHandle { output: true, console: Some(_), .. }) => {
                return crate::console::output::write_file(c, data);
            }
            Object::Console(ConsoleHandle { console: None, .. }) => return Err(NtStatus::INVALID_HANDLE),
            Object::Console(_) => return Err(NtStatus::ACCESS_DENIED),
            Object::NullDevice(_) => return Ok(data.len()),
            Object::NamedPipeRoot(_) => return Err(NtStatus::INVALID_DEVICE_REQUEST),
            // With write access: not observed (D575 item 3).
            Object::CngDevice(_) => return Err(NtStatus::NOT_IMPLEMENTED),
            Object::File(f) if f.pipe.is_some() => return crate::pipes::write(f, data),
            Object::File(f) if f.hid.is_some() => return crate::hid::write(f, data),
            Object::File(f) if f.mailslot.is_some() => return crate::base::mailslot::write(f, data),
            Object::Process
            | Object::Thread(_)
            | Object::Sync(_)
            | Object::Section(_)
            | Object::IoCompletion(_)
            | Object::Child(_)
            | Object::ChildThread(_)
            | Object::Key(_)
            | Object::Token(_)
            | Object::Job(_)
            | Object::GpuShared(_)
            | Object::KeyedEvent(_)
            | Object::Namespace(_)
            | Object::Base(_) => {
                return Err(NtStatus::OBJECT_TYPE_MISMATCH);
            }
            Object::File(f) => return write_file(f, append_only, &self.locks, data, byte_offset),
        };
        // Synchronous I/O only (plan §1); the byte offset is meaningless on a
        // stream and ignored, as Windows does for pipes and consoles.
        let mut sink = sink.lock().unwrap_or_else(|p| p.into_inner());
        sink.write_all(data).and_then(|()| sink.flush()).map_err(|e| match e.kind() {
            ErrorKind::BrokenPipe => NtStatus::PIPE_BROKEN,
            _ => NtStatus::INTERNAL_ERROR,
        })?;
        Ok(data.len())
    }

    fn flush(&self) -> Result<(), NtStatus> {
        if !self.access.intersects(Access::WRITE) {
            return Err(NtStatus::ACCESS_DENIED);
        }
        match &self.object {
            Object::File(f) if f.is_dir => Err(NtStatus::INVALID_DEVICE_REQUEST),
            Object::File(f) if f.pipe.is_some() => crate::pipes::flush(f),
            // Inferred.
            Object::File(f) if f.mailslot.is_some() => Err(NtStatus::INVALID_DEVICE_REQUEST),
            Object::File(f) if f.serial.is_some() => crate::serial::flush(f),
            Object::File(f) => f.file.sync_data().map_err(|e| io_status(&e)),
            Object::NamedPipeRoot(_) => Err(NtStatus::INVALID_DEVICE_REQUEST),
            Object::StdStream(StdStream::Stdout | StdStream::Stderr) => self
                .writer
                .as_ref()
                .expect("output")
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .flush()
                .map_err(|e| io_status(&e)),
            Object::StdStream(StdStream::Stdin) | Object::NullDevice(_) => Ok(()),
            // `handles-flush-in 1 0`, `handles-flush-out 0 6` (D651 item 3).
            Object::Console(ConsoleHandle { output: false, console: Some(_), .. }) => Ok(()),
            Object::Console(_) => Err(NtStatus::INVALID_HANDLE),
            // Not observed (D575 item 3).
            Object::CngDevice(_) => Err(NtStatus::NOT_IMPLEMENTED),
            Object::Socket(_) => Err(NtStatus::INVALID_DEVICE_REQUEST),
            Object::Process
            | Object::Thread(_)
            | Object::Sync(_)
            | Object::Section(_)
            | Object::IoCompletion(_)
            | Object::Child(_)
            | Object::ChildThread(_)
            | Object::Key(_)
            | Object::Token(_)
            | Object::Job(_)
            | Object::GpuShared(_)
            | Object::KeyedEvent(_)
            | Object::Namespace(_)
            | Object::Base(_) => Err(NtStatus::OBJECT_TYPE_MISMATCH),
        }
    }

    fn set_position_or_size(&self, class: u32, data: &[u8]) -> Result<(), NtStatus> {
        // FILE_POSITION_INFORMATION, FILE_END_OF_FILE_INFORMATION and
        // FILE_ALLOCATION_INFORMATION: one LARGE_INTEGER at 0.
        let value = i64::read_from(data).ok_or(NtStatus::INFO_LENGTH_MISMATCH)?;
        let f = match &self.object {
            // A pipe keeps no position (D282); its sizes are its quotas.
            Object::File(f) if f.pipe.is_some() || f.mailslot.is_some() => {
                return match class {
                    ic::FILE_POSITION_INFORMATION if value < 0 => Err(NtStatus::INVALID_PARAMETER),
                    ic::FILE_POSITION_INFORMATION => Ok(()),
                    _ => Err(NtStatus::NOT_IMPLEMENTED),
                };
            }
            Object::File(f) => f,
            Object::Process
            | Object::Thread(_)
            | Object::Sync(_)
            | Object::Section(_)
            | Object::IoCompletion(_)
            | Object::Child(_)
            | Object::ChildThread(_)
            | Object::Key(_)
            | Object::Token(_)
            | Object::Job(_)
            | Object::GpuShared(_) => {
                return Err(NtStatus::OBJECT_TYPE_MISMATCH);
            }
            _ if class == ic::FILE_POSITION_INFORMATION => {
                return if value < 0 { Err(NtStatus::INVALID_PARAMETER) } else { Ok(()) };
            }
            _ => return Err(NtStatus::INVALID_DEVICE_REQUEST),
        };
        if class == ic::FILE_POSITION_INFORMATION {
            if value < 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            f.set_position(value as u64);
            return Ok(());
        }
        if self.access.0 & acc::FILE_WRITE_DATA == 0 {
            return Err(NtStatus::ACCESS_DENIED);
        }
        if f.is_dir || value < 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let m = f.file.metadata().map_err(|e| io_status(&e))?;
        let len = m.len();
        // A file a section or view maps cannot shrink; the same size and
        // growth are allowed (D173). Checked under the file's I/O mutex, so it is
        // atomic with a section's extension (D170).
        let sections = self.sections.as_ref().expect("a size change's target has the section registry");
        if (value as u64) < len && sections.is_mapped((m.dev(), m.ino())) {
            return Err(NtStatus::USER_MAPPED_FILE);
        }
        if class == ic::FILE_END_OF_FILE_INFORMATION || (value as u64) < len {
            f.file.set_len(value as u64).map_err(|e| io_status(&e))?;
        }
        Ok(())
    }
}

/// Unix time to a `FILETIME` (100 ns since 1601); 0 before 1601.
pub fn filetime(secs: i64, nanos: i64) -> u64 {
    let t = (secs as i128 + 11_644_473_600) * 10_000_000 + nanos as i128 / 100;
    t.clamp(0, u64::MAX as i128) as u64
}

/// A `FILETIME` back to Unix time.
fn unix_time(ft: u64) -> std::time::SystemTime {
    let units = ft as i128 - 11_644_473_600 * 10_000_000;
    let d = std::time::Duration::from_nanos((units.unsigned_abs() * 100).min(u64::MAX as u128) as u64);
    if units >= 0 { std::time::UNIX_EPOCH + d } else { std::time::UNIX_EPOCH - d }
}

/// Creation, last access, last write and change times. Without a birth
/// time on the host, creation is the last write.
pub(crate) fn times(m: &Stat) -> [u64; 4] {
    let write = filetime(m.mtime(), m.mtime_nsec());
    // A birth time before the epoch counts as none, as before D389.
    let created = m.created().filter(|&(s, _)| s >= 0).map_or(write, |(s, ns)| filetime(s, ns as i64));
    [created, filetime(m.atime(), m.atime_nsec()), write, filetime(m.ctime(), m.ctime_nsec())]
}

/// `FILE_ATTRIBUTE_*` of a host file: a directory, or an archived file,
/// read-only when the owner may not write it, sparse with its flag (D302).
pub fn attributes(m: &Stat, sparse: bool) -> u32 {
    // A symlink reparse point (D833).
    let reparse = if m.is_reparse() { attr::REPARSE_POINT } else { 0 };
    if m.is_dir() {
        return attr::DIRECTORY | reparse;
    }
    let mut a = attr::ARCHIVE | reparse;
    if m.mode() & 0o200 == 0 {
        a |= attr::READONLY;
    }
    if sparse {
        a |= attr::SPARSE_FILE;
    }
    a
}

/// End of file and allocation size: whole clusters (D58), or for a sparse
/// file the host's allocated bytes in whole 64 KiB units (D302).
pub(crate) fn sizes(m: &Stat, sparse: bool) -> (u64, u64) {
    if m.is_dir() {
        (0, 0)
    } else if sparse {
        (m.len(), (m.blocks() * 512).next_multiple_of(nt_types::file::fsctl::SPARSE_UNIT))
    } else {
        (m.len(), m.len().next_multiple_of(CLUSTER))
    }
}

fn basic(m: &Stat, sparse: bool) -> FileBasicInformation {
    let [creation, access, write, change] = times(m);
    FileBasicInformation {
        creation_time: creation as i64,
        last_access_time: access as i64,
        last_write_time: write as i64,
        change_time: change as i64,
        file_attributes: attributes(m, sparse),
        ..Default::default()
    }
}

fn network_open(m: &Stat, sparse: bool) -> FileNetworkOpenInformation {
    let b = basic(m, sparse);
    let (eof, alloc) = sizes(m, sparse);
    FileNetworkOpenInformation {
        creation_time: b.creation_time,
        last_access_time: b.last_access_time,
        last_write_time: b.last_write_time,
        change_time: b.change_time,
        allocation_size: alloc as i64,
        end_of_file: eof as i64,
        file_attributes: attributes(m, sparse),
        ..Default::default()
    }
}

fn standard(m: &Stat, delete_pending: bool, sparse: bool) -> FileStandardInformation {
    let (eof, alloc) = sizes(m, sparse);
    FileStandardInformation {
        allocation_size: alloc as i64,
        end_of_file: eof as i64,
        number_of_links: m.nlink().min(u32::MAX as u64) as u32,
        delete_pending: delete_pending as u8,
        directory: m.is_dir() as u8,
        ..Default::default()
    }
}

/// The name `FileNameInformation` reports: the path below the volume
/// (`\work\a.txt`).
pub fn volume_path(p: &NtPath) -> String {
    let s = p.to_string();
    s.strip_prefix(r"\??\C:").or_else(|| s.strip_prefix(r"\??\Z:")).map(str::to_string).unwrap_or(s)
}

fn utf16_bytes(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// A class's fixed part `fixed` (its name length already the whole name's)
/// and the name after it, into `length` bytes: `STATUS_BUFFER_OVERFLOW` and
/// a cut name if it does not fit.
fn with_name<T: Plain>(fixed: &T, name: &[u8], length: u32) -> (NtStatus, Vec<u8>) {
    let mut v = to_bytes(fixed);
    let room = (length as usize).saturating_sub(T::SIZE);
    let n = name.len().min(room) & !1;
    v.extend_from_slice(&name[..n]);
    (if n < name.len() { NtStatus::BUFFER_OVERFLOW } else { NtStatus::SUCCESS }, v)
}

/// The smallest buffer `FileStreamInformation` takes: the SDK's
/// `sizeof(FILE_STREAM_INFORMATION)`, with `StreamName[1]` and the padding
/// to 8 (32).
const STREAM_INFORMATION_MIN: usize = (FileStreamInformation::SIZE + 2).next_multiple_of(8);

/// The fixed size a query class needs, or the class is not answered.
fn query_size(class: u32) -> Result<usize, NtStatus> {
    Ok(match class {
        ic::FILE_BASIC_INFORMATION => FileBasicInformation::SIZE,
        ic::FILE_STANDARD_INFORMATION => FileStandardInformation::SIZE,
        ic::FILE_INTERNAL_INFORMATION | ic::FILE_POSITION_INFORMATION => 8,
        ic::FILE_EA_INFORMATION
        | ic::FILE_ACCESS_INFORMATION
        | ic::FILE_MODE_INFORMATION
        | ic::FILE_ALIGNMENT_INFORMATION => 4,
        ic::FILE_NAME_INFORMATION | ic::FILE_NORMALIZED_NAME_INFORMATION => FileNameInformation::SIZE,
        ic::FILE_ALL_INFORMATION => FileAllInformation::SIZE,
        ic::FILE_NETWORK_OPEN_INFORMATION => FileNetworkOpenInformation::SIZE,
        ic::FILE_ATTRIBUTE_TAG_INFORMATION => FileAttributeTagInformation::SIZE,
        ic::FILE_ID_INFORMATION => FileIdInformation::SIZE,
        ic::FILE_STREAM_INFORMATION => STREAM_INFORMATION_MIN,
        ic::FILE_IO_COMPLETION_NOTIFICATION_INFORMATION => 4,
        c if known_file_class(c) => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    })
}

/// `NtQueryInformationFile`. Returns the status (`STATUS_BUFFER_OVERFLOW`
/// for a cut name) and the bytes for the guest's buffer at `buffer`.
pub(crate) fn query_information(
    b: &mut NtLayer,
    h: Handle,
    class: u32,
    length: u32,
    buffer: u64,
) -> Result<(NtStatus, Vec<u8>), NtStatus> {
    if matches!(class, ic::FILE_PIPE_INFORMATION | ic::FILE_PIPE_LOCAL_INFORMATION | ic::FILE_PIPE_REMOTE_INFORMATION) {
        return crate::pipes::query_class(b, h, class, length, buffer).map(|v| (NtStatus::SUCCESS, v));
    }
    if class == ic::FILE_MAILSLOT_QUERY_INFORMATION {
        return crate::base::mailslot::query(b, h, length, buffer).map(|v| (NtStatus::SUCCESS, v));
    }
    // A pipe end answers the set-only FileLinkInformation with
    // STATUS_INVALID_INFO_CLASS (observed, D282's "internal" line).
    if class == ic::FILE_LINK_INFORMATION
        && !h.is_pseudo()
        && b.handles.get(h).is_ok_and(|e| crate::pipes::end_of(&e.object).is_some())
    {
        return Err(NtStatus::INVALID_INFO_CLASS);
    }
    let size = query_size(class)?;
    if (length as usize) < size {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !buffer.is_multiple_of(if size >= 8 { 8 } else { 4 }) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let e = entry(b, h)?;
    let (object, granted) = (e.object.clone(), e.access.0);
    let f = match &object {
        Object::File(f) if f.pipe.is_some() => return crate::pipes::query_end(f, class, granted, length),
        Object::File(f) => f.clone(),
        Object::StdStream(s) => return std_query(b, *s, class, granted),
        Object::NullDevice(_) | Object::NamedPipeRoot(_) | Object::Socket(_) => return device_query(class, granted),
        Object::CngDevice(d) => return cng_query(class, granted, d.mode),
        Object::Console(_) => return console_query(class, granted),
        Object::Process
        | Object::Thread(_)
        | Object::Sync(_)
        | Object::Section(_)
        | Object::IoCompletion(_)
        | Object::Child(_)
        | Object::ChildThread(_)
        | Object::Key(_)
        | Object::Token(_)
        | Object::Job(_)
        | Object::GpuShared(_)
        | Object::KeyedEvent(_)
        | Object::Namespace(_)
        | Object::Base(_) => {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        }
    };
    let m = Stat::from(&f.file.metadata().map_err(|e| io_status(&e))?);
    // A symlink reparse point opened itself (D833).
    let m = match m.is_symlink() {
        true => m.as_link(
            f.is_dir,
            crate::reparse::link_of(&f).map_or(nt_types::file::reparse::TAG_SYMLINK, |l| l.kind.tag()),
        ),
        false => m,
    };
    let sparse = m.is_file() && !m.is_reparse() && sys::fs::is_sparse(std::os::fd::AsFd::as_fd(&f.file));
    let pending = f.share.as_ref().is_some_and(|r| r.pending());
    let id = file_id(&b.ids, &m);
    if matches!(class, ic::FILE_INTERNAL_INFORMATION | ic::FILE_ALL_INFORMATION | ic::FILE_ID_INFORMATION) {
        b.ids.lock().unwrap_or_else(|p| p.into_inner()).seen(&m, &Arc::new(f.nt_path()), None);
    }
    let name = match &f.mailslot {
        Some(m) => m.name.iter().flat_map(|u| u.to_le_bytes()).collect(),
        None => utf16_bytes(&volume_path(&f.nt_path())),
    };
    let mode = f.mode;
    let fixed: Vec<u8> = match class {
        ic::FILE_BASIC_INFORMATION => to_bytes(&basic(&m, sparse)),
        ic::FILE_STANDARD_INFORMATION => to_bytes(&standard(&m, pending, sparse)),
        ic::FILE_INTERNAL_INFORMATION => id.to_le_bytes().to_vec(),
        ic::FILE_EA_INFORMATION => crate::base::ea::size(&f).to_le_bytes().to_vec(),
        ic::FILE_ALIGNMENT_INFORMATION => vec![0; 4],
        ic::FILE_ACCESS_INFORMATION => granted.to_le_bytes().to_vec(),
        ic::FILE_POSITION_INFORMATION => f.position().to_le_bytes().to_vec(),
        ic::FILE_MODE_INFORMATION => mode.to_le_bytes().to_vec(),
        ic::FILE_IO_COMPLETION_NOTIFICATION_INFORMATION => {
            f.completion_modes.load(Ordering::Relaxed).to_le_bytes().to_vec()
        }
        ic::FILE_NETWORK_OPEN_INFORMATION => to_bytes(&network_open(&m, sparse)),
        ic::FILE_ATTRIBUTE_TAG_INFORMATION => to_bytes(&FileAttributeTagInformation {
            file_attributes: attributes(&m, sparse),
            reparse_tag: m.reparse_tag(),
        }),
        ic::FILE_ID_INFORMATION => to_bytes(&FileIdInformation {
            volume_serial_number: VOLUME_SERIAL as u64,
            file_id: u128::from(id).to_le_bytes(),
        }),
        ic::FILE_NAME_INFORMATION | ic::FILE_NORMALIZED_NAME_INFORMATION => {
            return Ok(with_name(&FileNameInformation { file_name_length: name.len() as u32 }, &name, length));
        }
        ic::FILE_STREAM_INFORMATION => return Ok(streams(&m, length, sparse)),
        ic::FILE_ALL_INFORMATION => {
            let all = FileAllInformation {
                basic_information: basic(&m, sparse),
                standard_information: standard(&m, pending, sparse),
                internal_information: id,
                ea_information: crate::base::ea::size(&f),
                access_information: granted,
                position_information: f.position() as i64,
                mode_information: mode,
                name_information: FileNameInformation { file_name_length: name.len() as u32 },
                ..Default::default()
            };
            return Ok(with_name(&all, &name, length));
        }
        _ => unreachable!("query_size admitted it"),
    };
    Ok((NtStatus::SUCCESS, fixed))
}

/// `FileStreamInformation`, as NTFS answers it. The virtual FS has no
/// alternate data streams (a `:` in a name is invalid, [`vfs`]), so a file
/// has exactly its unnamed data stream, `::$DATA`, and a directory has no
/// stream at all (an empty answer). Entries are written whole: one that
/// does not fit in `length` ends the answer with `STATUS_BUFFER_OVERFLOW`.
fn streams(m: &Stat, length: u32, sparse: bool) -> (NtStatus, Vec<u8>) {
    if m.is_dir() {
        return (NtStatus::SUCCESS, Vec::new());
    }
    let name = utf16_bytes("::$DATA");
    let (eof, alloc) = sizes(m, sparse);
    let mut v = to_bytes(&FileStreamInformation {
        next_entry_offset: 0,
        stream_name_length: name.len() as u32,
        stream_size: eof as i64,
        stream_allocation_size: alloc as i64,
    });
    v.extend_from_slice(&name);
    if v.len() > length as usize { (NtStatus::BUFFER_OVERFLOW, Vec::new()) } else { (NtStatus::SUCCESS, v) }
}

/// `NtCancelIoFileEx`. Every NT-layer operation completes in the call that
/// issued it (there is no overlapped I/O yet), so no request is ever
/// pending to cancel: a handle to a file, a std stream or the null device
/// answers `STATUS_NOT_FOUND`, as Windows does with nothing pending. Any
/// other object is `STATUS_OBJECT_TYPE_MISMATCH` and a bad handle
/// `STATUS_INVALID_HANDLE`. Known gap: Windows also cancels a synchronous
/// request another thread has blocked in (a read of a pipe); that is not
/// done.
/// `NtCancelIoFileEx(FileHandle, IoRequestToCancel, IoStatusBlock)` (D258):
/// ask the live requests on the handle's file object, from any thread of
/// the process, or only the one whose `IO_STATUS_BLOCK` is at
/// `IoRequestToCancel`, to cancel. `STATUS_NOT_FOUND` if none could be
/// asked (terminal ones and the blocking executor's are not found).
pub(crate) fn cancel_io(
    b: &mut NtLayer,
    h: Handle,
    request: u64,
    io_status: guest_mem::GuestPtr<nt_abi::IoStatusBlock>,
) -> Result<NtReply, NtStatus> {
    let f = match &entry(b, h)?.object {
        Object::File(f) => f.clone(),
        // A console read on this handle object (D652 item 3).
        Object::Console(c) => {
            let c = c.clone();
            let outcomes = b.pending.cancel_object(|o| c.same_object(o), None, (request != 0).then_some(request));
            let found = outcomes.iter().any(|(_, o)| o.found());
            b.send_cancels(&outcomes);
            if !found {
                return Err(NtStatus::NOT_FOUND);
            }
            return Ok(NtReply::io(NtStatus::SUCCESS, 0, io_status));
        }
        Object::StdStream(_) | Object::NullDevice(_) | Object::NamedPipeRoot(_) | Object::CngDevice(_) => {
            return Err(NtStatus::NOT_FOUND);
        }
        // Its overlapped calls (D1657), and the blocked ones, which have no
        // block.
        Object::Socket(s) => {
            let s = s.clone();
            let calls = crate::sockets::overlapped::cancel_calls(b, &s, None, (request != 0).then_some(request));
            if !(request == 0 && crate::sockets::cancel(&s)) && !calls {
                return Err(NtStatus::NOT_FOUND);
            }
            return Ok(NtReply::io(NtStatus::SUCCESS, 0, io_status));
        }
        Object::Process
        | Object::Thread(_)
        | Object::Sync(_)
        | Object::Section(_)
        | Object::IoCompletion(_)
        | Object::Child(_)
        | Object::ChildThread(_)
        | Object::Key(_)
        | Object::Token(_)
        | Object::Job(_)
        | Object::GpuShared(_)
        | Object::KeyedEvent(_)
        | Object::Namespace(_)
        | Object::Base(_) => {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        }
    };
    let outcomes = b.pending.cancel_matching(&f, (request != 0).then_some(request));
    let found = outcomes.iter().any(|(_, o)| o.found());
    b.send_cancels(&outcomes);
    if !found {
        return Err(NtStatus::NOT_FOUND);
    }
    Ok(NtReply::io(NtStatus::SUCCESS, 0, io_status))
}

/// `NtCancelSynchronousIoFile(ThreadHandle, IoRequestToCancel,
/// IoStatusBlock)` (D362): ask the synchronous request the thread waits in
/// to cancel, or only the one whose `IO_STATUS_BLOCK` is at
/// `IoRequestToCancel`. The handle needs `THREAD_TERMINATE`.
/// `STATUS_NOT_FOUND` if none could be asked: the thread waits in no
/// request a cancel reaches (a regular file's transfer is short and is not
/// one, D360).
pub(crate) fn cancel_synchronous_io(
    b: &mut NtLayer,
    ctx: &CallCtx,
    thread: Handle,
    request: u64,
    io_status: guest_mem::GuestPtr<nt_abi::IoStatusBlock>,
) -> Result<NtReply, NtStatus> {
    let tid = crate::threads::tid_of(b, ctx, thread, nt_types::sync::thread::TERMINATE)?;
    let outcomes = b.pending.cancel_synchronous(tid, (request != 0).then_some(request));
    let found = outcomes.iter().any(|(_, o)| o.found());
    b.send_cancels(&outcomes);
    // Its IO_STATUS_BLOCK gets the status either way (observed, D363).
    let status = if found { NtStatus::SUCCESS } else { NtStatus::NOT_FOUND };
    Ok(NtReply::io(status, 0, io_status))
}

/// `NtCancelIoFile` (D261): ask the live requests on the handle's file
/// object that the calling thread issued to cancel. Success whether or not
/// one was reached (`CancelIo` documents no not-found case); it does not
/// wait for them.
pub(crate) fn cancel_io_thread(
    b: &mut NtLayer,
    ctx: &CallCtx,
    h: Handle,
    io_status: guest_mem::GuestPtr<nt_abi::IoStatusBlock>,
) -> Result<NtReply, NtStatus> {
    let f = match &entry(b, h)?.object {
        Object::File(f) => f.clone(),
        Object::Console(c) => {
            let c = c.clone();
            let outcomes = b.pending.cancel_object(|o| c.same_object(o), Some(ctx.tid), None);
            b.send_cancels(&outcomes);
            return Ok(NtReply::io(NtStatus::SUCCESS, 0, io_status));
        }
        Object::Socket(s) => {
            let s = s.clone();
            crate::sockets::overlapped::cancel_calls(b, &s, Some(ctx.tid), None);
            return Ok(NtReply::io(NtStatus::SUCCESS, 0, io_status));
        }
        Object::StdStream(_) | Object::NullDevice(_) | Object::NamedPipeRoot(_) | Object::CngDevice(_) => {
            return Ok(NtReply::io(NtStatus::SUCCESS, 0, io_status));
        }
        Object::Process
        | Object::Thread(_)
        | Object::Sync(_)
        | Object::Section(_)
        | Object::IoCompletion(_)
        | Object::Child(_)
        | Object::ChildThread(_)
        | Object::Key(_)
        | Object::Token(_)
        | Object::Job(_)
        | Object::GpuShared(_)
        | Object::KeyedEvent(_)
        | Object::Namespace(_)
        | Object::Base(_) => {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        }
    };
    let outcomes = b.pending.cancel_thread_file(&f, ctx.tid);
    b.send_cancels(&outcomes);
    Ok(NtReply::io(NtStatus::SUCCESS, 0, io_status))
}

/// What the host says about a std stream's fd: its metadata, if the fd is
/// there and is a regular file or a device.
fn std_meta(b: &NtLayer, s: StdStream) -> Option<std::fs::Metadata> {
    b.streams.files[s as usize].as_ref()?.metadata().ok()
}

/// The device type a std stream reports.
fn std_device(b: &NtLayer, s: StdStream) -> u32 {
    use std::os::unix::fs::FileTypeExt;
    match std_meta(b, s) {
        Some(m) if m.is_file() => device::DISK,
        Some(m) if m.file_type().is_char_device() => {
            // /dev/null (1, 3) is the null device; any other character
            // device, a terminal for one, reports as a console device
            // (`FILE_TYPE_CHAR`), though no console object exists.
            if m.rdev() == 0x0103 { device::NULL } else { device::CONSOLE }
        }
        _ => device::NAMED_PIPE,
    }
}

/// The information classes of a std stream: what Windows answers for a
/// redirected handle of that kind. A regular file reports its size, times
/// and position; pipes and devices report zeros.
fn std_query(b: &NtLayer, s: StdStream, class: u32, granted: u32) -> Result<(NtStatus, Vec<u8>), NtStatus> {
    let meta = std_meta(b, s).filter(|m| m.is_file());
    let Some(m) = meta else { return device_query(class, granted) };
    let m = Stat::from(&m);
    let pos = || {
        let f = b.streams.files[s as usize].as_ref().expect("has metadata");
        let mut f: &std::fs::File = f;
        f.stream_position().unwrap_or(0)
    };
    let v = match class {
        ic::FILE_BASIC_INFORMATION => to_bytes(&basic(&m, false)),
        ic::FILE_STANDARD_INFORMATION => to_bytes(&standard(&m, false, false)),
        ic::FILE_POSITION_INFORMATION => pos().to_le_bytes().to_vec(),
        ic::FILE_NETWORK_OPEN_INFORMATION => to_bytes(&network_open(&m, false)),
        ic::FILE_ATTRIBUTE_TAG_INFORMATION => {
            to_bytes(&FileAttributeTagInformation { file_attributes: attributes(&m, false), reparse_tag: 0 })
        }
        ic::FILE_ACCESS_INFORMATION => granted.to_le_bytes().to_vec(),
        ic::FILE_MODE_INFORMATION => opt::FILE_SYNCHRONOUS_IO_NONALERT.to_le_bytes().to_vec(),
        ic::FILE_EA_INFORMATION | ic::FILE_ALIGNMENT_INFORMATION => vec![0; 4],
        // The host path of a redirected std stream is not the guest's to
        // know.
        _ => return Err(NtStatus::INVALID_DEVICE_REQUEST),
    };
    Ok((NtStatus::SUCCESS, v))
}

/// Information classes of the null device and of std streams that are
/// pipes or devices.
fn device_query(class: u32, granted: u32) -> Result<(NtStatus, Vec<u8>), NtStatus> {
    let v = match class {
        ic::FILE_STANDARD_INFORMATION => {
            to_bytes(&FileStandardInformation { number_of_links: 1, ..Default::default() })
        }
        ic::FILE_POSITION_INFORMATION => vec![0; 8],
        ic::FILE_ACCESS_INFORMATION => granted.to_le_bytes().to_vec(),
        ic::FILE_MODE_INFORMATION => opt::FILE_SYNCHRONOUS_IO_NONALERT.to_le_bytes().to_vec(),
        ic::FILE_EA_INFORMATION | ic::FILE_ALIGNMENT_INFORMATION => vec![0; 4],
        _ => return Err(NtStatus::INVALID_DEVICE_REQUEST),
    };
    Ok((NtStatus::SUCCESS, v))
}

/// The information classes of a console handle (D651 item 3): its
/// position is 0 (`handles-set-pointer-* 0 0`); its size, names and
/// times are `STATUS_INVALID_DEVICE_REQUEST`, which `GetFileSize`,
/// `GetFileInformationByHandle` and `GetFinalPathNameByHandleW` report as
/// `ERROR_INVALID_FUNCTION` (`handles-file-size-*`, `-file-info-*`,
/// `-final-path-*`).
fn console_query(class: u32, granted: u32) -> Result<(NtStatus, Vec<u8>), NtStatus> {
    let v = match class {
        ic::FILE_POSITION_INFORMATION => vec![0; 8],
        ic::FILE_ACCESS_INFORMATION => granted.to_le_bytes().to_vec(),
        ic::FILE_MODE_INFORMATION => opt::FILE_SYNCHRONOUS_IO_NONALERT.to_le_bytes().to_vec(),
        _ => return Err(NtStatus::INVALID_DEVICE_REQUEST),
    };
    Ok((NtStatus::SUCCESS, v))
}

/// The information classes of `\Device\CNG` (D575 item 3): the null
/// device's, with the open's synchronous options as its mode, and
/// `FileBasicInformation` refused without `FILE_READ_ATTRIBUTES`
/// (`cng-file-info-basic`).
fn cng_query(class: u32, granted: u32, mode: u32) -> Result<(NtStatus, Vec<u8>), NtStatus> {
    match class {
        ic::FILE_MODE_INFORMATION => Ok((NtStatus::SUCCESS, mode.to_le_bytes().to_vec())),
        ic::FILE_BASIC_INFORMATION if granted & acc::FILE_READ_ATTRIBUTES == 0 => Err(NtStatus::ACCESS_DENIED),
        _ => device_query(class, granted),
    }
}

/// `NtSetInformationFile`: basic (times, read-only), rename, disposition,
/// position, allocation and end of file.
pub(crate) fn set_information(
    b: &mut NtLayer,
    _ctx: &crate::CallCtx,
    h: Handle,
    class: u32,
    data: &[u8],
) -> Result<(), NtStatus> {
    // The pipe classes (D282): only FilePipeInformation is set, on a pipe
    // end; on any other file it is an invalid parameter (observed).
    if matches!(class, ic::FILE_PIPE_INFORMATION | ic::FILE_PIPE_LOCAL_INFORMATION | ic::FILE_PIPE_REMOTE_INFORMATION) {
        let e = entry(b, h)?;
        return match &e.object {
            Object::File(f) if f.pipe.is_some() && class == ic::FILE_PIPE_INFORMATION => {
                crate::pipes::set_information(f, e.access.0, data)
            }
            Object::File(_)
            | Object::StdStream(_)
            | Object::NullDevice(_)
            | Object::NamedPipeRoot(_)
            | Object::CngDevice(_) => Err(NtStatus::INVALID_PARAMETER),
            _ => Err(NtStatus::OBJECT_TYPE_MISMATCH),
        };
    }
    if class == ic::FILE_MAILSLOT_SET_INFORMATION {
        return crate::base::mailslot::set(b, h, data);
    }
    let min = match class {
        ic::FILE_BASIC_INFORMATION => FileBasicInformation::SIZE,
        // FILE_LINK_INFORMATION has FILE_RENAME_INFORMATION's layout.
        ic::FILE_RENAME_INFORMATION | ic::FILE_RENAME_INFORMATION_EX | ic::FILE_LINK_INFORMATION => {
            FileRenameInformation::SIZE
        }
        ic::FILE_DISPOSITION_INFORMATION => 1,
        ic::FILE_DISPOSITION_INFORMATION_EX => 4,
        ic::FILE_POSITION_INFORMATION | ic::FILE_ALLOCATION_INFORMATION | ic::FILE_END_OF_FILE_INFORMATION => 8,
        ic::FILE_COMPLETION_INFORMATION => FileCompletionInformation::SIZE,
        ic::FILE_IO_COMPLETION_NOTIFICATION_INFORMATION => 4,
        ic::FILE_VALID_DATA_LENGTH_INFORMATION => 8,
        c if known_file_class(c) => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    };
    if data.len() < min {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    // The single-value classes, each its value at 0 (at least `min` bytes):
    // FILE_POSITION_INFORMATION's LARGE_INTEGER, the ULONG flags of
    // FILE_IO_COMPLETION_NOTIFICATION_INFORMATION and
    // FILE_DISPOSITION_INFORMATION_EX.
    let i64_value = || i64::read_from(data).expect("at least `min` bytes");
    let u32_value = || u32::read_from(data).expect("at least `min` bytes");
    let e = entry(b, h)?;
    let granted = e.access.0;
    // The port and the notification modes, of a file object or a socket.
    let object = e.object.clone();
    if let Some((cell, kept)) = completion_cell(&object) {
        match class {
            // D267 item 3: the port and the full-width key, once per file
            // object; no access right on the file is needed.
            ic::FILE_COMPLETION_INFORMATION => {
                let info = FileCompletionInformation::read_from(data).ok_or(NtStatus::INFO_LENGTH_MISMATCH)?;
                let mode = if let Object::File(f) = &object { f.mode } else { 0 };
                return crate::ports::associate(b, cell, mode, Handle(info.port), info.key);
            }
            // D267 item 4: or-ed in, never cleared.
            ic::FILE_IO_COMPLETION_NOTIFICATION_INFORMATION => {
                let modes = u32_value();
                if modes & !nt_types::file::completion_modes::VALID != 0 {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
                kept.fetch_or(modes, Ordering::Relaxed);
                return Ok(());
            }
            _ => {}
        }
    }
    let f = match object {
        Object::File(f) => f,
        Object::Process
        | Object::Thread(_)
        | Object::Sync(_)
        | Object::Section(_)
        | Object::IoCompletion(_)
        | Object::Child(_)
        | Object::ChildThread(_)
        | Object::Key(_)
        | Object::Token(_)
        | Object::Job(_)
        | Object::GpuShared(_) => {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        }
        // Positions of streams and devices are not kept; nothing else
        // applies to them.
        _ if class == ic::FILE_POSITION_INFORMATION => {
            return if i64_value() < 0 { Err(NtStatus::INVALID_PARAMETER) } else { Ok(()) };
        }
        _ => return Err(NtStatus::INVALID_DEVICE_REQUEST),
    };
    let need = |right: u32| if granted & right != 0 { Ok(()) } else { Err(NtStatus::ACCESS_DENIED) };
    // A pipe end takes its completion settings (above); times, names and
    // dispositions are not implemented for it (D282), nor for a mailslot's.
    if f.pipe.is_some() || f.mailslot.is_some() {
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    match class {
        ic::FILE_POSITION_INFORMATION | ic::FILE_END_OF_FILE_INFORMATION | ic::FILE_ALLOCATION_INFORMATION => {
            unreachable!("deferred to IoOp outside the NT-layer mutex")
        }
        // SetFileValidData (D302): Windows checks SeManageVolumePrivilege
        // when the handle is opened; no minwine handle can hold it.
        ic::FILE_VALID_DATA_LENGTH_INFORMATION => {
            need(acc::FILE_WRITE_DATA)?;
            Err(NtStatus::PRIVILEGE_NOT_HELD)
        }
        ic::FILE_BASIC_INFORMATION => {
            need(acc::FILE_WRITE_ATTRIBUTES)?;
            let mut t = std::fs::FileTimes::new();
            let info = FileBasicInformation::read_from(data).ok_or(NtStatus::INFO_LENGTH_MISMATCH)?;
            let (access_time, write_time) = (info.last_access_time, info.last_write_time);
            // 0 leaves a time alone, and so do -1 and -2 (stop and resume
            // updating it), which a host file cannot honour.
            if access_time > 0 {
                t = t.set_accessed(unix_time(access_time as u64));
            }
            if write_time > 0 {
                t = t.set_modified(unix_time(write_time as u64));
            }
            f.file.set_times(t).map_err(|e| io_status(&e))?;
            let a = info.file_attributes;
            if a != 0 && !f.is_dir {
                let mut p = f.file.metadata().map_err(|e| io_status(&e))?.permissions();
                let mode = if a & attr::READONLY != 0 { p.mode() & !0o222 } else { p.mode() | 0o200 };
                p.set_mode(mode);
                f.file.set_permissions(p).map_err(|e| io_status(&e))?;
            }
            Ok(())
        }
        ic::FILE_DISPOSITION_INFORMATION | ic::FILE_DISPOSITION_INFORMATION_EX => {
            let flags = if class == ic::FILE_DISPOSITION_INFORMATION {
                if data[0] != 0 { disposition_ex::DELETE } else { 0 }
            } else {
                u32_value()
            };
            need(acc::DELETE)?;
            dispose(&f, flags)
        }
        ic::FILE_RENAME_INFORMATION | ic::FILE_RENAME_INFORMATION_EX | ic::FILE_LINK_INFORMATION => {
            // A new name for the file needs no right on it (D839,
            // inferred); a rename takes the old one away, so it needs DELETE.
            if class != ic::FILE_LINK_INFORMATION {
                need(acc::DELETE)?;
            }
            // At least `SIZE` bytes (`min` above); the name follows them.
            let info = FileRenameInformation::read_from(data).ok_or(NtStatus::INFO_LENGTH_MISMATCH)?;
            const NAME: usize = FileRenameInformation::SIZE;
            // `ReplaceIfExists` is the union's low byte.
            let flags =
                if class == ic::FILE_RENAME_INFORMATION_EX { info.flags } else { (info.flags as u8 != 0) as u32 };
            let root = Handle(info.root_directory);
            let len = info.file_name_length as usize;
            if !len.is_multiple_of(2) || data.len() < NAME + len || len == 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let units: Vec<u16> =
                data[NAME..NAME + len].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let name = vfs::utf16_name(&units)?;
            if class == ic::FILE_LINK_INFORMATION {
                return link(b, &f, root, &name, flags & rename_ex::REPLACE_IF_EXISTS != 0);
            }
            rename(
                b,
                &f,
                root,
                &name,
                flags & rename_ex::REPLACE_IF_EXISTS != 0,
                flags & rename_ex::POSIX_SEMANTICS != 0,
            )
        }
        _ => unreachable!("matched above"),
    }
}

/// Can `file` be deleted? A directory must be empty and a read-only file
/// is refused unless `flags` ignore it, as Windows does.
pub(crate) fn deletable(file: &std::fs::File, is_dir: bool, flags: u32) -> Result<(), NtStatus> {
    let m = file.metadata().map_err(|e| io_status(&e))?;
    // A symlink reparse point goes as a name, whatever its target (D833).
    if m.file_type().is_symlink() {
        return Ok(());
    }
    if is_dir && !Vfs::is_empty_dir(file)? {
        return Err(NtStatus::DIRECTORY_NOT_EMPTY);
    }
    if !is_dir && m.mode() & 0o200 == 0 && flags & disposition_ex::IGNORE_READONLY_ATTRIBUTE == 0 {
        return Err(NtStatus::CANNOT_DELETE);
    }
    Ok(())
}

/// Set or reset the delete disposition through `f` (D292 rules 7 and 8):
/// the file's, kept in the prefix's share catalog (D293, D295). The delete
/// is pending at once; the name goes when the last open of the file
/// closes, or, with POSIX semantics, when `f` closes.
pub(crate) fn dispose(f: &FileObject, flags: u32) -> Result<(), NtStatus> {
    let Some(rec) = f.share.as_ref() else { return Err(NtStatus::ACCESS_DENIED) };
    if flags & disposition_ex::DELETE == 0 {
        return rec.dispose(false, false, false, None);
    }
    let host = f.host.lock().unwrap_or_else(|p| p.into_inner());
    let Some(h) = host.as_ref() else {
        // A root directory.
        return Err(NtStatus::ACCESS_DENIED);
    };
    deletable(&f.file, f.is_dir, flags)?;
    let path = crate::share::host_path(h).ok_or(NtStatus::ACCESS_DENIED)?;
    // A mapped image refuses a classic delete; a POSIX delete checks it
    // only when asked (FILE_DISPOSITION_FORCE_IMAGE_SECTION_CHECK, D445).
    let posix = flags & disposition_ex::POSIX_SEMANTICS != 0;
    let image_check = !posix || flags & disposition_ex::FORCE_IMAGE_SECTION_CHECK != 0;
    rec.dispose(true, posix, image_check, Some(&path))
}

/// The new name of `FileRenameInformation` and `FileLinkInformation`: a
/// name with no separator stays in `f`'s directory; otherwise it is
/// relative to `root`, or an absolute NT path. Another drive is
/// `STATUS_NOT_SAME_DEVICE`.
fn target_path(b: &mut NtLayer, f: &Arc<FileObject>, root: Handle, name: &str) -> Result<NtPath, NtStatus> {
    let from = f.nt_path();
    let target = if root != Handle::NULL {
        let base = match &b.handles.get(root)?.object {
            Object::File(d) if d.is_dir => d.nt_path(),
            Object::File(_) => return Err(NtStatus::NOT_A_DIRECTORY),
            _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
        };
        vfs::normalize_relative(&base, name)?
    } else if !name.contains('\\') {
        match &from {
            NtPath::File { root, components, .. } if !components.is_empty() => {
                let parent = NtPath::File {
                    root: *root,
                    components: components[..components.len() - 1].to_vec(),
                    trailing_separator: false,
                };
                vfs::normalize_relative(&parent, name)?
            }
            _ => return Err(NtStatus::ACCESS_DENIED),
        }
    } else {
        b.normalize_name(name)?
    };
    match (&from, &target) {
        (NtPath::File { root: a, .. }, NtPath::File { root: c, .. }) if a == c => Ok(target),
        _ => Err(NtStatus::NOT_SAME_DEVICE),
    }
}

/// `FileLinkInformation` (D839): a further name for the file, a host hard
/// link. A directory has no hard links (`STATUS_FILE_IS_A_DIRECTORY`). An
/// existing target is replaced only with `replace`, and not when any
/// process has it open (D292 rule 12, as a rename); the file's own name
/// is left as it is.
fn link(b: &mut NtLayer, f: &Arc<FileObject>, root: Handle, name: &str, replace: bool) -> Result<(), NtStatus> {
    if f.is_dir {
        return Err(NtStatus::FILE_IS_A_DIRECTORY);
    }
    let target = target_path(b, f, root, name)?;
    if replace {
        match b.vfs.stat(&target) {
            Ok(meta) => {
                let mine = f.file.metadata().map_err(|e| io_status(&e))?;
                if (meta.dev(), meta.ino()) == (mine.dev(), mine.ino()) {
                    return Ok(());
                }
                b.catalog()?.replace_check((meta.dev(), meta.ino()))?;
            }
            Err(NtStatus::OBJECT_NAME_NOT_FOUND) => {}
            Err(status) => return Err(status),
        }
    }
    // A handle without DELETE keeps no host name: the file's current one.
    let host = f.host.lock().unwrap_or_else(|p| p.into_inner());
    match host.as_ref() {
        Some(h) => b.vfs.link(h, &target, replace),
        None => {
            let mine = f.file.metadata().map_err(|e| io_status(&e))?;
            let h = b.vfs.host_name(&f.nt_path(), (mine.dev(), mine.ino()))?;
            b.vfs.link(&h, &target, replace)
        }
    }
}

/// `FileRenameInformation`: the new name as [`target_path`] resolves it.
fn rename(
    b: &mut NtLayer,
    f: &Arc<FileObject>,
    root: Handle,
    name: &str,
    replace: bool,
    posix: bool,
) -> Result<(), NtStatus> {
    let target = target_path(b, f, root, name)?;
    // A target any process has open, even attribute-only, is not replaced
    // (D292 rule 12), unless it is this file; a POSIX rename replaces it
    // (rule 13).
    if replace && !posix {
        match b.vfs.stat(&target) {
            Ok(meta) => {
                let mine = f.file.metadata().map_err(|e| io_status(&e))?;
                if (meta.dev(), meta.ino()) != (mine.dev(), mine.ino()) {
                    b.catalog()?.replace_check((meta.dev(), meta.ino()))?;
                }
            }
            Err(NtStatus::OBJECT_NAME_NOT_FOUND) => {}
            Err(status) => return Err(status),
        }
    }
    let mut host = f.host.lock().unwrap_or_else(|p| p.into_inner());
    let h = host.as_ref().ok_or(NtStatus::ACCESS_DENIED)?;
    let new = b.vfs.rename(h, &target, replace)?;
    // A pending delete's recorded name follows the file (D295).
    if let Some(rec) = &f.share {
        rec.renamed(crate::share::host_path(&new).as_deref());
    }
    *host = Some(new);
    if let Ok(m) = f.file.metadata() {
        let m = Stat::from(&m);
        b.ids.lock().unwrap_or_else(|p| p.into_inner()).moved((m.dev(), m.ino()), &target);
    }
    *f.path.lock().unwrap_or_else(|p| p.into_inner()) = target;
    Ok(())
}

/// `NtFlushBuffersFile`: data is written through to the host as it
/// arrives, so flushing makes it durable (`fsync`), or flushes a stream.
/// `NtQueryVolumeInformationFile`. Files and directories are on the
/// virtual C: volume; std streams and the null device are devices.
pub(crate) fn query_volume(
    b: &mut NtLayer,
    h: Handle,
    class: u32,
    length: u32,
    buffer: u64,
) -> Result<(NtStatus, Vec<u8>), NtStatus> {
    let size = match class {
        fs_class::VOLUME => FileFsVolumeInformation::SIZE,
        fs_class::SIZE => FileFsSizeInformation::SIZE,
        fs_class::DEVICE => FileFsDeviceInformation::SIZE,
        fs_class::ATTRIBUTE => FileFsAttributeInformation::SIZE,
        fs_class::FULL_SIZE => FileFsFullSizeInformation::SIZE,
        c if (1..fs_class::MAXIMUM).contains(&c) => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    };
    if (length as usize) < size {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !buffer.is_multiple_of(if size >= 8 { 8 } else { 4 }) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let e = entry(b, h)?;
    let object = e.object.clone();
    let device_type = match &object {
        Object::File(f) if f.pipe.is_some() => device::NAMED_PIPE,
        Object::File(f) if f.mailslot.is_some() => device::MAILSLOT,
        Object::File(f) if f.serial.is_some() => device::SERIAL_PORT,
        Object::File(_) => device::DISK,
        Object::StdStream(s) => std_device(b, *s),
        Object::NullDevice(_) => device::NULL,
        Object::NamedPipeRoot(_) => device::NAMED_PIPE,
        Object::CngDevice(_) => device::CRYPT_PROVIDER,
        // GetFileType gives FILE_TYPE_PIPE (D749 item 1, inferred).
        Object::Socket(_) => device::NAMED_PIPE,
        Object::Console(_) => device::CONSOLE,
        Object::Process
        | Object::Thread(_)
        | Object::Sync(_)
        | Object::Section(_)
        | Object::IoCompletion(_)
        | Object::Child(_)
        | Object::ChildThread(_)
        | Object::Key(_)
        | Object::Token(_)
        | Object::Job(_)
        | Object::GpuShared(_)
        | Object::KeyedEvent(_)
        | Object::Namespace(_)
        | Object::Base(_) => {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        }
    };
    if class == fs_class::DEVICE {
        let chars = match device_type {
            device::DISK => device::IS_MOUNTED,
            device::CRYPT_PROVIDER => device::SECURE_OPEN,
            // `handles-fs-device-* chars=0x20000` (D651 item 3); a std
            // stream that is a terminal without a console answers 0, as
            // before.
            _ if matches!(object, Object::Console(_)) => device::ALLOW_APPCONTAINER_TRAVERSAL,
            _ => 0,
        };
        let v = to_bytes(&FileFsDeviceInformation { device_type, characteristics: chars });
        return Ok((NtStatus::SUCCESS, v));
    }
    // `cng-fs-volume` (D575 item 3): every other class of the device.
    if matches!(object, Object::CngDevice(_)) {
        return Err(NtStatus::INVALID_INFO_CLASS);
    }
    if !matches!(&object, Object::File(f) if f.pipe.is_none() && f.mailslot.is_none() && f.serial.is_none()) {
        return Err(NtStatus::INVALID_DEVICE_REQUEST);
    }
    let (total, free) = (VOLUME_BYTES / CLUSTER, VOLUME_FREE_BYTES / CLUSTER);
    let v = match class {
        fs_class::VOLUME => {
            // The label (D1304). A caller with room for the C structure's 24
            // bytes only has no use for one, and the registry stays shut.
            let root = match &object {
                Object::File(f) if length > 24 => f.nt_path().root(),
                _ => None,
            };
            let label = root.map(|r| crate::base::volumes::label(b, r)).unwrap_or_default();
            let label: Vec<u8> = label.iter().flat_map(|u| u.to_le_bytes()).collect();
            let fixed = FileFsVolumeInformation {
                volume_serial_number: VOLUME_SERIAL,
                volume_label_length: label.len() as u32,
                ..Default::default()
            };
            return Ok(with_name(&fixed, &label, length));
        }
        fs_class::SIZE => to_bytes(&FileFsSizeInformation {
            total_allocation_units: total as i64,
            available_allocation_units: free as i64,
            sectors_per_allocation_unit: SECTORS_PER_CLUSTER,
            bytes_per_sector: SECTOR,
        }),
        fs_class::FULL_SIZE => to_bytes(&FileFsFullSizeInformation {
            total_allocation_units: total as i64,
            caller_available_allocation_units: free as i64,
            actual_available_allocation_units: free as i64,
            sectors_per_allocation_unit: SECTORS_PER_CLUSTER,
            bytes_per_sector: SECTOR,
        }),
        fs_class::ATTRIBUTE => {
            let name = utf16_bytes("NTFS");
            let fixed = FileFsAttributeInformation {
                file_system_attributes: FS_ATTRIBUTES,
                maximum_component_name_length: vfs::MAX_COMPONENT as i32,
                file_system_name_length: name.len() as u32,
            };
            return Ok(with_name(&fixed, &name, length));
        }
        _ => unreachable!("sized above"),
    };
    Ok((NtStatus::SUCCESS, v))
}

/// Where each directory class puts the name: the size of its fixed part.
fn dir_name_offset(class: u32) -> Result<usize, NtStatus> {
    Ok(match class {
        ic::FILE_DIRECTORY_INFORMATION => FileDirectoryInformation::SIZE,
        ic::FILE_FULL_DIRECTORY_INFORMATION => FileFullDirInformation::SIZE,
        ic::FILE_ID_FULL_DIRECTORY_INFORMATION => FileIdFullDirInformation::SIZE,
        ic::FILE_BOTH_DIRECTORY_INFORMATION => FileBothDirInformation::SIZE,
        ic::FILE_ID_BOTH_DIRECTORY_INFORMATION => FileIdBothDirInformation::SIZE,
        ic::FILE_NAMES_INFORMATION => FileNamesInformation::SIZE,
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    })
}

/// `NextEntryOffset`, where every directory class starts.
const NEXT_ENTRY_OFFSET: usize = offset_of!(FileDirectoryInformation, next_entry_offset);
const _: () = assert!(offset_of!(FileNamesInformation, next_entry_offset) == NEXT_ENTRY_OFFSET);

/// One directory entry of `class`: its fixed part, with `full` as the
/// name's length, then `name` (the name, maybe cut to the room left).
fn dir_entry(class: u32, e: &DirEntry, id: u64, name: &[u8], full: u32) -> Vec<u8> {
    let mut v = if class == ic::FILE_NAMES_INFORMATION {
        to_bytes(&FileNamesInformation { file_name_length: full, ..Default::default() })
    } else {
        let [creation, access, write, change] = times(&e.meta);
        let (eof, alloc) = sizes(&e.meta, e.sparse);
        let dir = FileDirectoryInformation {
            creation_time: creation as i64,
            last_access_time: access as i64,
            last_write_time: write as i64,
            change_time: change as i64,
            end_of_file: eof as i64,
            allocation_size: alloc as i64,
            file_attributes: attributes(&e.meta, e.sparse),
            file_name_length: full,
            ..Default::default()
        };
        let id = id as i64;
        // EaSize holds a reparse point's tag (`WIN32_FIND_DATA.dwReserved0`, D833).
        let ea_size = e.meta.reparse_tag();
        match class {
            ic::FILE_DIRECTORY_INFORMATION => to_bytes(&dir),
            ic::FILE_FULL_DIRECTORY_INFORMATION => to_bytes(&FileFullDirInformation { dir, ea_size }),
            ic::FILE_ID_FULL_DIRECTORY_INFORMATION => {
                to_bytes(&FileIdFullDirInformation { dir, ea_size, file_id: id, ..Default::default() })
            }
            ic::FILE_BOTH_DIRECTORY_INFORMATION => {
                to_bytes(&FileBothDirInformation { dir, ea_size, ..Default::default() })
            }
            ic::FILE_ID_BOTH_DIRECTORY_INFORMATION => {
                to_bytes(&FileIdBothDirInformation { dir, ea_size, file_id: id, ..Default::default() })
            }
            _ => unreachable!("dir_name_offset admitted it"),
        }
    };
    v.extend_from_slice(name);
    v
}

/// `NtQueryDirectoryFile`. The first call (or a restart) takes the
/// expression and a sorted snapshot of the directory, `.` and `..` first;
/// each call returns as many entries as fit. Returns the status and the
/// bytes for the guest's buffer.
#[allow(clippy::too_many_arguments)]
pub(crate) fn query_directory(
    b: &mut NtLayer,
    h: Handle,
    class: u32,
    length: u32,
    single: bool,
    pattern: Option<&[u16]>,
    restart: bool,
) -> Result<(NtStatus, Vec<u8>), NtStatus> {
    let header = dir_name_offset(class)?;
    let (f, granted) = file_of(b, h)?;
    if !f.is_dir {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if granted.0 & acc::FILE_LIST_DIRECTORY == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    if (length as usize) < header {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    let mut scan = f.scan.lock().unwrap_or_else(|p| p.into_inner());
    if scan.is_none() || restart {
        let star = [b'*' as u16];
        let expr = pattern.unwrap_or(&star);
        let me = Stat::from(&f.file.metadata().map_err(|e| io_status(&e))?);
        let mut entries = vec![
            DirEntry { name: ".".into(), meta: me, sparse: false },
            DirEntry { name: "..".into(), meta: me, sparse: false },
        ];
        let mut listed = Vfs::list(&f.file)?;
        let path = f.path.lock().unwrap_or_else(|p| p.into_inner()).clone();
        // Under a System32 or SysWOW64 overlay, the prefix's own files there
        // too (D859, D1140).
        b.vfs.add_prefix_entries(&path, &mut listed)?;
        entries.extend(listed);
        // A vendor's driver DLLs that this host's cards do not have (D848).
        let hidden = b.vfs.hidden_in(&path).to_vec();
        entries.retain(|e| !hidden.iter().any(|h| h.eq_ignore_ascii_case(&e.name)));
        entries.retain(|e| {
            let n: Vec<u16> = e.name.encode_utf16().collect();
            rtl::wildcard::matches(expr, &n, true)
        });
        *scan = Some(DirScan { entries, next: 0 });
    }
    let s = scan.as_mut().expect("set above");
    if s.next >= s.entries.len() {
        return Err(if s.next == 0 { NtStatus::NO_SUCH_FILE } else { NtStatus::NO_MORE_FILES });
    }
    // The classes that give an id: where its file is (D1120).
    let dir = matches!(class, ic::FILE_ID_FULL_DIRECTORY_INFORMATION | ic::FILE_ID_BOTH_DIRECTORY_INFORMATION)
        .then(|| Arc::new(f.nt_path()));
    let mut out: Vec<u8> = Vec::new();
    let mut prev: Option<usize> = None;
    let mut status = NtStatus::SUCCESS;
    while s.next < s.entries.len() {
        let e = &s.entries[s.next];
        if let Some(dir) = dir.as_ref().filter(|_| e.name != "." && e.name != "..") {
            b.ids.lock().unwrap_or_else(|p| p.into_inner()).seen(&e.meta, dir, Some(&e.name));
        }
        let name = utf16_bytes(&e.name);
        let start = out.len().next_multiple_of(8);
        let room = (length as usize).saturating_sub(start + header);
        if name.len() > room {
            if prev.is_some() {
                break;
            }
            // Not even one whole entry fits: as much as does, and the scan
            // moves on.
            let id = file_id(&b.ids, &e.meta);
            out = dir_entry(class, e, id, &name[..room & !1], name.len() as u32);
            s.next += 1;
            status = NtStatus::BUFFER_OVERFLOW;
            break;
        }
        let id = file_id(&b.ids, &e.meta);
        let bytes = dir_entry(class, e, id, &name, name.len() as u32);
        out.resize(start, 0);
        if let Some(p) = prev {
            put(&mut out, p + NEXT_ENTRY_OFFSET, &((start - p) as u32).to_le_bytes());
        }
        out.extend_from_slice(&bytes);
        prev = Some(start);
        s.next += 1;
        if single {
            break;
        }
    }
    Ok((status, out))
}

/// `NtQueryAttributesFile`'s host lookup of a path, to run without the
/// NT-layer lock: the namespace it reads is shared and fixed once the
/// guest runs ([`Vfs`]'s roots, hidden names; the name cache has its own
/// lock).
#[derive(Debug)]
pub struct StatOp {
    vfs: Arc<Vfs>,
    path: NtPath,
    info: u64,
    full: bool,
    /// The share catalog's delete events before the lookup (D872).
    seen: u64,
}

/// A path's host metadata, for [`finish_attributes`] under the lock.
#[derive(Debug)]
pub struct Statted {
    m: Stat,
    sparse: bool,
    info: u64,
    full: bool,
    path: NtPath,
    seen: u64,
}

impl StatOp {
    pub(crate) fn run(self) -> crate::Unblocked {
        let StatOp { vfs, path, info, full, seen } = self;
        match vfs.stat_sparse(&path) {
            Ok((m, sparse)) => {
                crate::Unblocked::Finish(crate::Finish::Stat(Statted { m, sparse, info, full, path, seen }))
            }
            Err(s) => crate::Unblocked::Reply(NtReply::Status(s)),
        }
    }
}

/// The lookup `NtQueryAttributesFile` makes for a path.
pub(crate) fn path_attributes(b: &NtLayer, path: NtPath, info: u64, full: bool) -> Result<StatOp, NtStatus> {
    match path {
        NtPath::NullDevice
        | NtPath::NamedPipeRoot
        | NtPath::CngDevice
        | NtPath::Console(_)
        | NtPath::HidDevice(_)
        | NtPath::TpmDevice => Err(NtStatus::INVALID_DEVICE_REQUEST),
        NtPath::File { .. } => {
            // A catalog made after this sees its events from 0 (D872).
            let seen = b.share.as_ref().map_or(0, |c| c.events());
            Ok(StatOp { vfs: b.vfs.clone(), path, info, full, seen })
        }
    }
}

/// The metadata `NtQueryAttributesFile` reports, under the NT-layer lock
/// again, after the host lookup.
pub(crate) fn finish_attributes(b: &mut NtLayer, s: Statted) -> Result<NtReply, NtStatus> {
    let Statted { mut m, mut sparse, info, full, path, seen } = s;
    // A file whose delete is pending is not found by name: `STATUS_DELETE_PENDING`
    // (D292, D295). Without a catalog there is nothing to say.
    if let Ok(cat) = b.catalog() {
        let checked = match cat.check_name_since((m.dev(), m.ino()), seen) {
            Some(checked) => checked,
            // A delete of this process was set, cleared or carried out
            // since the lookup began: the lookup again, under the lock, as
            // before D867 (D872).
            None => {
                (m, sparse) = b.vfs.stat_sparse(&path)?;
                cat.check_name((m.dev(), m.ino()))
            }
        };
        match checked {
            Ok(()) => {}
            Err(crate::share::Refused::Gone) => return Err(NtStatus::OBJECT_NAME_NOT_FOUND),
            Err(crate::share::Refused::Status(s)) => return Err(s),
        }
    }
    let data = if full { to_bytes(&network_open(&m, sparse)) } else { to_bytes(&basic(&m, sparse)) };
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![nt_abi::Output::new(info, data)] })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filetimes() {
        assert_eq!(filetime(0, 0), 116_444_736_000_000_000);
        assert_eq!(filetime(-11_644_473_600, 0), 0);
        assert_eq!(filetime(-20_000_000_000, 0), 0, "before 1601");
        assert_eq!(filetime(1, 500), 116_444_736_010_000_005);
        let t = unix_time(filetime(1_700_000_000, 123_400));
        assert_eq!(t.duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(), 1_700_000_000_000_123_400);
    }

    #[test]
    fn names_are_cut_with_buffer_overflow() {
        let (s, v) = with_name(&FileNameInformation { file_name_length: 6 }, b"a\0b\0c\0", 8);
        assert_eq!(s, NtStatus::BUFFER_OVERFLOW);
        assert_eq!(v, [6, 0, 0, 0, b'a', 0, b'b', 0]);
        let (s, v) = with_name(&FileNameInformation { file_name_length: 2 }, b"a\0", 100);
        assert_eq!((s, v.len()), (NtStatus::SUCCESS, 6));
    }
}
