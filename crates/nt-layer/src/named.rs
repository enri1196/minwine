//! Named pipes (M9 Task 15 step 2, D284).
//!
//! A named pipe instance is a listening `AF_UNIX` socket in the pipe's
//! directory under `<prefix>/named-pipes/` (one directory per name, keyed by
//! a hash of the upcased name), and a connected instance is the socket pair
//! `accept` makes: a stream for a byte-type pipe, `SOCK_SEQPACKET` for a
//! message-type pipe. The directory's `lock` file holds the pipe's settings,
//! one record per instance slot, and one open-file-description lock byte
//! per slot, held by the instance for its lifetime (a crash releases it).
//!
//! A server end's descriptor number stays fixed; the description behind it
//! is the listener, the connection, or an unconnected socket after
//! `DisconnectNamedPipe` (`sys::socket::replace`). Everything here that
//! runs under the NT-layer lock is nonblocking; waiting for a client, for
//! data or for an instance runs on the blocking executor or the reactor
//! (D95, D257).

use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nt_abi::{CreateFile, CreateNamedPipe, NtReply};
use nt_types::file::{access as acc, created, disposition as d, pipe};
use nt_types::{Handle, NtStatus};

use crate::handles::{Entry, FileObject, PipeState};
use crate::{Access, NtLayer, Object};
use sys::socket::Kind;

/// Instance slots per pipe: `PIPE_UNLIMITED_INSTANCES`.
pub const SLOTS: u32 = 255;
/// The longest pipe name, in UTF-16 units (default, D284).
pub const MAX_NAME: usize = 256;

const MAGIC: u32 = 0x5050_574D;
const VERSION: u32 = 1;
/// Settings at offset 0; slot records after them.
const RECORDS: u64 = 64;
const RECORD: u64 = 32;
/// Lock bytes, far past the data.
const LOCK_SLOTS: u64 = 1 << 20;
const LOCK_CREATE: u64 = LOCK_SLOTS + 4096;

/// A slot record's state.
const FREE: u32 = 0;
const LISTENING: u32 = 1;
const CONNECTED: u32 = 2;
const DISCONNECTED: u32 = 3;

fn host(e: &std::io::Error) -> NtStatus {
    match e.raw_os_error() {
        Some(23 | 24) => NtStatus::TOO_MANY_OPENED_FILES,
        Some(13 | 1 | 30) => NtStatus::ACCESS_DENIED,
        Some(28) => NtStatus::DISK_FULL,
        _ => NtStatus::INSUFFICIENT_RESOURCES,
    }
}

/// The pipe-wide settings the first instance writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub message: bool,
    /// `FILE_PIPE_INBOUND`, `_OUTBOUND` or `_FULL_DUPLEX`.
    pub config: u32,
    /// As `NtCreateNamedPipeFile` got it (`0xFFFFFFFF` unlimited).
    pub max_instances: u32,
    /// `DefaultTimeout` (100 ns units, negative relative; 0 for none).
    pub default_timeout: i64,
}

impl Settings {
    fn limit(&self) -> u32 {
        if self.max_instances == pipe::UNLIMITED_INSTANCES { SLOTS } else { self.max_instances.min(SLOTS) }
    }

    fn kind(&self) -> Kind {
        if self.message { Kind::SeqPacket } else { Kind::Stream }
    }
}

/// One slot's record.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Record {
    state: u32,
    /// The generation of the slot's current or last listening period.
    listen: u32,
    /// The generation the server last disconnected.
    disconnected: u32,
    /// The instance's quotas, which its client reports (observed).
    inbound: u32,
    outbound: u32,
}

/// A pipe's directory and its `lock` file (one open file description of
/// it, for the records, the creation mutex and the liveness queries).
#[derive(Debug)]
pub struct PipeDir {
    dir: OwnedFd,
    file: File,
}

fn socket_name(slot: u32) -> String {
    format!("s{slot}")
}

impl PipeDir {
    fn open(root: BorrowedFd<'_>, key: &str, create: bool) -> std::io::Result<PipeDir> {
        use sys::fs::flags::*;
        if create {
            match sys::fs::mkdir_in(root, key.as_bytes(), 0o700) {
                Ok(()) => {}
                Err(e) if e.raw_os_error() == Some(sys::fs::EEXIST) => {}
                Err(e) => return Err(e),
            }
        }
        let dir = sys::fs::open_at(root, key.as_bytes(), O_PATH | O_DIRECTORY, 0)?;
        let flags = O_RDWR | if create { O_CREAT } else { 0 };
        let file = File::from(sys::fs::open_at(dir.as_fd(), b"lock", flags, 0o600)?);
        Ok(PipeDir { dir, file })
    }

