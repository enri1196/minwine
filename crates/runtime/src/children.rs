//! The application-child bootstrap (M9 Task 13, D271): the versioned,
//! sealed metadata a parent hands its child, its codec, and its transport
//! over a `SOCK_SEQPACKET` socketpair with `SCM_RIGHTS` descriptors.
//!
//! This is the start of an application process (Task 14 launches it), not
//! the retired ring transport (D89). The child validates the whole
//! bootstrap before it builds anything ([`receive`], [`decode`]); every
//! failure drops the descriptors received so far.

use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use nt_abi::SyncKind;
use nt_layer::family::ObjId;
use nt_layer::handles::StdStream;
use nt_layer::inherit::{HandleRecord, Inherited, StdSource, kind};
use nt_layer::vfs::{NtPath, Root};

/// `MWBOOT\0\1`: the hello's magic.
const HELLO_MAGIC: [u8; 8] = *b"MWBOOT\x00\x01";
/// `MWFD`: a further batch of descriptors.
const BATCH_MAGIC: [u8; 4] = *b"MWFD";
/// `MWBOOTOK`: the child's acknowledgement.
const ACK_MAGIC: [u8; 8] = *b"MWBOOTOK";
/// `MWBOOTMD`: the metadata header.
const META_MAGIC: [u8; 8] = *b"MWBOOTMD";

/// The protocol and metadata version (D271; 2 since D328's standard
/// handles; 3 since D651's console section; 4 since D655's headless and
/// new consoles in it; 5 since D662's console flags in the process
/// section; 6 since D674's runtime data section).
pub const VERSION: u32 = 6;
const HELLO_SIZE: usize = 32;
const HEADER_SIZE: usize = 32;
/// Longest metadata accepted.
pub const MAX_METADATA: u64 = 16 << 20;
/// Most descriptors one bootstrap carries: a full handle table's worth.
pub const MAX_FDS: u32 = 2 * nt_layer::handles::HandleTable::DEFAULT_LIMIT as u32 + 2;
/// The longest command line Windows accepts, in UTF-16 units.
pub const MAX_COMMAND_LINE: usize = 32_767;
/// The longest image path, current directory or environment block taken.
const MAX_STRING: usize = 1 << 20;
const CRITICAL: u16 = 1;
/// The most runtime data a child takes: `cbReserved2` is a WORD.
pub const MAX_RUNTIME_DATA: usize = 65_535;

/// Section tags (D271).
mod tag {
    pub const PROCESS: u16 = 1;
    pub const IMAGE: u16 = 2;
    pub const COMMAND_LINE: u16 = 3;
    pub const ENVIRONMENT: u16 = 4;
    pub const CURRENT_DIRECTORY: u16 = 5;
    pub const PREFIX: u16 = 6;
    pub const STD_HANDLES: u16 = 7;
    pub const FAMILY: u16 = 8;
    pub const HANDLES: u16 = 9;
    /// The console the child attaches to (D651 item 1): the record's and
    /// the terminal's descriptor indices (`u32::MAX`: headless, D655 item
    /// 2), the record's version, the child's console process group (D654
    /// item 3) and flags (bit 0: a new console of the child's, a
    /// pseudoconsole, D655 item 4). Optional: a child without it has no
    /// console, or makes its own (`CREATE_NEW_CONSOLE`).
    pub const CONSOLE: u16 = 10;
    /// `STARTUPINFO.lpReserved2`'s bytes (D674 item 7): their count (1 to
    /// [`MAX_RUNTIME_DATA`](super::MAX_RUNTIME_DATA)) and the bytes.
    /// Optional: a child without it has an empty `RuntimeData`.
    pub const RUNTIME_DATA: u16 = 11;
    /// The optional sections.
    pub const OPTIONAL: [u16; 2] = [CONSOLE, RUNTIME_DATA];
    /// The sections every bootstrap has.
    pub const ALL: [u16; 9] =
        [PROCESS, IMAGE, COMMAND_LINE, ENVIRONMENT, CURRENT_DIRECTORY, PREFIX, STD_HANDLES, FAMILY, HANDLES];
}

/// The console a child attaches to (D651 item 1): descriptor indices of
/// the console record's memfd and of the console's terminal (`None`: a
/// headless console, D655 item 2), the child's console process group
/// (D654 item 3: its own id with `CREATE_NEW_PROCESS_GROUP`, else its
/// creator's group, or 0 on a new console), and whether the console is a
/// new one of the child's (a pseudoconsole, D655 item 4: its NULL std
/// handles get the console's, the creator's console handles name nothing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsoleSource {
    pub record_fd: u32,
    pub tty_fd: Option<u32>,
    pub group: u32,
    pub fresh: bool,
}

/// [`ConsoleSource::tty_fd`]'s encoding for a headless console.
const NO_TTY: u32 = u32::MAX;

/// The host directories of the prefix (lossless host path bytes).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prefix {
    pub drive_c: Option<Vec<u8>>,
    pub system32: Option<Vec<u8>>,
    pub work: Option<Vec<u8>>,
}

