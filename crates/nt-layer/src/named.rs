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
use std::io::{ErrorKind, Read};
use std::mem::{offset_of, size_of};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nt_abi::{CreateFile, CreateNamedPipe, NtReply};
use nt_types::abi::{FilePipeWaitForBuffer, Plain};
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
const RECORDS: u64 = offset_of!(LockFile, records) as u64;
const RECORD: u64 = size_of::<SlotRecord>() as u64;
/// Lock bytes, far past the data.
const LOCK_SLOTS: u64 = 1 << 20;
const LOCK_CREATE: u64 = LOCK_SLOTS + 4096;

/// The flow blocks (D285): one per slot, after the slot records.
const FLOW: usize = offset_of!(LockFile, flow);
const FLOW_SLOT: usize = size_of::<FlowBlock>();
/// The `lock` file's length, which the flow blocks need.
const FILE_LEN: u64 = size_of::<LockFile>() as u64;
/// Offsets in a flow block: the generation, then one part per direction
/// (0: client to server, 1: server to client).
const FLOW_GEN: usize = offset_of!(FlowBlock, generation);
const FLOW_DIR: usize = offset_of!(FlowBlock, dirs);
const FLOW_DIR_SIZE: usize = size_of::<FlowDir>();
const F_SENT: usize = offset_of!(FlowDir, sent);
const F_CONSUMED: usize = offset_of!(FlowDir, consumed);
const F_SEQ: usize = offset_of!(FlowDir, seq);
const F_WAITERS: usize = offset_of!(FlowDir, waiters);
const F_SERIAL: usize = offset_of!(FlowDir, serial);
const F_CUT: usize = offset_of!(FlowDir, cut);
/// The sender of a message pipe's direction: 0, or the host process id of
/// the writer sending a message's records (D286).
const F_SENDER: usize = offset_of!(FlowDir, sender);
/// How long a sender word may name a process before its liveness is
/// checked (a writer that died while sending, D286).
const SENDER_CHECK: Duration = Duration::from_secs(1);

/// The largest payload of one record of a message socket (D285): a longer
/// message travels as several records.
pub const CAP: usize = 65536;
/// A slot record's process ids (D347), after its five words: the server
/// instance's creator and the connected client's opener.
const SERVER_PID: u64 = offset_of!(SlotRecord, server_pid) as u64;
const CLIENT_PID: u64 = offset_of!(SlotRecord, client_pid) as u64;

/// Record tags (D285).
const TAG_MESSAGE: u8 = b'M';
const TAG_FIRST: u8 = b'F';
const TAG_CONTINUED: u8 = b'C';
const TAG_ABORT: u8 = b'A';
/// The first record's header's length ([`FirstHead`]).
const FIRST_HEAD: usize = FirstHead::SIZE;

nt_types::abi_struct! {
    #[layout(size = 13, no_padding, plain)]
    /// A message's first record's header on the socket (D285, D718): the
    /// tag ([`TAG_FIRST`]), the message's total length and its serial,
    /// little-endian and unaligned, so packed. A wire format (D688 rule 12):
    /// decoded from received bytes with its length checked, never projected.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct FirstHead {
        tag: u8 = 0,
        total: u64 = 1,
        serial: u32 = 9,
    }
}

impl FirstHead {
    fn new(total: u64, serial: u32) -> FirstHead {
        FirstHead { tag: TAG_FIRST, total, serial }
    }

    /// The header in exactly [`FIRST_HEAD`] bytes, whatever its tag (the
    /// caller matched it); `None` for another length.
    fn parse(b: &[u8]) -> Option<FirstHead> {
        if b.len() != Self::SIZE {
            return None;
        }
        Self::read_from(b)
    }

    fn bytes(&self) -> [u8; FIRST_HEAD] {
        let mut b = [0u8; FIRST_HEAD];
        self.write_to(&mut b);
        b
    }
}

/// A slot record's state.
const FREE: u32 = 0;
const LISTENING: u32 = 1;
const CONNECTED: u32 = 2;
const DISCONNECTED: u32 = 3;

pub(crate) fn host(e: &std::io::Error) -> NtStatus {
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

nt_types::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// One slot's record: the five words at the head of its
    /// [`SlotRecord`], read and written together.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct Record {
        state: u32 = 0,
        /// The generation of the slot's current or last listening period.
        listen: u32 = 4,
        /// The generation the server last disconnected.
        disconnected: u32 = 8,
        /// The instance's quotas, which its client reports (observed).
        inbound: u32 = 12,
        outbound: u32 = 16,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// The pipe-wide settings at offset 0 of the `lock` file (D284, D704),
    /// as the first instance writes them: whole, with one `pwrite`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct PipeSettings {
        /// [`MAGIC`].
        magic: u32 = 0,
        /// [`VERSION`].
        version: u32 = 4,
        /// 1 for a message pipe.
        message: u32 = 8,
        config: u32 = 12,
        max_instances: u32 = 16,
        _pad: u32 = 20,
        default_timeout: i64 = 24,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// A slot's record in the `lock` file (D284, D347): its five words,
    /// read and written together with one `pread`/`pwrite`, then the
    /// process ids, each read and written alone.
    #[repr(C)]
    struct SlotRecord {
        record: Record = 0,
        /// The server instance's creator.
        server_pid: u32 = 20,
        /// The connected client's opener.
        client_pid: u32 = 24,
        _r0: u32 = 28,
    }
}

nt_types::abi_struct! {
    #[layout(size = 48, no_padding)]
    /// One direction of a connection's flow block (D285, D286).
    #[repr(C)]
    struct FlowDir {
        sent: u64 = 0,
        consumed: u64 = 8,
        seq: u32 = 16,
        waiters: u32 = 20,
        serial: u32 = 24,
        cut: u32 = 28,
        sender: u32 = 32,
        _r0: [u8; 12] = 36,
    }
}

nt_types::abi_struct! {
    #[layout(size = 128, no_padding)]
    /// A slot's flow block (D285): the connection's generation, then one
    /// part per direction (0: client to server, 1: server to client).
    #[repr(C)]
    struct FlowBlock {
        generation: u32 = 0,
        _r0: u32 = 4,
        dirs: [FlowDir; 2] = 8,
        _r1: [u8; 24] = 104,
    }
}