    fn settings(&self) -> Option<Settings> {
        let mut b = [0u8; 32];
        self.file.read_exact_at(&mut b, 0).ok()?;
        let w = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().expect("4 bytes"));
        if w(0) != MAGIC || w(4) != VERSION {
            return None;
        }
        Some(Settings {
            message: w(8) != 0,
            config: w(12),
            max_instances: w(16),
            default_timeout: i64::from_le_bytes(b[24..32].try_into().expect("8 bytes")),
        })
    }

    fn write_settings(&self, s: &Settings) -> std::io::Result<()> {
        let mut b = [0u8; 32];
        for (i, v) in [MAGIC, VERSION, s.message as u32, s.config, s.max_instances].iter().enumerate() {
            b[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
        }
        b[24..32].copy_from_slice(&s.default_timeout.to_le_bytes());
        self.file.write_all_at(&b, 0)
    }

    fn record(&self, slot: u32) -> Record {
        let mut b = [0u8; 20];
        if self.file.read_exact_at(&mut b, RECORDS + RECORD * slot as u64).is_err() {
            return Record::default();
        }
        let w = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().expect("4 bytes"));
        Record { state: w(0), listen: w(4), disconnected: w(8), inbound: w(12), outbound: w(16) }
    }

    fn set_record(&self, slot: u32, r: Record) {
        let mut b = [0u8; 20];
        for (i, v) in [r.state, r.listen, r.disconnected, r.inbound, r.outbound].iter().enumerate() {
            b[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
        }
        let _ = self.file.write_all_at(&b, RECORDS + RECORD * slot as u64);
    }

    fn set_state(&self, slot: u32, state: u32) {
        let r = self.record(slot);
        self.set_record(slot, Record { state, ..r });
    }

    /// Does an instance hold `slot`?
    fn live(&self, slot: u32) -> bool {
        sys::shm::ofd_locked_elsewhere(self.file.as_fd(), LOCK_SLOTS + slot as u64).unwrap_or(false)
    }

    fn live_slots(&self) -> u32 {
        (0..SLOTS).filter(|&s| self.live(s)).count() as u32
    }

    fn any_listening(&self) -> bool {
        (0..SLOTS).any(|s| self.live(s) && self.record(s).state == LISTENING)
    }

    /// The creation mutex: a nonblocking lock retried for at most 1 s (it
    /// is held for a few system calls only, D284).
    fn lock_create(&self) -> Result<CreateGuard<'_>, NtStatus> {
        let start = Instant::now();
        loop {
            match sys::shm::ofd_lock(self.file.as_fd(), LOCK_CREATE, true) {
                Ok(true) => return Ok(CreateGuard(self)),
                Ok(false) if start.elapsed() < Duration::from_secs(1) => std::thread::sleep(Duration::from_micros(200)),
                Ok(false) => return Err(NtStatus::INSUFFICIENT_RESOURCES),
                Err(e) => return Err(host(&e)),
            }
        }
    }
}

struct CreateGuard<'a>(&'a PipeDir);

impl Drop for CreateGuard<'_> {
    fn drop(&mut self) {
        let _ = sys::shm::ofd_lock(self.0.file.as_fd(), LOCK_CREATE, false);
    }
}

/// A server end's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerState {
    Listening,
    Connected,
    Disconnected,
    /// Its last handle closed.
    Closed,
}

/// What only a server end has.
#[derive(Debug)]
pub struct Server {
    state: Mutex<(ServerState, u32)>,
    /// The description holding the slot's lock byte, until the instance
    /// ends (its last handle in this process, or its drop).
    slot_lock: Mutex<Option<OwnedFd>>,
}

/// The named part of a pipe end (D284).
#[derive(Debug)]
pub struct NamedEnd {
    pub message: bool,
    /// `PIPE_READMODE_MESSAGE`.
    pub read_message: AtomicBool,
    pub config: u32,
    /// The rest of a message a read took only part of.
    pub rest: Mutex<Option<Vec<u8>>>,
    /// `PIPE_NOWAIT`, kept for a server end's next connection.
    pub nowait: AtomicBool,
    /// The pipe's directory; `None` for a transferred client end.
    dir: Option<PipeDir>,
    slot: u32,
    /// A client: the listening generation it connected in.
    generation: u32,
    server: Option<Server>,
    /// Its last handle in this process closed.
    closed: AtomicBool,
}

impl Drop for NamedEnd {
    fn drop(&mut self) {
        if let Some(srv) = &self.server {
            self.release(srv);
        }
    }
}

impl NamedEnd {
    pub fn kind(&self) -> Kind {
        if self.message { Kind::SeqPacket } else { Kind::Stream }
    }

    pub fn is_server(&self) -> bool {
        self.server.is_some()
    }

    /// A client end for a transferred descriptor (D284: no directory, so a
    /// disconnect reads as a close).
    pub fn transferred(message: bool, read_message: bool, config: u32) -> NamedEnd {
        NamedEnd {
            message,
            read_message: AtomicBool::new(read_message),
            config,
            rest: Mutex::new(None),
            nowait: AtomicBool::new(false),
            dir: None,
            slot: 0,
            generation: 0,
            server: None,
            closed: AtomicBool::new(false),
        }
    }

    /// The instance ends: its socket file goes and its slot is free, while
    /// it still holds the slot (so the file is its own).
    fn release(&self, srv: &Server) {
        let Some(lock) = srv.slot_lock.lock().unwrap_or_else(|p| p.into_inner()).take() else { return };
        if let Some(dir) = &self.dir {
            let _ = sys::fs::unlink_in(dir.dir.as_fd(), socket_name(self.slot).as_bytes(), false);
            dir.set_state(self.slot, FREE);
        }
        drop(lock);
    }

    /// The server's state, after accepting a client that has arrived.
    pub fn settle(&self, f: &FileObject) -> Option<ServerState> {
        let srv = self.server.as_ref()?;
        let mut st = srv.state.lock().unwrap_or_else(|p| p.into_inner());
        if st.0 == ServerState::Listening
            && let Ok(Some(a)) = sys::socket::accept_one(&f.file)
        {
            let _ = sys::socket::prepare(&a, self.kind());
            if self.nowait.load(Ordering::Relaxed) {
                let _ = sys::pipe::set_nonblocking(&a, true);
            }
            if let Some(dir) = &self.dir {
                let _ = sys::fs::unlink_in(dir.dir.as_fd(), socket_name(self.slot).as_bytes(), false);
                dir.set_state(self.slot, CONNECTED);
            }
            if sys::socket::replace(f.file.as_fd(), a).is_ok() {
                st.0 = ServerState::Connected;
            }
        }
        Some(st.0)
    }

