//! Mailslots (D1301): `NtCreateMailslotFile`, the clients `NtCreateFile` opens
//! by `\??\MAILSLOT\<name>`, their reads and writes and the two information
//! classes.
//!
//! A mailslot is a datagram socket bound in the named pipes' directory (D284),
//! `m-<key>.s` for the key of its name, and a client is one connected to it:
//! each message is one datagram, which the host keeps until it is read, also
//! after its writer went. Beside it `m-<key>` holds what the ends share
//! ([`Shared`]) and the lock byte of the mailslot that is there; a program that
//! died leaves both files, without the lock.
//!
//! - The host bounds how many messages wait and how long they are, and so does
//!   [`SIZES`]: a write there is no room for fails (`limit mailslot-queue`).
//! - A child inherits an end by its descriptors. The lock belongs to the
//!   descriptor's open file, which they share, so the mailslot is there until
//!   the last of them closed it.

use std::fs::File;
use std::io::ErrorKind;
use std::mem::{offset_of, size_of};
use std::os::fd::AsFd;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use guest_mem::to_bytes;
use nt_abi::base::CreateMailslot;
use nt_abi::{CreateFile, NtReply};
use nt_types::abi::{FileMailslotQueryInformation, Plain};
use nt_types::file::{access as acc, created, mailslot as ms, options as opt};
use nt_types::{Handle, NtStatus};
use sys::shm::SharedMap;
use sys::socket::Kind;

use crate::files::ReadResult;
use crate::handles::{Entry, FileObject};
use crate::named::{host, key, starts_with_fold};
use crate::vfs::NtPath;
use crate::{Access, NtLayer, Object};

/// The longest name, as a pipe's (D284).
const MAX_NAME: usize = crate::named::MAX_NAME;
/// The byte a mailslot that is there locks.
const LOCK: u64 = 1 << 20;
/// `ReadTimeout` of a read that waits without bound: what a NULL one stands for
/// (inferred). The longest negative time is one too.
const FOREVER: i64 = -1;

/// How many messages may wait.
const SIZES: usize = 4096;
/// `Shared::ready` of a file whose mutex is one.
const READY: u32 = 1;

/// What a mailslot's file holds. The mutex is held while a message goes in or
/// comes out, so that what is counted is what the host has.
#[repr(C, align(8))]
struct Shared {
    mutex: [u8; sys::shm::MUTEX_SIZE],
    ready: u32,
    /// `MaximumMessageSize`, 0 for any.
    max_message: u32,
    quota: u32,
    /// The messages not read yet, and where the first one's size is.
    waiting: u32,
    first: u32,
    /// `ReadTimeout`, as it was given.
    timeout: i64,
    sizes: [u32; SIZES],
}

/// A mailslot's end.
#[derive(Debug)]
pub(crate) struct Mailslot {
    /// `\` and its name, as `FileNameInformation` tells it.
    pub(crate) name: Vec<u16>,
    shared: SharedMap,
    /// Is it the end that reads?
    server: bool,
    /// The file of [`Shared`], which a server's end has locked; `None` once
    /// that is closed.
    file: Mutex<Option<File>>,
}

/// [`Shared`], locked.
struct Held<'a>(&'a Mailslot);

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.shared.mutex_unlock(offset_of!(Shared, mutex));
    }
}

impl Held<'_> {
    fn size(&self, n: u32) -> &AtomicU32 {
        let at = self.0.first().load(Ordering::Relaxed).wrapping_add(n) as usize % SIZES;
        self.0.shared.u32_at(offset_of!(Shared, sizes) + at * size_of::<u32>())
    }

    fn waiting(&self) -> u32 {
        self.0.waiting().load(Ordering::Relaxed).min(SIZES as u32)
    }

    /// A message of `n` bytes went in.
    fn push(&self, n: usize) {
        let waiting = self.waiting();
        self.size(waiting).store(n as u32, Ordering::Relaxed);
        self.0.waiting().store(waiting + 1, Ordering::Relaxed);
    }

    /// The first message came out.
    fn pop(&self) {
        self.0.first().fetch_add(1, Ordering::Relaxed);
        self.0.waiting().store(self.waiting().saturating_sub(1), Ordering::Relaxed);
    }
}