/// Everything a child starts from (D271).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bootstrap {
    pub process_id: u32,
    pub thread_id: u32,
    pub parent_process_id: u32,
    pub member: u32,
    pub creation_flags: u32,
    /// Bit 0: the initial thread starts suspended.
    pub thread_flags: u32,
    /// The child's initial `ConsoleFlags`, as its creator computed them
    /// (D654 item 2, D662 item 1: bit 0 only).
    pub console_flags: u32,
    pub image: Vec<u16>,
    pub command_line: Vec<u16>,
    pub environment: Vec<u16>,
    pub current_directory: Vec<u16>,
    pub prefix: Prefix,
    pub std_handles: [StdSource; 3],
    pub family_fd: u32,
    pub family_version: u32,
    pub handles: Vec<HandleRecord>,
    /// The creator's console, if the child attaches to it (D651).
    pub console: Option<ConsoleSource>,
    /// `STARTUPINFO.lpReserved2`'s bytes, the child's `RuntimeData` (D674
    /// item 7): `None`, or 1 to [`MAX_RUNTIME_DATA`] bytes.
    pub runtime_data: Option<Vec<u8>>,
}

/// Why a bootstrap failed.
#[derive(Debug)]
pub enum BootError {
    Io(io::Error),
    /// The peer closed before the exchange finished.
    Closed,
    /// The kernel cut a message or its descriptors.
    Truncated,
    /// The bytes do not follow D271.
    Malformed(&'static str),
    /// The child reported this NTSTATUS.
    Refused(u32),
}

impl From<io::Error> for BootError {
    fn from(e: io::Error) -> Self {
        BootError::Io(e)
    }
}

impl std::fmt::Display for BootError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BootError::Io(e) => write!(f, "bootstrap I/O: {e}"),
            BootError::Closed => f.write_str("bootstrap peer closed"),
            BootError::Truncated => f.write_str("bootstrap message truncated"),
            BootError::Malformed(w) => write!(f, "malformed bootstrap: {w}"),
            BootError::Refused(s) => write!(f, "child refused its bootstrap: {s:#010x}"),
        }
    }
}

// ----- encoding -----

#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend(v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend(v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend(v.to_le_bytes());
    }
    fn units(&mut self, s: &[u16]) {
        self.u32(s.len() as u32);
        for &u in s {
            self.u16(u);
        }
    }
    fn bytes(&mut self, s: Option<&[u8]>) {
        match s {
            Some(b) => {
                self.u32(b.len() as u32);
                self.0.extend(b);
            }
            None => self.u32(u32::MAX),
        }
    }
    fn section(&mut self, tag: u16, payload: Writer) {
        self.u16(tag);
        self.u16(CRITICAL);
        self.u32(payload.0.len() as u32);
        self.0.extend(payload.0);
        while !self.0.len().is_multiple_of(8) {
            self.0.push(0);
        }
    }
}