    /// The status of an end whose connection has ended: a client whose
    /// server disconnected it reads `STATUS_PIPE_DISCONNECTED`, any other
    /// end `STATUS_PIPE_BROKEN` (observed, D284).
    pub fn end_status(&self) -> NtStatus {
        if let Some(srv) = &self.server {
            return match srv.state.lock().unwrap_or_else(|p| p.into_inner()).0 {
                ServerState::Disconnected => NtStatus::PIPE_DISCONNECTED,
                _ => NtStatus::PIPE_BROKEN,
            };
        }
        match &self.dir {
            Some(dir) if self.generation != 0 && dir.record(self.slot).disconnected == self.generation => {
                NtStatus::PIPE_DISCONNECTED
            }
            _ => NtStatus::PIPE_BROKEN,
        }
    }

    /// Was this client disconnected by its server?
    fn disconnected_client(&self) -> bool {
        self.server.is_none() && self.end_status() == NtStatus::PIPE_DISCONNECTED
    }

    /// The instances alive (`CurrentInstances`).
    pub fn instances(&self) -> u32 {
        self.dir.as_ref().map_or(1, |d| d.live_slots().max(1))
    }

    /// `NamedPipeState` (observed values, D284).
    pub fn state(&self, f: &FileObject) -> Result<u32, NtStatus> {
        match self.settle(f) {
            Some(ServerState::Listening) => Ok(pipe::LISTENING_STATE),
            Some(ServerState::Disconnected) => Ok(pipe::DISCONNECTED_STATE),
            Some(ServerState::Closed) => Ok(pipe::CLOSING_STATE),
            Some(ServerState::Connected) | None => {
                if sys::pipe::peer_closed(&f.file).unwrap_or(false) {
                    if self.disconnected_client() {
                        return Err(NtStatus::PIPE_DISCONNECTED);
                    }
                    Ok(pipe::CLOSING_STATE)
                } else {
                    Ok(pipe::CONNECTED_STATE)
                }
            }
        }
    }

    /// The message bytes queued and held: (all, the first message's length).
    pub fn queued(&self, f: &FileObject) -> (u64, u64) {
        let rest = self.rest.lock().unwrap_or_else(|p| p.into_inner()).as_ref().map_or(0, |r| r.len() as u64);
        let queued = sys::socket::queued(&f.file).unwrap_or(0);
        let first = if rest > 0 {
            rest
        } else if self.message {
            sys::socket::record_len(&f.file, false).ok().flatten().unwrap_or(0) as u64
        } else {
            queued
        };
        (queued + rest, first)
    }

    pub(crate) fn mark_closed(&self) {
        self.closed.store(true, Ordering::Release);
    }
}

/// The 128-bit FNV-1a hash of a name's upcased UTF-16 units, in hex: the
/// pipe's directory (D284).
pub fn key(name: &[u16]) -> String {
    const OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013B;
    let mut h = OFFSET;
    for u in name.iter().map(|&u| rtl::case::upcase(u)) {
        for b in u.to_le_bytes() {
            h ^= b as u128;
            h = h.wrapping_mul(PRIME);
        }
    }
    format!("{h:032x}")
}

fn starts_with_fold(name: &[u16], prefix: &str) -> bool {
    name.len() >= prefix.len()
        && name.iter().zip(prefix.encode_utf16()).all(|(&a, b)| rtl::case::upcase(a) == rtl::case::upcase(b))
}

/// The pipe name in an absolute NT name: `\Device\NamedPipe\<name>`, or
/// `\??\pipe\<name>` (also `\DosDevices\`, `\GLOBAL??\`). `None` if the
/// name is not under the pipe file system; `Some(empty)` for its root.
pub fn absolute_pipe_name(name: &[u16]) -> Option<&[u16]> {
    for p in [r"\Device\NamedPipe\", r"\??\pipe\", r"\DosDevices\pipe\", r"\GLOBAL??\pipe\"] {
        if starts_with_fold(name, p) {
            return Some(&name[p.len()..]);
        }
    }
    None
}

fn check_name(name: &[u16]) -> Result<(), NtStatus> {
    if name.is_empty() || name.len() > MAX_NAME || name.contains(&0) {
        return Err(NtStatus::OBJECT_NAME_INVALID);
    }
    Ok(())
}

fn root(b: &NtLayer) -> Result<BorrowedFd<'_>, NtStatus> {
    b.vfs.pipe_root().ok_or(NtStatus::ACCESS_DENIED)
}