nt_types::abi_struct! {
    #[layout(size = 49_152, no_padding)]
    /// A pipe's `lock` file (D284, D285, D704), which every process that
    /// creates or opens the pipe reads: the settings and the slot records
    /// through `pread`/`pwrite`, the flow blocks through a shared mapping
    /// (never a Rust value or reference). The byte-range locks
    /// ([`LOCK_SLOTS`], [`LOCK_CREATE`]) lie past its end. A different
    /// offset needs a new [`VERSION`] (D688 rule 11).
    #[repr(C)]
    struct LockFile {
        settings: PipeSettings = 0,
        _r0: [u8; 32] = 32,
        records: [SlotRecord; SLOTS as usize] = 64,
        _r1: [u8; 8160] = 8224,
        flow: [FlowBlock; SLOTS as usize] = 16384,
        _r2: [u8; 128] = 49024,
    }
}

/// A pipe's directory and its `lock` file (one open file description of
/// it, for the records, the creation mutex and the liveness queries).
#[derive(Debug)]
pub struct PipeDir {
    dir: OwnedFd,
    file: File,
    /// Its name under the pipe root ([`key`]), for a transfer (D285).
    key: String,
    /// The flow blocks, mapped shared on first use (D285).
    flow: std::sync::OnceLock<Option<Arc<sys::shm::SharedMap>>>,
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
        Ok(PipeDir { dir, file, key: key.to_string(), flow: std::sync::OnceLock::new() })
    }

    /// The flow blocks' mapping (D285); `None` if the file is too short (a
    /// directory no creator extended) or the mapping fails.
    fn flow_map(&self) -> Option<Arc<sys::shm::SharedMap>> {
        self.flow
            .get_or_init(|| sys::shm::SharedMap::map(self.file.as_fd(), FILE_LEN as usize).ok().map(Arc::new))
            .clone()
    }

    /// The `lock` file holds the flow blocks (under the creation mutex).
    fn extend(&self) -> std::io::Result<()> {
        if self.file.metadata()?.len() < FILE_LEN {
            self.file.set_len(FILE_LEN)?;
        }
        Ok(())
    }

    /// A new connection's flow block: zero, its generation, its waiters
    /// woken (D285). The server calls it before its socket listens.
    fn reset_flow(&self, slot: u32, generation: u32) {
        let Some(map) = self.flow_map() else { return };
        let base = FLOW + FLOW_SLOT * slot as usize;
        map.u32_at(base + FLOW_GEN).store(0, Ordering::SeqCst);
        for d in 0..2 {
            let o = base + FLOW_DIR + FLOW_DIR_SIZE * d;
            map.u64_at(o + F_SENT).store(0, Ordering::SeqCst);
            map.u64_at(o + F_CONSUMED).store(0, Ordering::SeqCst);
            map.u32_at(o + F_WAITERS).store(0, Ordering::SeqCst);
            map.u32_at(o + F_SERIAL).store(0, Ordering::SeqCst);
            map.u32_at(o + F_CUT).store(0, Ordering::SeqCst);
            map.u32_at(o + F_SENDER).store(0, Ordering::SeqCst);
            map.u32_at(o + F_SEQ).fetch_add(1, Ordering::SeqCst);
            sys::shm::futex_wake(map.u32_at(o + F_SEQ), u32::MAX);
        }
        map.u32_at(base + FLOW_GEN).store(generation, Ordering::SeqCst);
    }

    fn settings(&self) -> Option<Settings> {
        let mut b = [0u8; PipeSettings::SIZE];
        self.file.read_exact_at(&mut b, offset_of!(LockFile, settings) as u64).ok()?;
        let s = PipeSettings::read_from(&b)?;
        if s.magic != MAGIC || s.version != VERSION {
            return None;
        }
        Some(Settings {
            message: s.message != 0,
            config: s.config,
            max_instances: s.max_instances,
            default_timeout: s.default_timeout,
        })
    }

    fn write_settings(&self, s: &Settings) -> std::io::Result<()> {
        let mut b = [0u8; PipeSettings::SIZE];
        PipeSettings {
            magic: MAGIC,
            version: VERSION,
            message: s.message as u32,
            config: s.config,
            max_instances: s.max_instances,
            _pad: 0,
            default_timeout: s.default_timeout,
        }
        .write_to(&mut b);
        self.file.write_all_at(&b, offset_of!(LockFile, settings) as u64)
    }

    /// Slot `slot`'s record's offset in the file.
    fn record_at(slot: u32) -> u64 {
        RECORDS + RECORD * slot as u64
    }

    fn record(&self, slot: u32) -> Record {
        let mut b = [0u8; Record::SIZE];
        let at = Self::record_at(slot) + offset_of!(SlotRecord, record) as u64;
        if self.file.read_exact_at(&mut b, at).is_err() {
            return Record::default();
        }
        Record::read_from(&b).expect("a record's bytes")
    }

    /// Write the record's five words, not the process ids after them.
    fn set_record(&self, slot: u32, r: Record) {
        let mut b = [0u8; Record::SIZE];
        r.write_to(&mut b);
        let _ = self.file.write_all_at(&b, Self::record_at(slot) + offset_of!(SlotRecord, record) as u64);
    }

    /// A Windows process id of the slot's record (D347): [`SERVER_PID`] or
    /// [`CLIENT_PID`], 0 for none.
    fn pid(&self, slot: u32, which: u64) -> u32 {
        let mut b = [0u8; 4];
        match self.file.read_exact_at(&mut b, Self::record_at(slot) + which) {
            Ok(()) => u32::from_le_bytes(b),
            Err(_) => 0,
        }
    }

    fn set_pid(&self, slot: u32, which: u64, pid: u32) {
        let _ = self.file.write_all_at(&pid.to_le_bytes(), Self::record_at(slot) + which);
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
    /// The current message a read took only part of, or is still putting
    /// together from its records (D284, D285).
    pub rest: Mutex<Option<Rest>>,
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
    /// The generation whose flow block this end counts in (D285): a
    /// client's connection, a server's current listening period; 0 for none.
    flow_gen: std::sync::atomic::AtomicU32,
}

/// The message a reader is in the middle of (D285): its bytes taken from
/// the socket and not yet delivered, and how many more are still in the
/// socket.
#[derive(Debug, Default)]
pub struct Rest {
    pub data: Vec<u8>,
    pub left: u64,
    /// A fragmented message's serial (0 for one record).
    pub serial: u32,
}