fn encode_record(w: &mut Writer, r: &HandleRecord) {
    let mut p = Writer::default();
    match &r.object {
        Inherited::File { fd, opened_access, share_access, mode, directory, asynchronous, path, host, event } => {
            p.u32(*fd);
            p.u32(*opened_access);
            p.u32(*share_access);
            p.u32(*mode);
            p.u32(*directory as u32 | (*asynchronous as u32) << 1);
            match path {
                NtPath::File { root, components, trailing_separator } => {
                    p.u8(match root {
                        Root::C => 0,
                        Root::Z => 1,
                    });
                    p.u8(*trailing_separator as u8);
                    p.u16(components.len() as u16);
                    for c in components {
                        p.units(&c.encode_utf16().collect::<Vec<u16>>());
                    }
                }
                // A file object never has these paths (a pipe end is kind
                // 12); the importer refuses them.
                NtPath::NullDevice | NtPath::NamedPipeRoot | NtPath::CngDevice | NtPath::Console(_) => {
                    p.u8(0xFF);
                    p.u8(0);
                    p.u16(0);
                }
            }
            match host {
                Some((i, name)) => {
                    p.u32(*i);
                    p.bytes(Some(name));
                }
                None => {
                    p.u32(u32::MAX);
                    p.bytes(None);
                }
            }
            let e = event.unwrap_or(ObjId { slot: 0, generation: 0 });
            p.u32(e.slot);
            p.u32(e.generation);
            p.u32(event.is_some() as u32);
        }
        Inherited::NullDevice => {}
        Inherited::CngDevice { mode } => p.u32(*mode),
        Inherited::StdStream(s) => p.u8(*s as u8),
        // 0 the input buffer, 1 + slot a screen buffer (D653 item 4).
        Inherited::Console { output, screen } => p.u8(if *output { 1 + *screen } else { 0 }),
        Inherited::Sync { id, name, .. } => {
            p.u32(id.slot);
            p.u32(id.generation);
            p.units(name.as_deref().unwrap_or(&[]));
        }
        Inherited::Section { fd, size, protection, file, name } => {
            p.u32(*fd);
            p.u64(*size);
            p.u32(*protection);
            p.u32(*file as u32);
            p.units(name.as_deref().unwrap_or(&[]));
        }
        Inherited::Port { id, name } => {
            p.u32(id.slot);
            p.u32(id.generation);
            p.units(name.as_deref().unwrap_or(&[]));
        }
        // D282: an anonymous pipe end.
        Inherited::Pipe {
            fd,
            opened_access,
            share_access,
            mode,
            asynchronous,
            server,
            server_reads,
            inbound_quota,
            outbound_quota,
            max_instances,
            event,
            named,
            flow,
        } => {
            p.u32(*fd);
            p.u32(*opened_access);
            p.u32(*share_access);
            p.u32(*mode);
            // D284: bit 2 a named client end, bit 3 message type, bit 4
            // message read mode; its direction field is the configuration.
            let named_bits = named.map_or(0, |(m, r, _)| 4 | (m as u32) << 3 | (r as u32) << 4);
            // D285: bit 5, the flow block's key, slot and generation follow.
            let flow_bit = if flow.is_some() { 32 } else { 0 };
            p.u32((*asynchronous as u32) << 1 | named_bits | flow_bit);
            p.u32(*server as u32);
            p.u32(named.map_or(!*server_reads as u32, |(_, _, c)| c));
            p.u32(*inbound_quota);
            p.u32(*outbound_quota);
            p.u32(*max_instances);
            let e = event.unwrap_or(ObjId { slot: 0, generation: 0 });
            p.u32(e.slot);
            p.u32(e.generation);
            p.u32(event.is_some() as u32);
            if let Some((key, slot, generation)) = flow {
                p.bytes(Some(key.as_bytes()));
                p.u32(*slot);
                p.u32(*generation);
            }
        }
    }
    w.u64(r.value);
    w.u32(r.access);
    w.u32(r.inherit as u32 | (r.protect as u32) << 1);
    w.u16(r.object.kind());
    w.u16(0);
    w.u32(p.0.len() as u32);
    w.0.extend(p.0);
}

/// The metadata bytes of `b` (D271).
pub fn encode(b: &Bootstrap) -> Vec<u8> {
    let mut body = Writer::default();
    let mut p = Writer::default();
    for v in
        [b.process_id, b.thread_id, b.parent_process_id, b.member, b.creation_flags, b.thread_flags, b.console_flags]
    {
        p.u32(v);
    }
    body.section(tag::PROCESS, p);
    for (t, s) in [
        (tag::IMAGE, &b.image),
        (tag::COMMAND_LINE, &b.command_line),
        (tag::ENVIRONMENT, &b.environment),
        (tag::CURRENT_DIRECTORY, &b.current_directory),
    ] {
        let mut p = Writer::default();
        p.units(s);
        body.section(t, p);
    }
    let mut p = Writer::default();
    for d in [&b.prefix.drive_c, &b.prefix.system32, &b.prefix.work] {
        p.bytes(d.as_deref());
    }
    body.section(tag::PREFIX, p);
    // D328: per handle a kind (0 NULL, 1 a value, 2 a host stream), a
    // reserved u32 and the value (0 unless the kind is 1).
    let mut p = Writer::default();
    for h in b.std_handles {
        let (k, v) = match h {
            StdSource::Null => (0, 0),
            StdSource::Value(v) => (1, v),
            StdSource::Host => (2, 0),
        };
        p.u32(k);
        p.u32(0);
        p.u64(v);
    }
    body.section(tag::STD_HANDLES, p);
    let mut p = Writer::default();
    p.u32(b.family_fd);
    p.u32(b.family_version);
    body.section(tag::FAMILY, p);
    let mut p = Writer::default();
    p.u32(b.handles.len() as u32);
    for r in &b.handles {
        encode_record(&mut p, r);
    }
    body.section(tag::HANDLES, p);
    if let Some(c) = b.console {
        let mut p = Writer::default();
        p.u32(c.record_fd);
        p.u32(c.tty_fd.unwrap_or(NO_TTY));
        p.u32(nt_layer::console::VERSION);
        p.u32(c.group);
        p.u32(u32::from(c.fresh));
        body.section(tag::CONSOLE, p);
    }
    if let Some(d) = &b.runtime_data {
        let mut p = Writer::default();
        p.u32(d.len() as u32);
        p.0.extend(d);
        body.section(tag::RUNTIME_DATA, p);
    }
    let mut out = Writer::default();
    out.0.extend(META_MAGIC);
    out.u16(VERSION as u16);
    out.u16(HEADER_SIZE as u16);
    out.u32(0);
    out.u64((HEADER_SIZE + body.0.len()) as u64);
    out.u32(tag::ALL.len() as u32 + b.console.is_some() as u32 + b.runtime_data.is_some() as u32);
    out.u32(0);
    out.0.extend(body.0);
    out.0
}