/// `NtCreateNamedPipeFile` with a name (D284): a new instance's server end.
/// The arguments passed `pipes::create`'s checks.
pub(crate) fn create(b: &mut NtLayer, cp: &CreateNamedPipe, name: &[u16], access: u32) -> Result<NtReply, NtStatus> {
    check_name(name)?;
    let reads = access & acc::FILE_READ_DATA != 0;
    let writes = access & (acc::FILE_WRITE_DATA | acc::FILE_APPEND_DATA) != 0;
    let config = match (reads, writes) {
        (true, true) => pipe::FULL_DUPLEX,
        (true, false) => pipe::INBOUND,
        (false, true) => pipe::OUTBOUND,
        (false, false) => return Err(NtStatus::INVALID_PARAMETER),
    };
    let asked = Settings {
        message: cp.pipe_type == pipe::MESSAGE_TYPE,
        config,
        max_instances: cp.max_instances,
        default_timeout: cp.default_timeout.unwrap_or(0),
    };
    let key = key(name);
    let root = root(b)?;
    let dir = match PipeDir::open(root, &key, cp.disposition != d::FILE_OPEN) {
        Ok(dir) => dir,
        Err(e) if e.raw_os_error() == Some(sys::fs::ENOENT) => return Err(NtStatus::OBJECT_NAME_NOT_FOUND),
        Err(e) => return Err(host(&e)),
    };
    let guard = dir.lock_create()?;
    let live = dir.live_slots();
    let (settings, information) = if live == 0 {
        if cp.disposition == d::FILE_OPEN {
            return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
        }
        dir.write_settings(&asked).map_err(|e| host(&e))?;
        (asked, created::FILE_CREATED)
    } else {
        // FILE_FLAG_FIRST_PIPE_INSTANCE (observed: access denied).
        if cp.disposition == d::FILE_CREATE {
            return Err(NtStatus::ACCESS_DENIED);
        }
        let s = dir.settings().ok_or(NtStatus::ACCESS_DENIED)?;
        if s.config != config {
            return Err(NtStatus::ACCESS_DENIED);
        }
        if live >= s.limit() {
            return Err(NtStatus::INSTANCE_NOT_AVAILABLE);
        }
        (s, created::FILE_OPENED)
    };
    let slot_lock = sys::shm::reopen(dir.file.as_fd()).map_err(|e| host(&e))?;
    let slot = (0..SLOTS)
        .find(|&s| sys::shm::ofd_lock(slot_lock.as_fd(), LOCK_SLOTS + s as u64, true).unwrap_or(false))
        .ok_or(NtStatus::INSTANCE_NOT_AVAILABLE)?;
    let sname = socket_name(slot);
    // A stale socket of a dead instance (its lock went with it).
    let _ = sys::fs::unlink_in(dir.dir.as_fd(), sname.as_bytes(), false);
    let listener = sys::socket::listen_at(dir.dir.as_fd(), &sname, settings.kind()).map_err(|e| host(&e))?;
    let r = dir.record(slot);
    let generation = r.listen.wrapping_add(1).max(1);
    dir.set_record(
        slot,
        Record {
            state: LISTENING,
            listen: generation,
            disconnected: r.disconnected,
            inbound: cp.inbound_quota,
            outbound: cp.outbound_quota,
        },
    );
    drop(guard);
    let nowait = cp.completion_mode == pipe::COMPLETE_OPERATION;
    let named = NamedEnd {
        message: settings.message,
        read_message: AtomicBool::new(cp.read_mode == pipe::MESSAGE_MODE),
        config,
        rest: Mutex::new(None),
        nowait: AtomicBool::new(nowait),
        dir: Some(dir),
        slot,
        generation,
        server: Some(Server {
            state: Mutex::new((ServerState::Listening, generation)),
            slot_lock: Mutex::new(Some(slot_lock)),
        }),
        closed: AtomicBool::new(false),
    };
    let state = PipeState {
        server: true,
        server_reads: config != pipe::OUTBOUND,
        inbound_quota: cp.inbound_quota,
        outbound_quota: cp.outbound_quota,
        max_instances: settings.max_instances,
        client: Mutex::new(None),
        instance: crate::handles::next_pipe_instance(),
        named: Some(named),
    };
    let object = crate::pipes::new_end(b, File::from(listener), cp.options, access, cp.share_access, state)?;
    let entry = Entry {
        object: Object::File(Arc::new(object)),
        access: Access(access),
        inherit: cp.object.attributes & nt_types::file::OBJ_INHERIT != 0,
        protect: false,
    };
    let handle = b.handles.insert_entry(entry)?;
    Ok(NtReply::Created { handle, handle_out: cp.handle_out, io_status: cp.io_status, information })
}