/// The bytes in flight of one connection (D285): its slot's flow block.
#[derive(Clone, Debug)]
pub struct Flow {
    map: Arc<sys::shm::SharedMap>,
    base: usize,
    generation: u32,
}

impl Flow {
    fn at(&self, d: usize, field: usize) -> usize {
        self.base + FLOW_DIR + FLOW_DIR_SIZE * d + field
    }

    /// Does the block still count this connection?
    pub fn live(&self) -> bool {
        self.map.u32_at(self.base + FLOW_GEN).load(Ordering::SeqCst) == self.generation
    }

    pub fn sent(&self, d: usize) -> u64 {
        self.map.u64_at(self.at(d, F_SENT)).load(Ordering::SeqCst)
    }

    pub fn consumed(&self, d: usize) -> u64 {
        self.map.u64_at(self.at(d, F_CONSUMED)).load(Ordering::SeqCst)
    }

    /// Bytes written in direction `d` and not yet delivered to a reader.
    pub fn in_flight(&self, d: usize) -> u64 {
        let c = self.consumed(d);
        self.sent(d).saturating_sub(c)
    }

    /// A write of `n` bytes begins: its end in the direction's count.
    fn add_sent(&self, d: usize, n: u64) -> u64 {
        self.map.u64_at(self.at(d, F_SENT)).fetch_add(n, Ordering::SeqCst) + n
    }

    /// A write takes back `n` bytes it will not send.
    fn sub_sent(&self, d: usize, n: u64) {
        if n > 0 && self.live() {
            let w = self.map.u64_at(self.at(d, F_SENT));
            let _ = w.try_update(Ordering::SeqCst, Ordering::SeqCst, |v| Some(v.saturating_sub(n)));
            self.wake(d);
        }
    }

    /// A reader delivered `n` bytes: count them, wake the writers waiting.
    pub fn consume(&self, d: usize, n: u64) {
        if n == 0 || !self.live() {
            return;
        }
        self.map.u64_at(self.at(d, F_CONSUMED)).fetch_add(n, Ordering::SeqCst);
        // A writer registers as a waiter before it reads `seq` and then
        // `consumed` (all sequentially consistent): if it missed this count
        // it is already counted here, so `seq` changes under it.
        if self.map.u32_at(self.at(d, F_WAITERS)).load(Ordering::SeqCst) > 0 {
            self.map.u32_at(self.at(d, F_SEQ)).fetch_add(1, Ordering::SeqCst);
            sys::shm::futex_wake(self.map.u32_at(self.at(d, F_SEQ)), u32::MAX);
        }
    }

    /// Wake every writer waiting in direction `d` (an end closed, a
    /// disconnect).
    pub fn wake(&self, d: usize) {
        self.map.u32_at(self.at(d, F_SEQ)).fetch_add(1, Ordering::SeqCst);
        sys::shm::futex_wake(self.map.u32_at(self.at(d, F_SEQ)), u32::MAX);
    }

    fn seq(&self, d: usize) -> u32 {
        self.map.u32_at(self.at(d, F_SEQ)).load(Ordering::SeqCst)
    }

    fn waiters(&self, d: usize, more: bool) {
        let w = self.map.u32_at(self.at(d, F_WAITERS));
        let _ = w.try_update(Ordering::SeqCst, Ordering::SeqCst, |v| {
            Some(if more { v.saturating_add(1) } else { v.saturating_sub(1) })
        });
    }

    fn next_serial(&self, d: usize) -> u32 {
        self.map.u32_at(self.at(d, F_SERIAL)).fetch_add(1, Ordering::SeqCst).wrapping_add(1).max(1)
    }

    fn cut(&self, d: usize, serial: u32) {
        self.map.u32_at(self.at(d, F_CUT)).store(serial, Ordering::SeqCst);
    }