// ----- decoding -----

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

type R<T> = Result<T, BootError>;

fn bad(what: &'static str) -> BootError {
    BootError::Malformed(what)
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> R<&'a [u8]> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.b.len()).ok_or(bad("truncated field"))?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }
    fn u8(&mut self) -> R<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> R<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().expect("2 bytes")))
    }
    fn u32(&mut self) -> R<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("4 bytes")))
    }
    fn u64(&mut self) -> R<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().expect("8 bytes")))
    }
    fn units(&mut self, max: usize) -> R<Vec<u16>> {
        let n = self.u32()? as usize;
        if n > max {
            return Err(bad("string too long"));
        }
        let raw = self.take(n.checked_mul(2).ok_or(bad("string too long"))?)?;
        Ok(raw.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect())
    }
    fn bytes(&mut self) -> R<Option<Vec<u8>>> {
        let n = self.u32()?;
        if n == u32::MAX {
            return Ok(None);
        }
        if n as usize > MAX_STRING {
            return Err(bad("host path too long"));
        }
        Ok(Some(self.take(n as usize)?.to_vec()))
    }
    fn done(&self) -> R<()> {
        if self.at == self.b.len() { Ok(()) } else { Err(bad("trailing bytes in a section")) }
    }
}

fn decode_path(p: &mut Reader<'_>) -> R<NtPath> {
    let root = match p.u8()? {
        0 => Root::C,
        1 => Root::Z,
        _ => return Err(bad("unknown path root")),
    };
    let trailing_separator = match p.u8()? {
        0 => false,
        1 => true,
        _ => return Err(bad("bad trailing-separator flag")),
    };
    let n = p.u16()? as usize;
    let mut components = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        let units = p.units(255)?;
        let c = String::from_utf16(&units).map_err(|_| bad("path component is not valid UTF-16"))?;
        if c.is_empty() || c == "." || c == ".." || c.contains(['\\', '/', '\0']) {
            return Err(bad("invalid path component"));
        }
        components.push(c);
    }
    Ok(NtPath::File { root, components, trailing_separator })
}

fn decode_name(p: &mut Reader<'_>) -> R<Option<Vec<u16>>> {
    let n = p.units(32_767)?;
    Ok((!n.is_empty()).then_some(n))
}