/// A client open of a named pipe (D284): a connection to a listening
/// instance, at once.
pub(crate) fn open_client(b: &mut NtLayer, cf: &CreateFile, name: &[u16], access: u32) -> Result<NtReply, NtStatus> {
    check_name(name)?;
    if cf.options & nt_types::file::options::FILE_DIRECTORY_FILE != 0 {
        return Err(NtStatus::NOT_A_DIRECTORY);
    }
    if !matches!(
        cf.disposition,
        d::FILE_OPEN | d::FILE_OPEN_IF | d::FILE_CREATE | d::FILE_OVERWRITE_IF | d::FILE_SUPERSEDE | d::FILE_OVERWRITE
    ) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    // A connection cannot be taken back: the handle's room first.
    if !b.handles.has_room() {
        return Err(NtStatus::INSUFFICIENT_RESOURCES);
    }
    let root = root(b).map_err(|_| NtStatus::OBJECT_NAME_NOT_FOUND)?;
    let dir = PipeDir::open(root, &key(name), false).map_err(|_| NtStatus::OBJECT_NAME_NOT_FOUND)?;
    let settings = dir.settings().ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
    let reads = access & acc::FILE_READ_DATA != 0;
    let writes = access & (acc::FILE_WRITE_DATA | acc::FILE_APPEND_DATA) != 0;
    let mut any = false;
    let mut connected = None;
    for slot in 0..SLOTS {
        if !dir.live(slot) {
            continue;
        }
        any = true;
        // The direction a client may take (observed: access denied).
        if (settings.config == pipe::INBOUND && reads) || (settings.config == pipe::OUTBOUND && writes) {
            return Err(NtStatus::ACCESS_DENIED);
        }
        if let Ok(s) = sys::socket::connect_at(dir.dir.as_fd(), &socket_name(slot), settings.kind()) {
            connected = Some((slot, s));
            break;
        }
    }
    let Some((slot, socket)) = connected else {
        return Err(if any { NtStatus::PIPE_NOT_AVAILABLE } else { NtStatus::OBJECT_NAME_NOT_FOUND });
    };
    let r = dir.record(slot);
    dir.set_record(slot, Record { state: CONNECTED, ..r });
    let named = NamedEnd {
        message: settings.message,
        read_message: AtomicBool::new(false),
        config: settings.config,
        rest: Mutex::new(None),
        nowait: AtomicBool::new(false),
        dir: Some(dir),
        slot,
        generation: r.listen,
        server: None,
        closed: AtomicBool::new(false),
    };
    let state = PipeState {
        server: false,
        server_reads: settings.config != pipe::OUTBOUND,
        inbound_quota: r.inbound,
        outbound_quota: r.outbound,
        max_instances: settings.max_instances,
        client: Mutex::new(None),
        instance: crate::handles::next_pipe_instance(),
        named: Some(named),
    };
    let object = crate::pipes::new_end(b, File::from(socket), cf.options, access, cf.share_access, state)?;
    let entry = Entry {
        object: Object::File(Arc::new(object)),
        access: Access(access),
        inherit: cf.object.attributes & nt_types::file::OBJ_INHERIT != 0,
        protect: false,
    };
    let handle = b.handles.insert_entry(entry)?;
    // OPEN_ALWAYS reports an existing pipe (183), CREATE_ALWAYS does not
    // (observed).
    let information = if matches!(cf.disposition, d::FILE_OPEN | d::FILE_OPEN_IF) {
        created::FILE_OPENED
    } else {
        created::FILE_CREATED
    };
    Ok(NtReply::Created { handle, handle_out: cf.handle_out, io_status: cf.io_status, information })
}

fn named_of(f: &FileObject) -> Option<&NamedEnd> {
    f.pipe.as_ref()?.named.as_ref()
}

/// Listen again after a disconnect: a new listener in the slot.
fn relisten(f: &FileObject, ne: &NamedEnd, st: &mut (ServerState, u32)) -> Result<(), NtStatus> {
    let dir = ne.dir.as_ref().ok_or(NtStatus::INVALID_PIPE_STATE)?;
    let sname = socket_name(ne.slot);
    let _ = sys::fs::unlink_in(dir.dir.as_fd(), sname.as_bytes(), false);
    let listener = sys::socket::listen_at(dir.dir.as_fd(), &sname, ne.kind()).map_err(|e| host(&e))?;
    let r = dir.record(ne.slot);
    let generation = r.listen.wrapping_add(1).max(1);
    sys::socket::replace(f.file.as_fd(), listener).map_err(|e| host(&e))?;
    dir.set_record(ne.slot, Record { state: LISTENING, listen: generation, ..r });
    *st = (ServerState::Listening, generation);
    Ok(())
}

/// `FSCTL_PIPE_LISTEN`'s checks under the NT-layer lock (observed, D284):
/// `Ok(())` when the call must wait for a client.
pub(crate) fn listen_check(f: &FileObject) -> Result<(), NtStatus> {
    let ne = named_of(f).ok_or(NtStatus::ILLEGAL_FUNCTION)?;
    if !ne.is_server() {
        return Err(NtStatus::ILLEGAL_FUNCTION);
    }
    let state = ne.settle(f).expect("a server end");
    let srv = ne.server.as_ref().expect("a server end");
    match state {
        ServerState::Connected if sys::pipe::peer_closed(&f.file).unwrap_or(false) => Err(NtStatus::PIPE_CLOSING),
        ServerState::Connected => Err(NtStatus::PIPE_CONNECTED),
        ServerState::Closed => Err(NtStatus::PIPE_BROKEN),
        ServerState::Disconnected | ServerState::Listening => {
            if state == ServerState::Disconnected {
                let mut st = srv.state.lock().unwrap_or_else(|p| p.into_inner());
                relisten(f, ne, &mut st)?;
            }
            if ne.nowait.load(Ordering::Relaxed) { Err(NtStatus::PIPE_LISTENING) } else { Ok(()) }
        }
    }
}

/// A pending listen's outcome, if it has one yet (never blocks).
pub(crate) fn listen_ready(f: &FileObject) -> Option<Result<(NtStatus, u64), NtStatus>> {
    let ne = named_of(f)?;
    match ne.settle(f)? {
        ServerState::Connected => Some(Ok((NtStatus::SUCCESS, 0))),
        ServerState::Disconnected => Some(Err(NtStatus::PIPE_DISCONNECTED)),
        ServerState::Closed => Some(Err(NtStatus::PIPE_BROKEN)),
        ServerState::Listening if ne.closed.load(Ordering::Acquire) => Some(Err(NtStatus::PIPE_BROKEN)),
        ServerState::Listening => None,
    }
}

/// `ConnectNamedPipe` on a synchronous server end: wait (outside the
/// NT-layer lock) for a client.
pub(crate) fn blocking_listen(f: &FileObject) -> Result<(NtStatus, u64), NtStatus> {
    loop {
        if let Some(r) = listen_ready(f) {
            return r;
        }
        let _ = sys::socket::readable(&f.file, Some(100));
    }
}