    /// Take the direction's sender word (D286): `true` when this process
    /// may send a message's records now. A word held by a process that no
    /// longer exists is taken over once `since` is [`SENDER_CHECK`] old.
    fn take_sender(&self, d: usize, since: Instant, me: u32) -> bool {
        let w = self.map.u32_at(self.at(d, F_SENDER));
        match w.compare_exchange(0, me, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) => true,
            Err(holder)
                if since.elapsed() >= SENDER_CHECK && !std::path::Path::new(&format!("/proc/{holder}")).exists() =>
            {
                w.compare_exchange(holder, me, Ordering::SeqCst, Ordering::SeqCst).is_ok()
            }
            Err(_) => false,
        }
    }

    fn release_sender(&self, d: usize, me: u32) {
        let _ = self.map.u32_at(self.at(d, F_SENDER)).compare_exchange(me, 0, Ordering::SeqCst, Ordering::SeqCst);
    }

    fn is_cut(&self, d: usize, serial: u32) -> bool {
        serial != 0 && self.live() && self.map.u32_at(self.at(d, F_CUT)).load(Ordering::SeqCst) == serial
    }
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
    ///
    /// With its pipe's directory (`flow`: the pipe root, its key, slot and
    /// generation, D285) it counts in the same flow block as its parent and
    /// tells a disconnect from a close; a directory that cannot be opened
    /// refuses the end (`STATUS_NOT_SUPPORTED`).
    pub fn transferred(
        message: bool,
        read_message: bool,
        config: u32,
        flow: Option<(BorrowedFd<'_>, &str, u32, u32)>,
    ) -> Result<NamedEnd, NtStatus> {
        let (dir, slot, generation) = match flow {
            Some((root, key, slot, generation)) => {
                if slot >= SLOTS || generation == 0 || !key.bytes().all(|b| b.is_ascii_hexdigit()) || key.len() != 32 {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
                let dir = PipeDir::open(root, key, false).map_err(|_| NtStatus::NOT_SUPPORTED)?;
                dir.flow_map().ok_or(NtStatus::NOT_SUPPORTED)?;
                (Some(dir), slot, generation)
            }
            None => (None, 0, 0),
        };
        Ok(NamedEnd {
            message,
            read_message: AtomicBool::new(read_message),
            config,
            rest: Mutex::new(None),
            nowait: AtomicBool::new(false),
            dir,
            slot,
            generation,
            server: None,
            closed: AtomicBool::new(false),
            flow_gen: std::sync::atomic::AtomicU32::new(generation),
        })
    }

    /// What a transfer carries to count in the same flow block (D285): the
    /// pipe's directory key, the slot and the connection's generation.
    pub fn flow_identity(&self) -> Option<(String, u32, u32)> {
        let dir = self.dir.as_ref()?;
        let g = self.flow_gen.load(Ordering::SeqCst);
        (g != 0 && self.server.is_none()).then(|| (dir.key.clone(), self.slot, g))
    }

    /// This connection's flow block, if it has one (D285).
    pub fn flow(&self) -> Option<Flow> {
        let generation = self.flow_gen.load(Ordering::SeqCst);
        if generation == 0 {
            return None;
        }
        let map = self.dir.as_ref()?.flow_map()?;
        Some(Flow { map, base: FLOW + FLOW_SLOT * self.slot as usize, generation })
    }

    /// The direction this end reads (0: client to server) and writes.
    pub fn read_dir(&self) -> usize {
        if self.server.is_some() { 0 } else { 1 }
    }

    pub fn write_dir(&self) -> usize {
        1 - self.read_dir()
    }

    /// Wake the writers of both directions (D285).
    fn wake_all(&self) {
        if let Some(fl) = self.flow() {
            fl.wake(0);
            fl.wake(1);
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

    /// The bytes written to this end and not yet read: (all, the first
    /// message's length). With a flow block, the bytes of a write still
    /// pending count too, as on Windows (D285).
    pub fn queued(&self, f: &FileObject) -> (u64, u64) {
        let rest = self.rest.lock().unwrap_or_else(|p| p.into_inner());
        let held = rest.as_ref().map(|r| (r.data.len() as u64, r.left));
        drop(rest);
        let all = match self.flow() {
            Some(fl) if fl.live() => fl.in_flight(self.read_dir()),
            _ => {
                let socket = sys::socket::queued(&f.file).unwrap_or(0);
                socket + held.map_or(0, |h| h.0)
            }
        };
        let first = match held {
            Some((data, left)) => data + left,
            None if self.message => first_record_length(f),
            None => all,
        };
        (all, first)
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

pub(crate) fn starts_with_fold(name: &[u16], prefix: &str) -> bool {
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
    dir.extend().map_err(|e| host(&e))?;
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
    let r = dir.record(slot);
    let generation = r.listen.wrapping_add(1).max(1);
    // The connection's flow block before any client can connect (D285).
    dir.reset_flow(slot, generation);
    let listener = sys::socket::listen_at(dir.dir.as_fd(), &sname, settings.kind()).map_err(|e| host(&e))?;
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
    dir.set_pid(slot, SERVER_PID, b.process_id() as u32);
    dir.set_pid(slot, CLIENT_PID, 0);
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
        flow_gen: std::sync::atomic::AtomicU32::new(generation),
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
        ids: crate::handles::PipeIds { server: b.process_id() as u32, client: 0 },
        attributes: Mutex::default(),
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
    // The client's id for the server end, the server's for this one (D347).
    let me = b.process_id() as u32;
    dir.set_pid(slot, CLIENT_PID, me);
    let ids = crate::handles::PipeIds { server: dir.pid(slot, SERVER_PID), client: me };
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
        flow_gen: std::sync::atomic::AtomicU32::new(r.listen),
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
        ids,
        attributes: Mutex::default(),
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
    let r = dir.record(ne.slot);
    let generation = r.listen.wrapping_add(1).max(1);
    dir.reset_flow(ne.slot, generation);
    ne.flow_gen.store(generation, Ordering::SeqCst);
    let listener = sys::socket::listen_at(dir.dir.as_fd(), &sname, ne.kind()).map_err(|e| host(&e))?;
    sys::socket::replace(f.file.as_fd(), listener).map_err(|e| host(&e))?;
    dir.set_record(ne.slot, Record { state: LISTENING, listen: generation, ..r });
    dir.set_pid(ne.slot, CLIENT_PID, 0);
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

/// May the server end `f` impersonate its client (`FSCTL_PIPE_IMPERSONATE`,
/// D1281)? The documented rules are that only the server end may, and that
/// something must have been read from the client first
/// (`ERROR_CANNOT_IMPERSONATE`'s text), which an instance without a client is
/// refused with too (run 51923981536, D1331). That of a disconnected one is
/// inferred.
pub(crate) fn may_impersonate(f: &FileObject) -> Result<(), NtStatus> {
    let ne = named_of(f).ok_or(NtStatus::ILLEGAL_FUNCTION)?;
    match ne.settle(f) {
        None => return Err(NtStatus::ILLEGAL_FUNCTION),
        Some(ServerState::Disconnected) => return Err(NtStatus::PIPE_DISCONNECTED),
        Some(ServerState::Listening) => return Err(NtStatus::CANNOT_IMPERSONATE),
        Some(ServerState::Connected | ServerState::Closed) => {}
    }
    let read = ne.flow().is_some_and(|fl| fl.consumed(ne.read_dir()) != 0);
    if read { Ok(()) } else { Err(NtStatus::CANNOT_IMPERSONATE) }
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
    // A write waiting for the reader ends (D285).
    ne.wake_all();
    let placeholder = sys::socket::new_socket(ne.kind(), false).map_err(|e| host(&e))?;
    sys::socket::replace(f.file.as_fd(), placeholder).map_err(|e| host(&e))?;
    st.0 = ServerState::Disconnected;
    if let Some(dir) = dir {
        dir.set_state(ne.slot, DISCONNECTED);
        dir.set_pid(ne.slot, CLIENT_PID, 0);
    }
    Ok(())
}

/// The last handle of a named end closed in this process: a listening
/// server stops taking clients and a connected one's client sees the end
/// at once; a pending listen ends `STATUS_PIPE_BROKEN` (observed).
pub(crate) fn closing(f: &FileObject) {
    let Some(ne) = named_of(f) else { return };
    ne.mark_closed();
    let Some(srv) = &ne.server else {
        // The server's writes waiting for this client end (D285).
        ne.wake_all();
        return;
    };
    let mut st = srv.state.lock().unwrap_or_else(|p| p.into_inner());
    match st.0 {
        ServerState::Listening => sys::socket::shutdown_read(&f.file),
        ServerState::Connected => sys::socket::shutdown_both(&f.file),
        _ => {}
    }
    st.0 = ServerState::Closed;
    drop(st);
    ne.wake_all();
    ne.release(srv);
}

/// What fails before a request on a named end begins (observed, D284). A
/// message of any size is taken (D285).
pub(crate) fn fails_at_once(f: &FileObject, ne: &NamedEnd, is_write: bool, length: usize) -> Option<NtStatus> {
    let _ = length;
    match ne.settle(f) {
        Some(ServerState::Listening) => return Some(NtStatus::PIPE_LISTENING),
        Some(ServerState::Disconnected) => return Some(NtStatus::PIPE_DISCONNECTED),
        Some(ServerState::Closed) => return Some(NtStatus::PIPE_BROKEN),
        _ => {}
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
    let held = ne.rest.lock().unwrap_or_else(|p| p.into_inner()).is_some();
    (queued == 0 && !held && !(ne.message && sys::socket::record_len(&f.file, false).is_ok_and(|r| r.is_some())))
        .then_some(NtStatus::PIPE_BROKEN)
}

/// The length of the first queued message from its record (D285): an `M`
/// record's payload, an `F` record's total; 0 when none is queued.
fn first_record_length(f: &FileObject) -> u64 {
    match sys::socket::record_head(&f.file) {
        Ok(Some((len, TAG_FIRST))) if len >= FIRST_HEAD => match sys::socket::peek_record(&f.file, FIRST_HEAD) {
            Ok(Some(h)) => FirstHead::parse(&h).map_or(0, |head| head.total),
            _ => 0,
        },
        Ok(Some((len, TAG_MESSAGE))) => len.saturating_sub(1) as u64,
        _ => 0,
    }
}

/// Take the next record of a message socket into `rest` (D285). `Ok(true)`
/// when `rest` changed (a message began, a continuation came, or the
/// message in progress ended early); `Ok(false)` when nothing is queued; the
/// end status at the end of the connection with no message in progress.
fn pull(f: &FileObject, ne: &NamedEnd, rest: &mut Option<Rest>) -> Result<bool, NtStatus> {
    loop {
        let in_message = rest.as_ref().is_some_and(|r| r.left > 0);
        let head = match sys::socket::record_head(&f.file) {
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                // A message its writer gave up while the socket was full
                // (its cut serial) ends here.
                if let Some(r) = rest.as_mut()
                    && r.left > 0
                    && ne
                        .flow()
                        .is_some_and(|fl| fl.is_cut(1 - ne.read_dir(), r.serial) || fl.is_cut(ne.read_dir(), r.serial))
                {
                    r.left = 0;
                    return Ok(true);
                }
                return Ok(false);
            }
            Err(_) | Ok(None) => {
                // The writer went in the middle of a message: it ends here.
                if let Some(r) = rest.as_mut()
                    && r.left > 0
                {
                    r.left = 0;
                    return Ok(true);
                }
                return Err(ne.end_status());
            }
            Ok(Some(h)) => h,
        };
        let (len, tag) = head;
        if len == 0 {
            // An empty record is an empty message (D284's wire); a message in
            // progress ends before it.
            if in_message {
                rest.as_mut().expect("a message in progress").left = 0;
                return Ok(true);
            }
            let _ = sys::socket::recv_record(&f.file, 0, false);
            *rest = Some(Rest::default());
            return Ok(true);
        }
        match tag {
            TAG_CONTINUED if in_message => {
                let mut h = [0u8; 1];
                let Ok(Some((_, body))) = sys::socket::recv_split(&f.file, &mut h, len) else { continue };
                let r = rest.as_mut().expect("a message in progress");
                r.left = r.left.saturating_sub(body.len() as u64);
                if r.data.is_empty() {
                    r.data = body;
                } else {
                    r.data.extend_from_slice(&body);
                }
                return Ok(true);
            }
            TAG_ABORT if in_message => {
                let _ = sys::socket::recv_record(&f.file, len, false);
                rest.as_mut().expect("a message in progress").left = 0;
                return Ok(true);
            }
            TAG_MESSAGE | TAG_FIRST if in_message => {
                // The message in progress lost its end; this record starts
                // the next one, left queued.
                rest.as_mut().expect("a message in progress").left = 0;
                return Ok(true);
            }
            TAG_MESSAGE => {
                let mut h = [0u8; 1];
                let Ok(Some((_, body))) = sys::socket::recv_split(&f.file, &mut h, len) else { continue };
                *rest = Some(Rest { data: body, left: 0, serial: 0 });
                return Ok(true);
            }
            TAG_FIRST if len >= FIRST_HEAD => {
                let mut h = [0u8; FIRST_HEAD];
                let Ok(Some((n, body))) = sys::socket::recv_split(&f.file, &mut h, len) else { continue };
                if n < FIRST_HEAD {
                    continue;
                }
                let FirstHead { total, serial, .. } = FirstHead::parse(&h).expect("a whole header");
                let left = total.saturating_sub(body.len() as u64);
                *rest = Some(Rest { data: body, left, serial });
                return Ok(true);
            }
            _ => {
                // A continuation or an abort with no message in progress (a
                // message that already ended), or an unknown record: skipped.
                let _ = sys::socket::recv_record(&f.file, len, false);
            }
        }
    }
}

/// A read that never blocks: `None` when it has to wait. Bytes delivered
/// are counted in the flow block (D285).
pub(crate) fn read_now(f: &FileObject, ne: &NamedEnd, length: usize) -> Option<Result<(NtStatus, Vec<u8>), NtStatus>> {
    let r = read_inner(f, ne, length);
    if let Some(Ok((_, data))) = &r
        && !data.is_empty()
        && let Some(fl) = ne.flow()
    {
        fl.consume(ne.read_dir(), data.len() as u64);
    }
    r
}

fn read_inner(f: &FileObject, ne: &NamedEnd, length: usize) -> Option<Result<(NtStatus, Vec<u8>), NtStatus>> {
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
    if length == 0 {
        return zero_length(f, ne, &mut rest);
    }
    if ne.read_message.load(Ordering::Relaxed) {
        // Message read mode: one message, or the caller's length of it.
        loop {
            if rest.is_none() {
                match pull(f, ne, &mut rest) {
                    Ok(true) => continue,
                    Ok(false) => return None,
                    Err(s) => return Some(Err(s)),
                }
            }
            let r = rest.as_mut().expect("a message");
            if r.data.len() > length || (r.data.len() == length && r.left > 0) {
                let tail = r.data.split_off(length);
                let head = std::mem::replace(&mut r.data, tail);
                return Some(Ok((NtStatus::BUFFER_OVERFLOW, head)));
            }
            if r.left == 0 {
                let data = std::mem::take(&mut r.data);
                *rest = None;
                return Some(Ok((NtStatus::SUCCESS, data)));
            }
            // The rest of the message is still in the socket.
            match pull(f, ne, &mut rest) {
                Ok(true) => {}
                Ok(false) => return None,
                Err(s) => return Some(Err(s)),
            }
        }
    }
    // Byte read mode of a message pipe: across messages (observed).
    let mut out = Vec::new();
    let mut ended = None;
    while out.len() < length {
        if rest.is_none() {
            match pull(f, ne, &mut rest) {
                Ok(true) => continue,
                Ok(false) => break,
                Err(s) => {
                    ended = Some(s);
                    break;
                }
            }
        }
        let r = rest.as_mut().expect("a message");
        let take = (length - out.len()).min(r.data.len());
        if out.is_empty() && take == r.data.len() {
            out = std::mem::take(&mut r.data);
        } else {
            out.extend(r.data.drain(..take));
        }
        if r.data.is_empty() {
            if r.left == 0 {
                *rest = None;
            } else {
                match pull(f, ne, &mut rest) {
                    Ok(true) => {}
                    Ok(false) => break,
                    Err(s) => {
                        ended = Some(s);
                        break;
                    }
                }
            }
        }
    }
    if !out.is_empty() {
        return Some(Ok((NtStatus::SUCCESS, out)));
    }
    ended.map(Err)
}

/// A zero-length read of a message pipe (D284): an empty message is taken
/// (success, 0); a message, or part of one, stays (`STATUS_BUFFER_OVERFLOW`
/// in message read mode, success in byte read mode); nothing queued waits.
fn zero_length(
    f: &FileObject,
    ne: &NamedEnd,
    rest: &mut Option<Rest>,
) -> Option<Result<(NtStatus, Vec<u8>), NtStatus>> {
    let message_mode = ne.read_message.load(Ordering::Relaxed);
    let pending = if message_mode { NtStatus::BUFFER_OVERFLOW } else { NtStatus::SUCCESS };
    loop {
        if let Some(r) = rest.as_ref() {
            if r.data.is_empty() && r.left == 0 {
                // An empty message: taken.
                *rest = None;
                if message_mode {
                    return Some(Ok((NtStatus::SUCCESS, Vec::new())));
                }
                continue;
            }
            return Some(Ok((pending, Vec::new())));
        }
        match sys::socket::record_head(&f.file) {
            Err(e) if e.kind() == ErrorKind::WouldBlock => return None,
            Err(_) | Ok(None) => return Some(Err(ne.end_status())),
            Ok(Some((1, TAG_MESSAGE))) => {
                let _ = sys::socket::recv_record(&f.file, 1, false);
                if message_mode {
                    return Some(Ok((NtStatus::SUCCESS, Vec::new())));
                }
            }
            Ok(Some((0, _))) => {
                let _ = sys::socket::recv_record(&f.file, 0, false);
                if message_mode {
                    return Some(Ok((NtStatus::SUCCESS, Vec::new())));
                }
            }
            Ok(Some((_, TAG_MESSAGE | TAG_FIRST))) => return Some(Ok((pending, Vec::new()))),
            Ok(Some(_)) => {
                // A stray continuation or abort: skipped.
                if pull(f, ne, rest).is_err() {
                    return Some(Err(ne.end_status()));
                }
                *rest = None;
            }
        }
    }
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

/// Where a write is (D285).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Start,
    Sending,
    Draining,
    Done,
}

/// A write of a named end in progress (D285): its data, how much of it is
/// in the socket, and its end in the direction's count.
#[derive(Debug)]
pub struct PipeWrite {
    data: Vec<u8>,
    phase: Phase,
    /// Payload bytes in the socket.
    pos: usize,
    /// `sent` after this write (its end).
    target: u64,
    flow: Option<Flow>,
    serial: u32,
    /// The direction's sender word is this write's (D286).
    locked: bool,
    /// When it first found the sender word taken.
    blocked_since: Option<Instant>,
    /// This process's id, the value of the sender word it holds.
    me: u32,
    /// Its caller made the checks before it began (the blocking executor).
    checked: bool,
    /// Counted in the direction's `waiters`.
    waiting: bool,
}

/// What a write needs next (D285).
#[derive(Debug)]
pub enum WriteStep {
    /// It ended: its result (the data stays with the [`PipeWrite`]).
    Done(Result<(NtStatus, u64), NtStatus>),
    /// Room in the socket (`POLLOUT` on the end's descriptor).
    Writable,
    /// The reader: wait while the shared word at `offset` of `map` holds
    /// `val` (a futex), then step again.
    Drain { map: Arc<sys::shm::SharedMap>, offset: usize, val: u32 },
    /// Try again after a while (another process holds the send lock).
    Later(Duration),
}

impl PipeWrite {
    pub fn new(data: Vec<u8>) -> PipeWrite {
        PipeWrite {
            data,
            phase: Phase::Start,
            pos: 0,
            target: 0,
            flow: None,
            serial: 0,
            locked: false,
            blocked_since: None,
            me: 0,
            checked: false,
            waiting: false,
        }
    }

    /// Every byte is in the socket (a later write of the end may send).
    pub fn fully_sent(&self) -> bool {
        matches!(self.phase, Phase::Draining | Phase::Done)
    }

    /// Has it begun sending (it holds its place in the end's order)?
    pub fn sending(&self) -> bool {
        self.phase == Phase::Sending
    }

    pub fn into_data(self) -> Vec<u8> {
        self.data
    }

    fn fragmented(&self, ne: &NamedEnd) -> bool {
        ne.message && self.data.len() > CAP
    }

    /// Leave the direction's waiters, release the sender word.
    fn settle(&mut self, dirn: usize) {
        if self.waiting {
            self.waiting = false;
            if let Some(fl) = &self.flow {
                fl.waiters(dirn, false);
            }
        }
        self.unlock(dirn);
    }

    fn unlock(&mut self, dirn: usize) {
        if self.locked {
            self.locked = false;
            if let Some(fl) = &self.flow {
                fl.release_sender(dirn, self.me);
            }
        }
    }

    /// Stop sending: the bytes not sent leave the count; a message cut in
    /// the middle is marked (its `A` record, or its serial, D285).
    fn abandon(&mut self, f: &FileObject, ne: &NamedEnd, dirn: usize, peer_gone: bool) {
        if self.phase == Phase::Sending {
            if let Some(fl) = &self.flow {
                fl.sub_sent(dirn, (self.data.len() - self.pos) as u64);
            }
            if self.fragmented(ne) && self.pos > 0 && !peer_gone {
                if let Some(fl) = &self.flow {
                    fl.cut(dirn, self.serial);
                }
                let _ = sys::socket::send_parts(&f.file, &[&[TAG_ABORT]], false);
            }
        }
        self.settle(dirn);
        self.phase = Phase::Done;
    }
}

/// The quota of the direction `ne` writes: the server's inbound quota for
/// a client, its outbound quota for a server.
fn write_quota(f: &FileObject, ne: &NamedEnd) -> u64 {
    let p = f.pipe.as_ref().expect("a pipe end");
    (if ne.server.is_some() { p.outbound_quota } else { p.inbound_quota }) as u64
}

/// The status of a write whose socket failed: the other end gone (D283's
/// `STATUS_PIPE_BROKEN` for a write that had begun, D284's disconnect).
fn send_status(ne: &NamedEnd) -> NtStatus {
    if ne.disconnected_client() { NtStatus::PIPE_DISCONNECTED } else { NtStatus::PIPE_BROKEN }
}

/// One step of a write (D285): never blocks.
pub fn write_step(f: &FileObject, w: &mut PipeWrite) -> WriteStep {
    let Some(ne) = named_of(f) else { return WriteStep::Done(Err(NtStatus::INVALID_HANDLE)) };
    let dirn = ne.write_dir();
    let len = w.data.len();
    if w.phase == Phase::Start {
        if let Some(s) = (!w.checked).then(|| fails_at_once(f, ne, true, len)).flatten() {
            w.phase = Phase::Done;
            // A request that has begun (an overlapped write that pended)
            // whose reader went ends broken, not closing (observed, D283).
            let s = if s == NtStatus::PIPE_CLOSING { NtStatus::PIPE_BROKEN } else { s };
            return WriteStep::Done(Err(s));
        }
        w.flow = ne.flow().filter(Flow::live);
        // One writer sends a message's records at a time, in every process
        // (D286): a record of another message cannot fall between them.
        if ne.message
            && let Some(fl) = &w.flow
        {
            let since = *w.blocked_since.get_or_insert_with(Instant::now);
            if w.me == 0 {
                w.me = sys::shm::host_pid_cached();
            }
            if !fl.take_sender(dirn, since, w.me) {
                return WriteStep::Later(Duration::from_millis(1));
            }
            w.locked = true;
            w.blocked_since = None;
        }
        if let Some(fl) = &w.flow {
            w.target = fl.add_sent(dirn, len as u64);
            if w.fragmented(ne) {
                w.serial = fl.next_serial(dirn);
            }
        }
        w.phase = Phase::Sending;
    }
    if w.phase == Phase::Sending {
        loop {
            let sent = if !ne.message {
                if w.pos == len {
                    break;
                }
                sys::socket::send_parts(&f.file, &[&w.data[w.pos..]], false).map(|n| (n, n))
            } else if !w.fragmented(ne) {
                if w.pos == len && len > 0 {
                    break;
                }
                sys::socket::send_parts(&f.file, &[&[TAG_MESSAGE], &w.data], false).map(|n| (n, len))
            } else if w.pos == 0 {
                let h = FirstHead::new(len as u64, w.serial).bytes();
                sys::socket::send_parts(&f.file, &[&h, &w.data[..CAP]], false).map(|n| (n, CAP))
            } else {
                if w.pos == len {
                    break;
                }
                let end = (w.pos + CAP).min(len);
                sys::socket::send_parts(&f.file, &[&[TAG_CONTINUED], &w.data[w.pos..end]], false)
                    .map(|n| (n, end - w.pos))
            };
            match sent {
                Ok((_, payload)) => {
                    w.pos += payload;
                    if ne.message && !w.fragmented(ne) {
                        break;
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => return WriteStep::Writable,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => {
                    w.abandon(f, ne, dirn, true);
                    return WriteStep::Done(Err(send_status(ne)));
                }
            }
        }
        w.unlock(dirn);
        w.phase = Phase::Draining;
    }
    if w.phase != Phase::Draining {
        return WriteStep::Done(Err(NtStatus::CANCELLED));
    }
    let done = |w: &mut PipeWrite, r: Result<(NtStatus, u64), NtStatus>| {
        w.settle(dirn);
        w.phase = Phase::Done;
        WriteStep::Done(r)
    };
    let Some(fl) = w.flow.clone() else { return done(w, Ok((NtStatus::SUCCESS, len as u64))) };
    let quota = write_quota(f, ne);
    // The fast path: it fits, nothing to wait for (D285).
    if !w.waiting && w.target.saturating_sub(fl.consumed(dirn)) <= quota {
        return done(w, Ok((NtStatus::SUCCESS, len as u64)));
    }
    // Waiting first, then the word, then the count: a read in between
    // changes the word, so the futex does not sleep (D285).
    if !w.waiting {
        w.waiting = true;
        fl.waiters(dirn, true);
    }
    let val = fl.seq(dirn);
    if w.target.saturating_sub(fl.consumed(dirn)) <= quota {
        return done(w, Ok((NtStatus::SUCCESS, len as u64)));
    }
    if !fl.live() || sys::pipe::peer_closed(&f.file).unwrap_or(false) {
        return done(w, Err(ne.end_status()));
    }
    if matches!(ne.settle(f), Some(ServerState::Disconnected | ServerState::Closed)) {
        return done(w, Err(NtStatus::PIPE_DISCONNECTED));
    }
    WriteStep::Drain { map: fl.map.clone(), offset: fl.at(dirn, F_SEQ), val }
}

/// A cancel of a write in progress (D285): what it ends with.
pub fn write_cancel(f: &FileObject, w: &mut PipeWrite) -> Result<(NtStatus, u64), NtStatus> {
    if let Some(ne) = named_of(f) {
        w.abandon(f, ne, ne.write_dir(), false);
    }
    w.phase = Phase::Done;
    Err(NtStatus::CANCELLED)
}

/// A write of a named end on the blocking executor (D285): a synchronous
/// end waits here, outside the NT-layer lock, for the socket's room and for
/// the reader; a `PIPE_NOWAIT` end writes whole what fits in the free quota
/// and else nothing (D283, D285).
pub(crate) fn write(f: &FileObject, ne: &NamedEnd, data: &[u8]) -> Result<usize, NtStatus> {
    if let Some(s) = fails_at_once(f, ne, true, data.len()) {
        return Err(s);
    }
    if data.is_empty() && !ne.message {
        return Ok(0);
    }
    let nowait = ne.nowait.load(Ordering::Relaxed) || sys::pipe::is_nonblocking(&f.file).unwrap_or(false);
    if nowait {
        let quota = write_quota(f, ne);
        let in_flight = ne.flow().filter(Flow::live).map_or(0, |fl| fl.in_flight(ne.write_dir()));
        if data.len() as u64 > quota.saturating_sub(in_flight) {
            return Ok(0);
        }
    }
    let mut w = PipeWrite::new(data.to_vec());
    w.checked = true;
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match write_step(f, &mut w) {
            WriteStep::Done(r) => return r.map(|(_, n)| n as usize),
            // It fits: the reader is not waited for.
            WriteStep::Drain { .. } if nowait => {
                w.settle(ne.write_dir());
                return Ok(data.len());
            }
            WriteStep::Drain { map, offset, val } => {
                let _ = sys::shm::futex_wait(map.u32_at(offset), val, Duration::from_millis(50));
            }
            WriteStep::Writable if nowait && Instant::now() >= deadline => {
                w.abandon(f, ne, ne.write_dir(), false);
                return Ok(0);
            }
            WriteStep::Writable => {
                let _ = sys::socket::writable(&f.file, Some(50));
            }
            WriteStep::Later(d) => std::thread::sleep(d),
        }
    }
}

/// `FlushFileBuffers` of a named write end (D285): waits, outside the
/// NT-layer lock, until the reader has read every byte or is gone.
pub(crate) fn flush(f: &FileObject, ne: &NamedEnd) -> Result<(), NtStatus> {
    let Some(fl) = ne.flow() else { return Ok(()) };
    let dirn = ne.write_dir();
    fl.waiters(dirn, true);
    let r = loop {
        let val = fl.seq(dirn);
        if !fl.live() || fl.in_flight(dirn) == 0 {
            break Ok(());
        }
        if sys::pipe::peer_closed(&f.file).unwrap_or(false) {
            break Err(ne.end_status());
        }
        let _ = sys::shm::futex_wait(fl.map.u32_at(fl.at(dirn, F_SEQ)), val, Duration::from_millis(50));
    };
    fl.waiters(dirn, false);
    r
}

/// `WriteQuotaAvailable` of a named end (D285): its direction's quota less
/// the bytes in flight.
pub(crate) fn write_quota_available(f: &FileObject, ne: &NamedEnd) -> u32 {
    let quota = write_quota(f, ne);
    let in_flight = ne.flow().filter(Flow::live).map_or(0, |fl| fl.in_flight(ne.write_dir()));
    quota.saturating_sub(in_flight).min(u32::MAX as u64) as u32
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
    let pending_empty = ne.message
        && (sys::socket::record_head(&f.file).is_ok_and(|r| matches!(r, Some((0, _)) | Some((1, TAG_MESSAGE))))
            || ne.rest.lock().unwrap_or_else(|p| p.into_inner()).is_some());
    if avail == 0 && !pending_empty && sys::pipe::peer_closed(&f.file).unwrap_or(false) {
        return Err(ne.end_status());
    }
    let held =
        ne.rest.lock().unwrap_or_else(|p| p.into_inner()).as_ref().map(|r| r.data[..r.data.len().min(room)].to_vec());
    let data = match held {
        Some(d) => d,
        None if ne.message => {
            // The payload of the first record, its header left out (D285).
            let skip = match sys::socket::record_head(&f.file) {
                Ok(Some((len, TAG_FIRST))) if len >= FIRST_HEAD => FIRST_HEAD,
                Ok(Some((len, _))) if len > 0 => 1,
                _ => 0,
            };
            let mut d = sys::socket::peek_record(&f.file, room + skip).ok().flatten().unwrap_or_default();
            d.drain(..skip.min(d.len()));
            d
        }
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
        Object::NamedPipeRoot(_) => {}
        Object::File(_) | Object::StdStream(_) | Object::NullDevice(_) | Object::CngDevice(_) | Object::Console(_) => {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    }
    let Some(wait) = FilePipeWaitForBuffer::read_from(input) else {
        return Err(NtStatus::INVALID_PARAMETER);
    };
    let timeout = wait.timeout;
    let name_len = wait.name_length as usize;
    let specified = wait.timeout_specified != 0;
    let at = FilePipeWaitForBuffer::SIZE;
    if !name_len.is_multiple_of(2) || at + name_len > input.len() {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let name: Vec<u16> =
        input[at..at + name_len].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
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

/// The ids of the instance `f` is an end of (D347): (server, client), each
/// `None` when unknown or, for the client, when none is connected.
pub(crate) fn connection_ids(
    f: &FileObject,
    ne: &NamedEnd,
    ids: crate::handles::PipeIds,
) -> (Option<u32>, Option<u32>) {
    let some = |v: u32| (v != 0).then_some(v);
    if !ne.is_server() {
        return (some(ids.server), some(ids.client));
    }
    let client = match (ne.settle(f), ne.dir.as_ref()) {
        (Some(ServerState::Connected | ServerState::Closed), Some(dir)) => some(dir.pid(ne.slot, CLIENT_PID)),
        _ => None,
    };
    (some(ids.server), client)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_header_keeps_its_wire_bytes() {
        let head = FirstHead::new(0x0102_0304_0506_0708, 0x0A0B_0C0D);
        let b = head.bytes();
        assert_eq!(b, [b'F', 8, 7, 6, 5, 4, 3, 2, 1, 0xD, 0xC, 0xB, 0xA]);
        assert_eq!(FirstHead::parse(&b), Some(head));
        assert_eq!(FirstHead::parse(&b[..12]), None, "short");
        assert_eq!(FirstHead::parse(&[0; 14]), None, "long");
    }
}