fn decode_record(r: &mut Reader<'_>) -> R<HandleRecord> {
    let value = r.u64()?;
    let access = r.u32()?;
    let attrs = r.u32()?;
    let k = r.u16()?;
    if r.u16()? != 0 {
        return Err(bad("reserved field set"));
    }
    let len = r.u32()? as usize;
    let mut p = Reader { b: r.take(len)?, at: 0 };
    if attrs & !3 != 0 {
        return Err(bad("unknown handle attributes"));
    }
    // Generic rights and MAXIMUM_ALLOWED are mapped away before a handle
    // exists: a granted mask never has them.
    if access & 0xF200_0000 != 0 {
        return Err(bad("unmapped access rights"));
    }
    let object = match k {
        kind::FILE => {
            let fd = p.u32()?;
            let (opened_access, share_access, mode, flags) = (p.u32()?, p.u32()?, p.u32()?, p.u32()?);
            if flags & !3 != 0 {
                return Err(bad("unknown file flags"));
            }
            let path = decode_path(&mut p)?;
            let host_fd = p.u32()?;
            let host_name = p.bytes()?;
            let host = match (host_fd, host_name) {
                (u32::MAX, None) => None,
                (i, Some(name)) if i != u32::MAX && !name.is_empty() => Some((i, name)),
                _ => return Err(bad("inconsistent host name")),
            };
            let id = ObjId { slot: p.u32()?, generation: p.u32()? };
            let event = match p.u32()? {
                0 if id == (ObjId { slot: 0, generation: 0 }) => None,
                1 => Some(id),
                _ => return Err(bad("bad event flag")),
            };
            let asynchronous = flags & 2 != 0;
            if asynchronous != event.is_some() {
                return Err(bad("an asynchronous file carries exactly one event"));
            }
            Inherited::File {
                fd,
                opened_access,
                share_access,
                mode,
                directory: flags & 1 != 0,
                asynchronous,
                path,
                host,
                event,
            }
        }
        kind::NULL_DEVICE => Inherited::NullDevice,
        kind::CNG_DEVICE => {
            let mode = p.u32()?;
            if mode & !0x30 != 0 {
                return Err(bad("unknown CNG device options"));
            }
            Inherited::CngDevice { mode }
        }
        kind::CONSOLE => match p.u8()? {
            0 => Inherited::Console { output: false, screen: 0 },
            v if usize::from(v) <= nt_layer::console::MAX_SCREENS => Inherited::Console { output: true, screen: v - 1 },
            _ => return Err(bad("unknown console buffer")),
        },
        kind::STD_STREAM => Inherited::StdStream(match p.u8()? {
            0 => StdStream::Stdin,
            1 => StdStream::Stdout,
            2 => StdStream::Stderr,
            _ => return Err(bad("unknown std stream")),
        }),
        kind::EVENT | kind::MUTANT | kind::SEMAPHORE | kind::TIMER => {
            let kind = match k {
                kind::EVENT => SyncKind::Event,
                kind::MUTANT => SyncKind::Mutant,
                kind::TIMER => SyncKind::Timer,
                _ => SyncKind::Semaphore,
            };
            let id = ObjId { slot: p.u32()?, generation: p.u32()? };
            Inherited::Sync { kind, id, name: decode_name(&mut p)? }
        }
        kind::SECTION => {
            let fd = p.u32()?;
            let size = p.u64()?;
            let protection = p.u32()?;
            let file = match p.u32()? {
                0 => false,
                1 => true,
                _ => return Err(bad("bad section flags")),
            };
            Inherited::Section { fd, size, protection, file, name: decode_name(&mut p)? }
        }
        kind::IO_COMPLETION => {
            let id = ObjId { slot: p.u32()?, generation: p.u32()? };
            Inherited::Port { id, name: decode_name(&mut p)? }
        }
        kind::PIPE => {
            let fd = p.u32()?;
            let (opened_access, share_access, mode, flags) = (p.u32()?, p.u32()?, p.u32()?, p.u32()?);
            if flags & !(2 | 4 | 8 | 16 | 32) != 0 || (flags & 4 == 0 && flags & (8 | 16 | 32) != 0) {
                return Err(bad("unknown pipe flags"));
            }
            let flag = |v: u32, what: &'static str| match v {
                0 => Ok(false),
                1 => Ok(true),
                _ => Err(bad(what)),
            };
            let server = flag(p.u32()?, "bad pipe end")?;
            let direction = p.u32()?;
            let named = if flags & 4 != 0 {
                // A named end transfers only as a client (D284).
                if server || direction > 2 || (flags & 8 == 0 && flags & 16 != 0) {
                    return Err(bad("bad named pipe end"));
                }
                Some((flags & 8 != 0, flags & 16 != 0, direction))
            } else {
                None
            };
            let server_reads = match named {
                Some((_, _, c)) => c != 1,
                None => !flag(direction, "bad pipe direction")?,
            };
            let (inbound_quota, outbound_quota, max_instances) = (p.u32()?, p.u32()?, p.u32()?);
            // A quota may be 0 (D283); an instance has at least one.
            if max_instances == 0 {
                return Err(bad("bad pipe instances"));
            }
            let id = ObjId { slot: p.u32()?, generation: p.u32()? };
            let event = match p.u32()? {
                0 if id == (ObjId { slot: 0, generation: 0 }) => None,
                1 => Some(id),
                _ => return Err(bad("bad event flag")),
            };
            let asynchronous = flags & 2 != 0;
            if asynchronous != event.is_some() {
                return Err(bad("an asynchronous pipe end carries exactly one event"));
            }
            let flow = if flags & 32 != 0 {
                let key = p.bytes()?.ok_or(bad("a flow block without its key"))?;
                let key = String::from_utf8(key).map_err(|_| bad("a bad flow key"))?;
                if key.len() != 32 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(bad("a bad flow key"));
                }
                let (slot, generation) = (p.u32()?, p.u32()?);
                if generation == 0 {
                    return Err(bad("a bad flow generation"));
                }
                Some((key, slot, generation))
            } else {
                None
            };
            Inherited::Pipe {
                fd,
                opened_access,
                share_access,
                mode,
                asynchronous,
                server,
                server_reads,
                inbound_quota,
                outbound_quota,
                max_instances,
                event,
                named,
                flow,
            }
        }
        kind::PROCESS | kind::THREAD => {
            return Err(bad("a record kind version 1 does not transfer"));
        }
        _ => return Err(bad("unknown record kind")),
    };
    p.done()?;
    Ok(HandleRecord { value, access, inherit: attrs & 1 != 0, protect: attrs & 2 != 0, object })
}