impl Mailslot {
    fn waiting(&self) -> &AtomicU32 {
        self.shared.u32_at(offset_of!(Shared, waiting))
    }

    fn first(&self) -> &AtomicU32 {
        self.shared.u32_at(offset_of!(Shared, first))
    }

    fn max_message(&self) -> &AtomicU32 {
        self.shared.u32_at(offset_of!(Shared, max_message))
    }

    fn quota(&self) -> &AtomicU32 {
        self.shared.u32_at(offset_of!(Shared, quota))
    }

    fn timeout(&self) -> &AtomicU64 {
        self.shared.u64_at(offset_of!(Shared, timeout))
    }

    fn held(&self) -> Result<Held<'_>, NtStatus> {
        let mutex = offset_of!(Shared, mutex);
        if self.shared.mutex_lock(mutex).map_err(|e| host(&e))? {
            // Whoever died with it may have left a message uncounted, or one
            // counted that is gone: the count is right again once the
            // mailslot was empty.
            self.shared.mutex_consistent(mutex).map_err(|e| host(&e))?;
        }
        Ok(Held(self))
    }

    /// The two files' names.
    fn files(&self) -> Result<(String, String), NtStatus> {
        files_of(&self.name[1..])
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The name in `\Device\Mailslot\<name>` or `\??\MAILSLOT\<name>`: `None` if it
/// is not one of the mailslot file system's.
pub(crate) fn absolute_name(name: &[u16]) -> Option<&[u16]> {
    [r"\Device\Mailslot\", r"\??\mailslot\", r"\DosDevices\mailslot\", r"\GLOBAL??\mailslot\"]
        .iter()
        .find(|p| starts_with_fold(name, p))
        .map(|p| &name[p.len()..])
}

/// The names of a mailslot's two files.
fn files_of(name: &[u16]) -> Result<(String, String), NtStatus> {
    if name.is_empty() || name.len() > MAX_NAME || name.contains(&0) {
        return Err(NtStatus::OBJECT_NAME_INVALID);
    }
    let file = format!("m-{}", key(name));
    let socket = format!("{file}.s");
    Ok((file, socket))
}

/// The rules of `ReadTimeout`, a time relative to the read: it is no absolute
/// one (inferred).
fn valid_timeout(t: i64) -> Result<i64, NtStatus> {
    if t > 0 { Err(NtStatus::INVALID_PARAMETER) } else { Ok(t) }
}

/// Put an end's file object in the handle table.
fn insert(
    b: &mut NtLayer,
    socket: std::os::fd::OwnedFd,
    end: Mailslot,
    (options, access, share_access, attributes): (u32, u32, u32, u32),
) -> Result<Handle, NtStatus> {
    let sync = opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT;
    let kept = options & (sync | opt::FILE_WRITE_THROUGH);
    let mut object = FileObject::new(File::from(socket), NtPath::NamedPipeRoot, false, kept, None);
    object.opened_access = access;
    object.share_access = share_access;
    if options & sync == 0 {
        object.signal = Some(b.file_signal()?);
    }
    object.mailslot = Some(end);
    b.handles.insert_entry(Entry {
        object: Object::File(Arc::new(object)),
        access: Access(access),
        inherit: attributes & nt_types::file::OBJ_INHERIT != 0,
        protect: false,
    })
}

/// `NtCreateMailslotFile`.
pub(super) fn create(b: &mut NtLayer, m: &CreateMailslot) -> Result<NtReply, NtStatus> {
    use sys::fs::flags::{O_CREAT, O_RDWR};
    let sync = m.options & (opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT);
    let mut access = acc::map_generic(m.access);
    if access & acc::MAXIMUM_ALLOWED != 0 {
        access = (access & !acc::MAXIMUM_ALLOWED) | acc::FILE_ALL_ACCESS;
    }
    if m.options & !ms::VALID_OPTIONS != 0
        || sync == opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT
        || sync != 0 && access & acc::SYNCHRONIZE == 0
    {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    super::check_attributes(m.object.attributes)?;
    let timeout = valid_timeout(m.read_timeout.unwrap_or(FOREVER))?;
    let name = m.object.name.as_deref().unwrap_or_default();
    let name = match absolute_name(name) {
        Some(n) if m.object.root == Handle::NULL => n,
        _ => return Err(NtStatus::OBJECT_NAME_INVALID),
    };
    let (file_name, socket_name) = files_of(name)?;
    if !b.handles.has_room() {
        return Err(NtStatus::INSUFFICIENT_RESOURCES);
    }
    let root = b.vfs.pipe_root().ok_or(NtStatus::ACCESS_DENIED)?;
    let failed = |e: std::io::Error| host(&e);
    let file = File::from(sys::fs::open_at(root, file_name.as_bytes(), O_RDWR | O_CREAT, 0o600).map_err(failed)?);
    if !sys::shm::ofd_lock(file.as_fd(), LOCK, true).map_err(failed)? {
        return Err(NtStatus::OBJECT_NAME_COLLISION);
    }
    file.set_len(size_of::<Shared>() as u64).map_err(failed)?;
    let shared = SharedMap::map(file.as_fd(), size_of::<Shared>()).map_err(failed)?;
    // Once for the file: a client of the mailslot before may still use it.
    let ready = shared.u32_at(offset_of!(Shared, ready));
    if ready.load(Ordering::SeqCst) != READY {
        shared.mutex_init(offset_of!(Shared, mutex)).map_err(failed)?;
        ready.store(READY, Ordering::SeqCst);
    }
    // The socket of a program that died.
    let _ = sys::fs::unlink_in(root, socket_name.as_bytes(), false);
    let socket = sys::socket::listen_at(root, &socket_name, Kind::Datagram).map_err(failed)?;
    let end = Mailslot {
        name: [u16::from(b'\\')].iter().chain(name).copied().collect(),
        shared,
        server: true,
        file: Mutex::new(Some(file)),
    };
    {
        let _held = end.held()?;
        end.max_message().store(m.max_message, Ordering::SeqCst);
        end.quota().store(m.quota, Ordering::SeqCst);
        end.timeout().store(timeout as u64, Ordering::SeqCst);
        end.waiting().store(0, Ordering::SeqCst);
        end.first().store(0, Ordering::SeqCst);
    }
    let share = nt_types::file::share::VALID;
    let handle = insert(b, socket, end, (m.options, access, share, m.object.attributes))?;
    let (handle_out, io_status) = (m.handle_out, m.io_status);
    Ok(NtReply::Created { handle, handle_out, io_status, information: created::FILE_CREATED })
}

/// The client end of the mailslot `name`, for `NtCreateFile`: any disposition
/// opens the one that is there, as a pipe's (inferred).
pub(crate) fn open(b: &mut NtLayer, cf: &CreateFile, name: &[u16], access: u32) -> Result<NtReply, NtStatus> {
    use sys::fs::flags::O_RDWR;
    let (file_name, socket_name) = files_of(name)?;
    if cf.options & opt::FILE_DIRECTORY_FILE != 0 {
        return Err(NtStatus::NOT_A_DIRECTORY);
    }
    let none = |_| NtStatus::OBJECT_NAME_NOT_FOUND;
    let root = b.vfs.pipe_root().ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
    let file = File::from(sys::fs::open_at(root, file_name.as_bytes(), O_RDWR, 0).map_err(none)?);
    let socket = sys::socket::connect_at(root, &socket_name, Kind::Datagram).map_err(none)?;
    let shared = SharedMap::map(file.as_fd(), size_of::<Shared>()).map_err(|e| host(&e))?;
    let name = [u16::from(b'\\')].iter().chain(name).copied().collect();
    let end = Mailslot { name, shared, server: false, file: Mutex::new(Some(file)) };
    let handle = insert(b, socket, end, (cf.options, access, cf.share_access, cf.object.attributes))?;
    let (handle_out, io_status) = (cf.handle_out, cf.io_status);
    Ok(NtReply::Created { handle, handle_out, io_status, information: created::FILE_OPENED })
}

/// The last handle of `f` in this process went: a mailslot is no longer there,
/// unless another process inherited it.
pub(crate) fn closing(b: &NtLayer, f: &FileObject) {
    use sys::fs::flags::O_RDWR;
    let Some(m) = f.mailslot.as_ref().filter(|m| m.server) else { return };
    // With this descriptor goes the lock, if no other process has one.
    let Some(file) = lock(&m.file).take() else { return };
    drop(file);
    let (Some(root), Ok((file_name, socket_name))) = (b.vfs.pipe_root(), m.files()) else { return };
    let Ok(file) = sys::fs::open_at(root, file_name.as_bytes(), O_RDWR, 0) else { return };
    if sys::shm::ofd_lock(file.as_fd(), LOCK, true).unwrap_or(false) {
        sys::socket::shutdown_both(&f.file);
        let _ = sys::fs::unlink_in(root, socket_name.as_bytes(), false);
        // The new lock goes last: the next mailslot of the name makes a new
        // socket.
        drop(file);
    }
}

/// An end's descriptors and its name, with whether it reads, for a child.
pub(crate) fn export(m: &Mailslot) -> Option<(File, Vec<u16>, bool)> {
    let file = lock(&m.file).as_ref()?.try_clone().ok()?;
    Some((file, m.name.clone(), m.server))
}

/// The end [`export`] gave.
pub(crate) fn import(file: File, name: Vec<u16>, server: bool) -> Option<Mailslot> {
    files_of(name.strip_prefix(&[u16::from(b'\\')])?).ok()?;
    let shared = SharedMap::map(file.as_fd(), size_of::<Shared>()).ok()?;
    Some(Mailslot { name, shared, server, file: Mutex::new(Some(file)) })
}

/// What fails before a read or write begins: a mailslot is only read and a
/// client only writes (Learn, "About Mailslots"; the status is inferred).
pub(crate) fn fails_at_once(f: &FileObject, is_write: bool) -> Option<NtStatus> {
    (f.mailslot.as_ref()?.server == is_write).then_some(NtStatus::INVALID_PARAMETER)
}

/// How long a read waits for a message: `None` without bound, or no mailslot.
pub(crate) fn bound(f: &FileObject) -> Option<Duration> {
    let m = f.mailslot.as_ref().filter(|m| m.server)?;
    match m.timeout().load(Ordering::SeqCst) as i64 {
        FOREVER | i64::MIN => None,
        t => Some(Duration::from_nanos(t.unsigned_abs().saturating_mul(100))),
    }
}

/// Would a read end now?
pub(crate) fn ready(f: &FileObject) -> bool {
    bound(f) == Some(Duration::ZERO) || sys::socket::readable(&f.file, Some(0)).unwrap_or(false)
}

/// The next message, or `None` when the read has to wait for one. One longer
/// than the buffer stays (Learn, `ReadFile`).
pub(crate) fn read_now(f: &FileObject, length: usize) -> Option<Result<Vec<u8>, NtStatus>> {
    let m = f.mailslot.as_ref().filter(|m| m.server)?;
    let held = match m.held() {
        Ok(h) => h,
        Err(s) => return Some(Err(s)),
    };
    let next = match sys::socket::record_len(&f.file, false) {
        // The last handle went.
        Ok(None) => return Some(Err(NtStatus::CANCELLED)),
        Ok(Some(n)) if n > length => return Some(Err(NtStatus::BUFFER_TOO_SMALL)),
        Ok(Some(n)) => sys::socket::recv_record(&f.file, n, false),
        Err(e) => Err(e),
    };
    match next {
        Ok(data) => {
            held.pop();
            Some(Ok(data.unwrap_or_default()))
        }
        Err(e) if e.kind() == ErrorKind::WouldBlock => {
            m.waiting().store(0, Ordering::Relaxed);
            (bound(f) == Some(Duration::ZERO)).then_some(Err(NtStatus::IO_TIMEOUT))
        }
        Err(e) => Some(Err(host(&e))),
    }
}

/// A read on the blocking executor.
pub(crate) fn read(f: &FileObject, length: usize) -> Result<ReadResult, NtStatus> {
    let end = bound(f).map(|d| Instant::now() + d);
    loop {
        if let Some(r) = read_now(f, length) {
            return r.map(ReadResult::Data);
        }
        let left = end.map(|e| e.saturating_duration_since(Instant::now()));
        if left == Some(Duration::ZERO) {
            return Err(NtStatus::IO_TIMEOUT);
        }
        let ms = left.map(|d| d.as_micros().div_ceil(1000).min(u32::MAX.into()) as u32);
        let _ = sys::socket::readable(&f.file, ms);
    }
}

/// Write one message; never waits.
pub(crate) fn write(f: &FileObject, data: &[u8]) -> Result<usize, NtStatus> {
    let m = f.mailslot.as_ref().expect("a mailslot's end");
    let max = m.max_message().load(Ordering::SeqCst) as usize;
    if max != 0 && data.len() > max {
        // Inferred.
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let held = m.held()?;
    // The host says first whether the mailslot is still there.
    let room = held.waiting() < SIZES as u32;
    let sent = if room { sys::socket::send_parts(&f.file, &[data], false) } else { Err(ErrorKind::WouldBlock.into()) };
    let sent = sent.map_err(|e| match e.kind() {
        // The mailslot is closed (inferred status).
        ErrorKind::ConnectionRefused | ErrorKind::ConnectionReset | ErrorKind::BrokenPipe | ErrorKind::NotConnected => {
            NtStatus::FILE_CLOSED
        }
        _ => NtStatus::INSUFFICIENT_RESOURCES,
    })?;
    held.push(sent);
    Ok(sent)
}

/// The mailslot's end behind `h`, for the information classes.
fn end_of(b: &NtLayer, h: Handle) -> Result<Arc<FileObject>, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    match &b.handles.get(h)?.object {
        Object::File(f) if f.mailslot.is_some() => Ok(f.clone()),
        Object::File(_)
        | Object::StdStream(_)
        | Object::NullDevice(_)
        | Object::NamedPipeRoot(_)
        | Object::CngDevice(_) => Err(NtStatus::INVALID_PARAMETER),
        _ => Err(NtStatus::OBJECT_TYPE_MISMATCH),
    }
}

/// `FileMailslotQueryInformation`, which tells a client the same as the
/// mailslot's own handle: that a client's succeeds is known only from Wine,
/// for Windows 8 and later, and what it says is inferred.
pub(crate) fn query(b: &NtLayer, h: Handle, length: u32, buffer: u64) -> Result<Vec<u8>, NtStatus> {
    if (length as usize) < FileMailslotQueryInformation::SIZE {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !buffer.is_multiple_of(4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let f = end_of(b, h)?;
    let m = f.mailslot.as_ref().ok_or(NtStatus::INVALID_PARAMETER)?;
    let held = m.held()?;
    let messages_available = held.waiting();
    Ok(to_bytes(&FileMailslotQueryInformation {
        maximum_message_size: m.max_message().load(Ordering::SeqCst),
        mailslot_quota: m.quota().load(Ordering::SeqCst),
        next_message_size: match messages_available {
            0 => ms::NO_MESSAGE,
            _ => held.size(0).load(Ordering::Relaxed),
        },
        messages_available,
        read_timeout: m.timeout().load(Ordering::SeqCst) as i64,
    }))
}

/// `FileMailslotSetInformation`: `data` is the time its member points at. A
/// client's handle is an invalid parameter (inferred).
pub(crate) fn set(b: &NtLayer, h: Handle, data: &[u8]) -> Result<(), NtStatus> {
    let f = end_of(b, h)?;
    let m = f.mailslot.as_ref().filter(|m| m.server).ok_or(NtStatus::INVALID_PARAMETER)?;
    let timeout = valid_timeout(i64::read_from(data).ok_or(NtStatus::INFO_LENGTH_MISMATCH)?)?;
    m.timeout().store(timeout as u64, Ordering::SeqCst);
    Ok(())
}