/// `FSCTL_PIPE_DISCONNECT` (observed, D284).
pub(crate) fn disconnect(f: &FileObject) -> Result<(), NtStatus> {
    let ne = named_of(f).ok_or(NtStatus::ILLEGAL_FUNCTION)?;
    let srv = ne.server.as_ref().ok_or(NtStatus::ILLEGAL_FUNCTION)?;
    let mut st = srv.state.lock().unwrap_or_else(|p| p.into_inner());
    let dir = ne.dir.as_ref();
    match st.0 {
        ServerState::Disconnected => return Err(NtStatus::PIPE_DISCONNECTED),
        ServerState::Closed => return Err(NtStatus::PIPE_BROKEN),
        ServerState::Listening => {
            // A client already queued is disconnected too.
            if let Ok(Some(a)) = sys::socket::accept_one(&f.file) {
                if let Some(dir) = dir {
                    let r = dir.record(ne.slot);
                    dir.set_record(ne.slot, Record { disconnected: st.1, ..r });
                }
                sys::socket::shutdown_both(&a);
            }
            sys::socket::shutdown_read(&f.file);
            if let Some(dir) = dir {
                let _ = sys::fs::unlink_in(dir.dir.as_fd(), socket_name(ne.slot).as_bytes(), false);
            }
        }
        ServerState::Connected => {
            // The record first: the client reads it when its socket ends.
            if let Some(dir) = dir {
                let r = dir.record(ne.slot);
                dir.set_record(ne.slot, Record { disconnected: st.1, ..r });
            }
            sys::socket::shutdown_both(&f.file);
        }
    }
    *ne.rest.lock().unwrap_or_else(|p| p.into_inner()) = None;
    let placeholder = sys::socket::new_socket(ne.kind(), false).map_err(|e| host(&e))?;
    sys::socket::replace(f.file.as_fd(), placeholder).map_err(|e| host(&e))?;
    st.0 = ServerState::Disconnected;
    if let Some(dir) = dir {
        dir.set_state(ne.slot, DISCONNECTED);
    }
    Ok(())
}

/// The last handle of a named end closed in this process: a listening
/// server stops taking clients and a connected one's client sees the end
/// at once; a pending listen ends `STATUS_PIPE_BROKEN` (observed).
pub(crate) fn closing(f: &FileObject) {
    let Some(ne) = named_of(f) else { return };
    ne.mark_closed();
    let Some(srv) = &ne.server else { return };
    let mut st = srv.state.lock().unwrap_or_else(|p| p.into_inner());
    match st.0 {
        ServerState::Listening => sys::socket::shutdown_read(&f.file),
        ServerState::Connected => sys::socket::shutdown_both(&f.file),
        _ => {}
    }
    st.0 = ServerState::Closed;
    drop(st);
    ne.release(srv);
}

/// What fails before a request on a named end begins (observed, D284).
pub(crate) fn fails_at_once(f: &FileObject, ne: &NamedEnd, is_write: bool, length: usize) -> Option<NtStatus> {
    match ne.settle(f) {
        Some(ServerState::Listening) => return Some(NtStatus::PIPE_LISTENING),
        Some(ServerState::Disconnected) => return Some(NtStatus::PIPE_DISCONNECTED),
        Some(ServerState::Closed) => return Some(NtStatus::PIPE_BROKEN),
        _ => {}
    }
    if is_write && ne.message && length > max_message(f) {
        return Some(NtStatus::INVALID_PARAMETER);
    }
    if !sys::pipe::peer_closed(&f.file).unwrap_or(false) {
        return None;
    }
    if ne.disconnected_client() {
        return Some(NtStatus::PIPE_DISCONNECTED);
    }
    if is_write {
        return Some(NtStatus::PIPE_CLOSING);
    }
    let (queued, _) = ne.queued(f);
    (queued == 0 && !(ne.message && sys::socket::record_len(&f.file, false).is_ok_and(|r| r.is_some())))
        .then_some(NtStatus::PIPE_BROKEN)
}

/// The largest message the socket's send buffer takes (D284).
fn max_message(f: &FileObject) -> usize {
    rustix_free_sndbuf(&f.file).saturating_sub(64)
}

fn rustix_free_sndbuf(f: &File) -> usize {
    sys::socket::send_buffer(f).unwrap_or(212_992)
}