/// Decode and validate metadata for a bootstrap of `fd_count` descriptors
/// (D271). Nothing is created; every inconsistency is an error.
pub fn decode(bytes: &[u8], fd_count: u32) -> R<Bootstrap> {
    if bytes.len() < HEADER_SIZE {
        return Err(bad("short header"));
    }
    let mut h = Reader { b: &bytes[..HEADER_SIZE], at: 0 };
    if h.take(8)? != META_MAGIC {
        return Err(bad("not bootstrap metadata"));
    }
    if h.u16()? as u32 != VERSION {
        return Err(bad("unsupported metadata version"));
    }
    if h.u16()? as usize != HEADER_SIZE || h.u32()? != 0 {
        return Err(bad("bad header"));
    }
    if h.u64()? != bytes.len() as u64 {
        return Err(bad("length does not match"));
    }
    let count = h.u32()?;
    if h.u32()? != 0 {
        return Err(bad("bad header"));
    }
    let mut r = Reader { b: bytes, at: HEADER_SIZE };
    let mut b = Bootstrap::default();
    let mut seen: Vec<u16> = Vec::new();
    for _ in 0..count {
        let t = r.u16()?;
        let flags = r.u16()?;
        let len = r.u32()? as usize;
        let payload = r.take(len)?;
        let pad = (8 - r.at % 8) % 8;
        if r.take(pad)?.iter().any(|&x| x != 0) {
            return Err(bad("nonzero padding"));
        }
        if flags & !CRITICAL != 0 {
            return Err(bad("unknown section flags"));
        }
        if !tag::ALL.contains(&t) && !tag::OPTIONAL.contains(&t) {
            if flags & CRITICAL != 0 {
                return Err(bad("unknown critical section"));
            }
            continue;
        }
        if flags & CRITICAL == 0 {
            return Err(bad("a known section without its critical flag"));
        }
        if seen.contains(&t) {
            return Err(bad("repeated section"));
        }
        seen.push(t);
        let mut p = Reader { b: payload, at: 0 };
        match t {
            tag::PROCESS => {
                b.process_id = p.u32()?;
                b.thread_id = p.u32()?;
                b.parent_process_id = p.u32()?;
                b.member = p.u32()?;
                b.creation_flags = p.u32()?;
                b.thread_flags = p.u32()?;
                b.console_flags = p.u32()?;
                let id_ok = |v: u32| v >= 8 && v.is_multiple_of(4);
                if !id_ok(b.process_id) || !id_ok(b.thread_id) || b.process_id == b.thread_id {
                    return Err(bad("invalid process or thread id"));
                }
                if b.thread_flags & !1 != 0 {
                    return Err(bad("unknown thread flags"));
                }
                if b.console_flags & !nt_types::abi::RtlUserProcessParameters::CONSOLE_IGNORE_CTRL_C != 0 {
                    return Err(bad("unknown console flags"));
                }
            }
            tag::IMAGE => b.image = p.units(MAX_STRING)?,
            tag::COMMAND_LINE => b.command_line = p.units(MAX_COMMAND_LINE)?,
            tag::ENVIRONMENT => b.environment = p.units(MAX_STRING)?,
            tag::CURRENT_DIRECTORY => b.current_directory = p.units(MAX_STRING)?,
            tag::PREFIX => {
                b.prefix = Prefix { drive_c: p.bytes()?, system32: p.bytes()?, work: p.bytes()? };
                if b.prefix.drive_c.is_none() {
                    return Err(bad("no drive_c"));
                }
            }
            tag::STD_HANDLES => {
                for h in &mut b.std_handles {
                    let (k, reserved, v) = (p.u32()?, p.u32()?, p.u64()?);
                    *h = match (k, v) {
                        _ if reserved != 0 => return Err(bad("bad standard handle")),
                        (0, 0) => StdSource::Null,
                        (1, v) if v != 0 => StdSource::Value(v),
                        (2, 0) => StdSource::Host,
                        _ => return Err(bad("bad standard handle")),
                    };
                }
            }
            tag::FAMILY => {
                b.family_fd = p.u32()?;
                b.family_version = p.u32()?;
            }
            tag::CONSOLE => {
                let (record_fd, tty_fd) = (p.u32()?, p.u32()?);
                if p.u32()? != nt_layer::console::VERSION {
                    return Err(bad("unsupported console record version"));
                }
                let group = p.u32()?;
                let flags = p.u32()?;
                if flags & !1 != 0 {
                    return Err(bad("unknown console flags"));
                }
                let tty_fd = (tty_fd != NO_TTY).then_some(tty_fd);
                b.console = Some(ConsoleSource { record_fd, tty_fd, group, fresh: flags & 1 != 0 });
            }
            tag::RUNTIME_DATA => {
                let n = p.u32()? as usize;
                if n == 0 || n > MAX_RUNTIME_DATA {
                    return Err(bad("bad runtime data length"));
                }
                b.runtime_data = Some(p.take(n)?.to_vec());
            }
            tag::HANDLES => {
                let n = p.u32()? as usize;
                if n > nt_layer::handles::HandleTable::DEFAULT_LIMIT {
                    return Err(bad("too many handles"));
                }
                for _ in 0..n {
                    b.handles.push(decode_record(&mut p)?);
                }
            }
            _ => unreachable!("known tags only"),
        }
        p.done()?;
    }
    r.done()?;
    if tag::ALL.iter().any(|t| !seen.contains(t)) {
        return Err(bad("a required section is missing"));
    }
    if b.environment.len() < 2 || b.environment[b.environment.len() - 2..] != [0, 0] {
        return Err(bad("the environment block is not double-NUL terminated"));
    }
    validate_references(&b, fd_count)?;
    Ok(b)
}