/// A read that never blocks: `None` when it has to wait.
pub(crate) fn read_now(f: &FileObject, ne: &NamedEnd, length: usize) -> Option<Result<(NtStatus, Vec<u8>), NtStatus>> {
    match ne.settle(f) {
        Some(ServerState::Listening) => return Some(Err(NtStatus::PIPE_LISTENING)),
        Some(ServerState::Disconnected) => return Some(Err(NtStatus::PIPE_DISCONNECTED)),
        Some(ServerState::Closed) => return Some(Err(NtStatus::PIPE_BROKEN)),
        _ => {}
    }
    if !ne.message {
        let queued = sys::socket::queued(&f.file).unwrap_or(0);
        if queued == 0 {
            return sys::pipe::peer_closed(&f.file).unwrap_or(false).then(|| Err(ne.end_status()));
        }
        if length == 0 {
            return Some(Ok((NtStatus::SUCCESS, Vec::new())));
        }
        let mut buf = vec![0u8; length];
        return match (&f.file).read(&mut buf) {
            Ok(0) => Some(Err(ne.end_status())),
            Ok(n) => {
                buf.truncate(n);
                Some(Ok((NtStatus::SUCCESS, buf)))
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => None,
            Err(_) => Some(Err(ne.end_status())),
        };
    }
    let mut rest = ne.rest.lock().unwrap_or_else(|p| p.into_inner());
    if ne.read_message.load(Ordering::Relaxed) {
        if let Some(r) = rest.take() {
            return Some(Ok(split(r, length, &mut rest)));
        }
        return match sys::socket::record_len(&f.file, false) {
            Err(e) if e.kind() == ErrorKind::WouldBlock => None,
            Err(_) | Ok(None) => Some(Err(ne.end_status())),
            Ok(Some(l)) if length == 0 && l > 0 => Some(Ok((NtStatus::BUFFER_OVERFLOW, Vec::new()))),
            Ok(Some(l)) => match sys::socket::recv_record(&f.file, l, false) {
                Ok(Some(data)) => Some(Ok(split(data, length, &mut rest))),
                Ok(None) => Some(Err(ne.end_status())),
                Err(e) if e.kind() == ErrorKind::WouldBlock => None,
                Err(_) => Some(Err(ne.end_status())),
            },
        };
    }
    // Byte read mode of a message pipe: across messages (observed).
    let mut out = Vec::new();
    if let Some(r) = rest.take() {
        if length == 0 {
            *rest = Some(r);
            return Some(Ok((NtStatus::SUCCESS, out)));
        }
        let (_, head) = split(r, length, &mut rest);
        out = head;
    }
    let mut ended = false;
    while out.len() < length || length == 0 {
        match sys::socket::record_len(&f.file, false) {
            Ok(Some(0)) => {
                let _ = sys::socket::recv_record(&f.file, 0, false);
            }
            Ok(Some(_)) if length == 0 => return Some(Ok((NtStatus::SUCCESS, out))),
            Ok(Some(l)) => match sys::socket::recv_record(&f.file, l, false) {
                Ok(Some(data)) => {
                    let room = length - out.len();
                    if data.len() > room {
                        out.extend_from_slice(&data[..room]);
                        *rest = Some(data[room..].to_vec());
                    } else {
                        out.extend_from_slice(&data);
                    }
                }
                _ => break,
            },
            Ok(None) => {
                ended = true;
                break;
            }
            Err(_) => break,
        }
    }
    if !out.is_empty() {
        return Some(Ok((NtStatus::SUCCESS, out)));
    }
    ended.then(|| Err(ne.end_status()))
}

/// Deliver `data` into `length` bytes: the rest stays as the rest of the
/// message (`STATUS_BUFFER_OVERFLOW`).
fn split(mut data: Vec<u8>, length: usize, rest: &mut Option<Vec<u8>>) -> (NtStatus, Vec<u8>) {
    if data.len() <= length {
        return (NtStatus::SUCCESS, data);
    }
    let tail = data.split_off(length);
    *rest = Some(tail);
    (NtStatus::BUFFER_OVERFLOW, data)
}

/// A blocking read of a named end (the blocking executor, outside the
/// NT-layer lock).
pub(crate) fn read(f: &FileObject, ne: &NamedEnd, length: usize) -> Result<(NtStatus, Vec<u8>), NtStatus> {
    loop {
        if let Some(r) = read_now(f, ne, length) {
            return r;
        }
        if ne.nowait.load(Ordering::Relaxed) || sys::pipe::is_nonblocking(&f.file).unwrap_or(false) {
            return Err(NtStatus::PIPE_EMPTY);
        }
        let _ = sys::socket::readable(&f.file, Some(100));
    }
}

/// A blocking write of a named end.
pub(crate) fn write(f: &FileObject, ne: &NamedEnd, data: &[u8]) -> Result<usize, NtStatus> {
    if let Some(s) = fails_at_once(f, ne, true, data.len()) {
        return Err(s);
    }
    let broken = |e: &std::io::Error| match e.raw_os_error() {
        Some(90) => NtStatus::INVALID_PARAMETER,
        _ if ne.disconnected_client() => NtStatus::PIPE_DISCONNECTED,
        _ => NtStatus::PIPE_BROKEN,
    };
    if ne.message {
        return match sys::socket::send_record(&f.file, data) {
            Ok(n) => Ok(n),
            Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(0),
            Err(e) => Err(broken(&e)),
        };
    }
    if data.is_empty() {
        return Ok(0);
    }
    if sys::pipe::is_nonblocking(&f.file).unwrap_or(false) {
        return match (&f.file).write(data) {
            Ok(n) => Ok(n),
            Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(0),
            Err(e) => Err(broken(&e)),
        };
    }
    (&f.file).write_all(data).map_err(|e| broken(&e))?;
    Ok(data.len())
}

/// A completion of a request on a named end in Windows' terms.
pub(crate) fn completion_result(
    ne: &NamedEnd,
    result: Result<(NtStatus, u64), NtStatus>,
    is_read: bool,
    is_listen: bool,
) -> Result<(NtStatus, u64), NtStatus> {
    match result {
        Ok((NtStatus::END_OF_FILE, 0)) if is_read => Err(ne.end_status()),
        // A peer closed with bytes unread resets the connection
        // (`ECONNRESET`, the reactor's STATUS_UNSUCCESSFUL): its end too.
        Err(NtStatus::PIPE_BROKEN | NtStatus::UNSUCCESSFUL) if !is_listen => Err(ne.end_status()),
        Err(NtStatus::CANCELLED) if is_listen && ne.closed.load(Ordering::Acquire) => Err(NtStatus::PIPE_BROKEN),
        r => r,
    }
}

/// `FSCTL_PIPE_PEEK` of a named end: (state, available, message length,
/// data), or the observed refusals (D284).
pub(crate) fn peek(f: &FileObject, ne: &NamedEnd, room: usize) -> Result<(u32, u64, u64, Vec<u8>), NtStatus> {
    match ne.settle(f) {
        Some(ServerState::Listening) => return Err(NtStatus::INVALID_PIPE_STATE),
        Some(ServerState::Disconnected) => return Err(NtStatus::PIPE_DISCONNECTED),
        _ => {}
    }
    let state = ne.state(f)?;
    let (avail, first) = ne.queued(f);
    let pending_empty = ne.message && sys::socket::record_len(&f.file, false).is_ok_and(|r| r == Some(0));
    if avail == 0 && !pending_empty && sys::pipe::peer_closed(&f.file).unwrap_or(false) {
        return Err(ne.end_status());
    }
    let rest = ne.rest.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let data = match rest {
        Some(r) => r[..r.len().min(room)].to_vec(),
        None if ne.message => sys::socket::peek_record(&f.file, room).ok().flatten().unwrap_or_default(),
        None => sys::socket::peek_stream(&f.file, room).unwrap_or_default(),
    };
    let message_length = if ne.message { first } else { 0 };
    Ok((state, avail, message_length, data))
}

/// `FSCTL_PIPE_WAIT` (`WaitNamedPipeW`, D284): waits outside the NT-layer
/// lock for a listening instance.
#[derive(Debug)]
pub struct WaitOp {
    dir: PipeDir,
    deadline: Option<Instant>,
    io_status: guest_mem::GuestPtr<nt_abi::IoStatusBlock>,
}

impl WaitOp {
    pub fn run(self) -> NtReply {
        loop {
            if self.dir.any_listening() {
                return NtReply::io(NtStatus::SUCCESS, 0, self.io_status);
            }
            if self.dir.live_slots() == 0 {
                return NtReply::Status(NtStatus::OBJECT_NAME_NOT_FOUND);
            }
            if self.deadline.is_some_and(|d| Instant::now() >= d) {
                return NtReply::Status(NtStatus::IO_TIMEOUT);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

/// `FSCTL_PIPE_WAIT`'s checks under the NT-layer lock: `Ok(Err(reply))`
/// when it answers at once.
pub(crate) fn prepare_wait(
    b: &NtLayer,
    h: Handle,
    input: &[u8],
    io_status: guest_mem::GuestPtr<nt_abi::IoStatusBlock>,
) -> Result<Result<WaitOp, NtReply>, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    match &b.handles.get(h)?.object {
        Object::NamedPipeRoot => {}
        Object::File(_) | Object::StdStream(_) | Object::NullDevice => return Err(NtStatus::INVALID_PARAMETER),
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    }
    if input.len() < pipe::WAIT_HEADER {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let timeout = i64::from_le_bytes(input[0..8].try_into().expect("8 bytes"));
    let name_len = u32::from_le_bytes(input[8..12].try_into().expect("4 bytes")) as usize;
    let specified = input[12] != 0;
    if !name_len.is_multiple_of(2) || pipe::WAIT_HEADER + name_len > input.len() {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let name: Vec<u16> = input[pipe::WAIT_HEADER..pipe::WAIT_HEADER + name_len]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    check_name(&name)?;
    let root = root(b).map_err(|_| NtStatus::OBJECT_NAME_NOT_FOUND)?;
    let dir = PipeDir::open(root, &key(&name), false).map_err(|_| NtStatus::OBJECT_NAME_NOT_FOUND)?;
    let settings = dir.settings().ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
    if dir.live_slots() == 0 {
        return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
    }
    if dir.any_listening() {
        return Ok(Err(NtReply::io(NtStatus::SUCCESS, 0, io_status)));
    }
    let relative = if specified { timeout } else { settings.default_timeout };
    let relative = if !specified && relative == 0 { -pipe::DEFAULT_WAIT_100NS } else { relative };
    let deadline = match relative {
        i64::MIN => None,
        t if t < 0 => Some(Instant::now() + Duration::from_nanos(t.unsigned_abs().saturating_mul(100))),
        _ => Some(Instant::now()),
    };
    Ok(Ok(WaitOp { dir, deadline, io_status }))
}

/// A named end's `FilePipeInformation` read mode.
pub(crate) fn read_mode(ne: &NamedEnd) -> u32 {
    if ne.read_message.load(Ordering::Relaxed) { pipe::MESSAGE_MODE } else { pipe::BYTE_STREAM_MODE }
}

/// `NtSetInformationFile(FilePipeInformation)` of a named end (observed):
/// message read mode needs a message pipe.
pub(crate) fn set_modes(f: &FileObject, ne: &NamedEnd, read_mode: u32, completion: u32) -> Result<(), NtStatus> {
    if read_mode > pipe::MESSAGE_MODE || completion > pipe::COMPLETE_OPERATION {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if read_mode == pipe::MESSAGE_MODE && !ne.message {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    ne.read_message.store(read_mode == pipe::MESSAGE_MODE, Ordering::Relaxed);
    let nowait = completion == pipe::COMPLETE_OPERATION;
    ne.nowait.store(nowait, Ordering::Relaxed);
    sys::pipe::set_nonblocking(&f.file, nowait).map_err(|_| NtStatus::UNSUCCESSFUL)
}