/// Handle values and descriptor indices: values unique, multiples of 4 and
/// at least 4; the arena at index 1; every record index in range; one
/// object per index (D271, D274).
fn validate_references(b: &Bootstrap, fd_count: u32) -> R<()> {
    if b.family_fd != 1 || !(2..=MAX_FDS).contains(&fd_count) {
        return Err(bad("bad descriptor table"));
    }
    if b.family_version != nt_layer::family::VERSION {
        return Err(bad("unsupported arena version"));
    }
    let mut values = std::collections::HashSet::new();
    let mut by_fd: std::collections::HashMap<u32, &Inherited> = std::collections::HashMap::new();
    let mut used = vec![false; fd_count as usize];
    used[0] = true;
    used[1] = true;
    // The console's two descriptors are their own (D651).
    if let Some(c) = b.console {
        for i in std::iter::once(c.record_fd).chain(c.tty_fd) {
            if i < 2 || i >= fd_count || used[i as usize] {
                return Err(bad("bad console descriptor"));
            }
            used[i as usize] = true;
        }
    }
    for r in &b.handles {
        if r.value < 4 || !r.value.is_multiple_of(4) || r.value > u32::MAX as u64 || !values.insert(r.value) {
            return Err(bad("bad or repeated handle value"));
        }
        for i in r.object.fds() {
            if i < 2 || i >= fd_count {
                return Err(bad("descriptor index out of range"));
            }
            if b.console.is_some_and(|c| i == c.record_fd || Some(i) == c.tty_fd) {
                return Err(bad("a record names a console descriptor"));
            }
            match by_fd.get(&i) {
                // Two handles to one object: the records must agree.
                Some(o) if **o != r.object => return Err(bad("one descriptor names two objects")),
                _ => {}
            }
            by_fd.insert(i, &r.object);
            used[i as usize] = true;
        }
    }
    if used.iter().any(|u| !u) {
        return Err(bad("a descriptor no record names"));
    }
    // A standard handle's value may name nothing in the child (D328).
    Ok(())
}

// ----- transport -----

/// Send `b` with `fds` (descriptor indices 1, 2, ...): seals the metadata
/// in a memfd (index 0), then sends the hello and as many batches as the
/// descriptors need. The descriptors stay open here.
pub fn send(sock: BorrowedFd<'_>, b: &Bootstrap, fds: &[BorrowedFd<'_>]) -> R<()> {
    let meta = encode(b);
    let memfd = sys::fd::sealed_memfd("minwine-bootstrap", &meta)?;
    let total = fds.len() as u32 + 1;
    let mut all: Vec<BorrowedFd<'_>> = Vec::with_capacity(total as usize);
    all.push(memfd.as_fd());
    all.extend_from_slice(fds);
    let mut hello = Vec::with_capacity(HELLO_SIZE);
    hello.extend(HELLO_MAGIC);
    hello.extend(VERSION.to_le_bytes());
    hello.extend(total.to_le_bytes());
    hello.extend((meta.len() as u64).to_le_bytes());
    hello.extend(0u64.to_le_bytes());
    let mut chunks = all.chunks(sys::fd::MAX_FDS_PER_MESSAGE);
    sys::fd::send_with_fds(sock, &hello, chunks.next().unwrap_or(&[]))?;
    for chunk in chunks {
        let mut batch = BATCH_MAGIC.to_vec();
        batch.extend((chunk.len() as u32).to_le_bytes());
        sys::fd::send_with_fds(sock, &batch, chunk)?;
    }
    Ok(())
}

/// Receive and validate a bootstrap: the metadata and every descriptor by
/// index (index 0, the metadata memfd, already consumed). An error drops
/// whatever arrived.
pub fn receive(sock: BorrowedFd<'_>) -> R<(Bootstrap, Vec<Option<OwnedFd>>)> {
    let mut buf = [0u8; HELLO_SIZE + 1];
    let r = sys::fd::recv_with_fds(sock, &mut buf)?;
    if r.len == 0 && r.fds.is_empty() {
        return Err(BootError::Closed);
    }
    if r.truncated {
        return Err(BootError::Truncated);
    }
    if r.len != HELLO_SIZE || buf[..8] != HELLO_MAGIC {
        return Err(bad("not a bootstrap hello"));
    }
    let word = |at: usize| u32::from_le_bytes(buf[at..at + 4].try_into().expect("4 bytes"));
    if word(8) != VERSION {
        return Err(bad("unsupported protocol version"));
    }
    let total = word(12);
    let meta_len = u64::from_le_bytes(buf[16..24].try_into().expect("8 bytes"));
    if buf[24..32] != [0; 8] || !(2..=MAX_FDS).contains(&total) || meta_len > MAX_METADATA {
        return Err(bad("bad hello"));
    }
    let mut fds: Vec<OwnedFd> = r.fds;
    while (fds.len() as u32) < total {
        let mut batch = [0u8; 9];
        let r = sys::fd::recv_with_fds(sock, &mut batch)?;
        if r.len == 0 && r.fds.is_empty() {
            return Err(BootError::Closed);
        }
        if r.truncated {
            return Err(BootError::Truncated);
        }
        let n = u32::from_le_bytes(batch[4..8].try_into().expect("4 bytes"));
        if r.len != 8 || batch[..4] != BATCH_MAGIC || n as usize != r.fds.len() || n == 0 {
            return Err(bad("bad descriptor batch"));
        }
        fds.extend(r.fds);
    }
    if fds.len() as u32 != total {
        return Err(bad("more descriptors than announced"));
    }
    let meta = sys::fd::read_sealed(fds[0].as_fd(), meta_len, MAX_METADATA)
        .map_err(|_| bad("the metadata is not a sealed memfd of the announced length"))?;
    let b = decode(&meta, total)?;
    let mut fds: Vec<Option<OwnedFd>> = fds.into_iter().map(Some).collect();
    fds[0] = None;
    Ok((b, fds))
}

/// The child's answer: 0 for success, else the NTSTATUS that ended it.
pub fn ack(sock: BorrowedFd<'_>, status: u32) -> io::Result<()> {
    let mut m = ACK_MAGIC.to_vec();
    m.extend(status.to_le_bytes());
    m.extend(0u32.to_le_bytes());
    sys::fd::send_with_fds(sock, &m, &[])
}

/// The parent waits for the child's answer.
pub fn wait_ack(sock: BorrowedFd<'_>) -> R<()> {
    let mut buf = [0u8; 17];
    let r = sys::fd::recv_with_fds(sock, &mut buf)?;
    if r.len == 0 && r.fds.is_empty() {
        return Err(BootError::Closed);
    }
    if r.truncated || !r.fds.is_empty() || r.len != 16 || buf[..8] != ACK_MAGIC {
        return Err(bad("bad acknowledgement"));
    }
    match u32::from_le_bytes(buf[8..12].try_into().expect("4 bytes")) {
        0 => Ok(()),
        s => Err(BootError::Refused(s)),
    }
}

// ----- the child's NT layer -----

/// The child's NT layer from its bootstrap (D271): the prefix's roots, the
/// family it was reserved in (descriptor 1), its ids and its inherited
/// handles at their values. Consumes the descriptors it uses.
pub fn nt_layer(
    b: &Bootstrap,
    fds: &mut [Option<OwnedFd>],
    streams: nt_layer::Streams,
    system: nt_layer::SystemInfo,
) -> Result<nt_layer::NtLayer, nt_types::NtStatus> {
    use std::os::unix::ffi::OsStrExt;
    let bad = nt_types::NtStatus::INVALID_PARAMETER;
    let path = |p: &Option<Vec<u8>>| p.as_ref().map(|v| std::path::PathBuf::from(std::ffi::OsStr::from_bytes(v)));
    let drive_c = path(&b.prefix.drive_c).ok_or(bad)?;
    let (system32, work) = (path(&b.prefix.system32), path(&b.prefix.work));
    let vfs = nt_layer::Vfs::new(&nt_layer::Roots {
        drive_c: &drive_c,
        system32: system32.as_deref(),
        work: work.as_deref(),
    })
    .map_err(|_| nt_types::NtStatus::OBJECT_PATH_NOT_FOUND)?;
    let arena = fds.get_mut(b.family_fd as usize).and_then(Option::take).ok_or(bad)?;
    let family = std::sync::Arc::new(nt_layer::family::Family::attach(arena, b.member)?);
    let mut take = |i: u32| fds.get_mut(i as usize).and_then(Option::take).ok_or(bad);
    let console = match b.console {
        Some(c) => Some(nt_layer::inherit::ChildConsole {
            record: take(c.record_fd)?,
            tty: c.tty_fd.map(&mut take).transpose()?,
            group: c.group,
            fresh: c.fresh,
        }),
        None => None,
    };
    nt_layer::NtLayer::new_child(
        streams,
        vfs,
        system,
        (b.process_id, b.thread_id),
        family,
        &b.handles,
        fds,
        b.std_handles,
        console,
    )
}

/// The child's console at its start (D655 items 1 and 4), after its NT
/// layer: on a pseudoconsole (a new console of its own) the titles become
/// its image path and each NULL std handle gets the console's; with
/// `CREATE_NEW_CONSOLE` or `CREATE_NO_WINDOW` it makes a new console of its
/// own (headless unless a terminal command is set), as its first process,
/// and the same follows. Its console process group: its own id with
/// `CREATE_NEW_PROCESS_GROUP`, else 0 on a console of its own.
pub fn start_console(b: &Bootstrap, nt: &mut nt_layer::NtLayer) -> Result<(), nt_types::NtStatus> {
    let flags = b.creation_flags;
    let fresh = match b.console {
        Some(c) => c.fresh,
        None => {
            nt.set_console_group(crate::launch::console_group(flags, b.process_id, 0));
            if !crate::launch::new_console(flags) {
                return Ok(());
            }
            nt.new_console(&b.image, crate::launch::new_console_without_window(flags))?;
            true
        }
    };
    if fresh {
        if let Some(c) = nt.console() {
            c.claim_title(&b.image);
        }
        nt.fill_null_std_handles()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
