//! The on-disk format, version 1 (`docs/registry.md`, D304): checkpoint,
//! journal header and journal records, little-endian, each checked by
//! CRC-32C.

use crate::crc::crc32c;
use crate::tree::{BootId, KeyId, KeyParts, Marks, Op, Tree, Value};
use crate::{Error, HiveKind, limits};

/// The version written; version 1 (Task 18) is still read (D305).
pub const VERSION: u32 = 2;
pub const HIVE_MAGIC: &[u8; 8] = b"MWREGHIV";
pub const LOG_MAGIC: &[u8; 8] = b"MWREGLOG";
/// The journal header's size; records start here.
pub const LOG_HEADER: u64 = 64;
/// A record's fixed part.
pub const RECORD_HEADER: usize = 44;

const OP_CREATE_KEY: u8 = 1;
const OP_DELETE_KEY: u8 = 2;
const OP_RENAME_KEY: u8 = 3;
const OP_SET_VALUE: u8 = 4;
const OP_DELETE_VALUE: u8 = 5;
const OP_SET_LAST_WRITE: u8 = 6;
const OP_SET_USER_FLAGS: u8 = 7;
const OP_SET_SECURITY: u8 = 8;
const OP_SEED_LEVEL: u8 = 9;
const OP_SET_CONTROL_FLAGS: u8 = 10;

/// Little-endian output.
#[derive(Debug, Default)]
pub struct Out(pub Vec<u8>);

impl Out {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn raw(&mut self, v: &[u8]) {
        self.0.extend_from_slice(v);
    }
    /// A name: a u16 count of units, then the units.
    fn str16(&mut self, s: &[u16]) {
        self.u16(s.len() as u16);
        for &c in s {
            self.u16(c);
        }
    }
    fn opt_str16(&mut self, s: Option<&[u16]>) {
        match s {
            Some(s) => {
                self.u8(1);
                self.str16(s);
            }
            None => self.u8(0),
        }
    }
    /// Bytes: a u32 length, then the bytes.
    fn bytes(&mut self, b: &[u8]) {
        self.u32(b.len() as u32);
        self.raw(b);
    }
    fn opt_bytes(&mut self, b: Option<&[u8]>) {
        match b {
            Some(b) => {
                self.u8(1);
                self.bytes(b);
            }
            None => self.u8(0),
        }
    }
}

/// Little-endian input; running out is corruption.
#[derive(Debug)]
pub struct In<'a> {
    b: &'a [u8],
    pos: usize,
    what: &'static str,
}

impl<'a> In<'a> {
    pub fn new(b: &'a [u8], what: &'static str) -> In<'a> {
        In { b, pos: 0, what }
    }
    fn bad(&self) -> Error {
        Error::Corrupt(format!("{}: malformed at byte {}", self.what, self.pos))
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.b.len()).ok_or_else(|| self.bad())?;
        let s = &self.b[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().expect("2")))
    }
    fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("4")))
    }
    fn u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().expect("8")))
    }
    fn boot(&mut self) -> Result<BootId, Error> {
        Ok(self.take(16)?.try_into().expect("16"))
    }
    fn str16(&mut self) -> Result<Vec<u16>, Error> {
        let n = self.u16()? as usize;
        let raw = self.take(n * 2)?;
        Ok(raw.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect())
    }
    fn opt_str16(&mut self) -> Result<Option<Vec<u16>>, Error> {
        match self.u8()? {
            0 => Ok(None),
            1 => self.str16().map(Some),
            _ => Err(self.bad()),
        }
    }
    fn bytes(&mut self, max: usize) -> Result<Vec<u8>, Error> {
        let n = self.u32()? as usize;
        if n > max {
            return Err(self.bad());
        }
        Ok(self.take(n)?.to_vec())
    }
    fn opt_bytes(&mut self, max: usize) -> Result<Option<Vec<u8>>, Error> {
        match self.u8()? {
            0 => Ok(None),
            1 => self.bytes(max).map(Some),
            _ => Err(self.bad()),
        }
    }
    fn done(&self) -> Result<(), Error> {
        if self.pos == self.b.len() { Ok(()) } else { Err(self.bad()) }
    }
}

// ---------------------------------------------------------------- records

fn put_op(o: &mut Out, op: &Op) {
    match op {
        Op::CreateKey { id, parent, name, class, flags } => {
            o.u8(OP_CREATE_KEY);
            o.u64(*id);
            o.u64(*parent);
            o.u32(*flags);
            o.str16(name);
            o.opt_str16(class.as_deref());
        }
        Op::DeleteKey { id } => {
            o.u8(OP_DELETE_KEY);
            o.u64(*id);
        }
        Op::RenameKey { id, name } => {
            o.u8(OP_RENAME_KEY);
            o.u64(*id);
            o.str16(name);
        }
        Op::SetValue { key, name, ty, data } => {
            o.u8(OP_SET_VALUE);
            o.u64(*key);
            o.str16(name);
            o.u32(*ty);
            o.bytes(data);
        }
        Op::DeleteValue { key, name } => {
            o.u8(OP_DELETE_VALUE);
            o.u64(*key);
            o.str16(name);
        }
        Op::SetLastWrite { key, time } => {
            o.u8(OP_SET_LAST_WRITE);
            o.u64(*key);
            o.u64(*time);
        }
        Op::SetUserFlags { key, flags } => {
            o.u8(OP_SET_USER_FLAGS);
            o.u64(*key);
            o.u32(*flags);
        }
        Op::SetSecurity { key, security } => {
            o.u8(OP_SET_SECURITY);
            o.u64(*key);
            o.opt_bytes(security.as_deref());
        }
        Op::SeedLevel { level } => {
            o.u8(OP_SEED_LEVEL);
            o.u32(*level);
        }
        Op::SetControlFlags { key, flags } => {
            o.u8(OP_SET_CONTROL_FLAGS);
            o.u64(*key);
            o.u32(*flags);
        }
    }
}

fn get_op(i: &mut In<'_>) -> Result<Op, Error> {
    Ok(match i.u8()? {
        OP_CREATE_KEY => {
            let id = i.u64()?;
            let parent = i.u64()?;
            let flags = i.u32()?;
            Op::CreateKey { id, parent, flags, name: i.str16()?, class: i.opt_str16()? }
        }
        OP_DELETE_KEY => Op::DeleteKey { id: i.u64()? },
        OP_RENAME_KEY => Op::RenameKey { id: i.u64()?, name: i.str16()? },
        OP_SET_VALUE => {
            let key = i.u64()?;
            let name = i.str16()?;
            let ty = i.u32()?;
            Op::SetValue { key, name, ty, data: i.bytes(limits::VALUE_DATA)? }
        }
        OP_DELETE_VALUE => Op::DeleteValue { key: i.u64()?, name: i.str16()? },
        OP_SET_LAST_WRITE => Op::SetLastWrite { key: i.u64()?, time: i.u64()? },
        OP_SET_USER_FLAGS => Op::SetUserFlags { key: i.u64()?, flags: i.u32()? },
        OP_SET_SECURITY => Op::SetSecurity { key: i.u64()?, security: i.opt_bytes(limits::SECURITY)? },
        OP_SEED_LEVEL => Op::SeedLevel { level: i.u32()? },
        OP_SET_CONTROL_FLAGS => Op::SetControlFlags { key: i.u64()?, flags: i.u32()? },
        _ => return Err(i.bad()),
    })
}

/// A journal record: one commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub seq: u64,
    pub boot: BootId,
    pub time: u64,
    pub ops: Vec<Op>,
}

impl Record {
    /// Its bytes; `None` if it is larger than [`limits::RECORD`].
    pub fn encode(&self) -> Option<Vec<u8>> {
        let mut o = Out(Vec::with_capacity(RECORD_HEADER + 64));
        o.u32(0); // length
        o.u32(0); // crc
        o.u64(self.seq);
        o.raw(&self.boot);
        o.u64(self.time);
        o.u32(self.ops.len() as u32);
        for op in &self.ops {
            put_op(&mut o, op);
        }
        if o.0.len() > limits::RECORD {
            return None;
        }
        let len = o.0.len() as u32;
        o.0[0..4].copy_from_slice(&len.to_le_bytes());
        let crc = crc32c(&o.0[8..]);
        o.0[4..8].copy_from_slice(&crc.to_le_bytes());
        Some(o.0)
    }
}

/// What starts at an offset of a journal.
#[derive(Debug)]
pub enum Next {
    /// A whole, valid record, `len` bytes.
    Record(Record, u64),
    /// Nothing more: the file ends here.
    End,
    /// Something that is not a valid record (short, past the end, a bad
    /// length or checksum): torn or corrupt, by where it is (D304).
    Bad(&'static str),
}

/// The record at `off` of `log` (the whole journal file's bytes).
pub fn next_record(log: &[u8], off: u64) -> Result<Next, Error> {
    let off = off as usize;
    let rest = &log[off.min(log.len())..];
    if rest.is_empty() {
        return Ok(Next::End);
    }
    if rest.len() < RECORD_HEADER {
        return Ok(Next::Bad("a short record"));
    }
    let len = u32::from_le_bytes(rest[0..4].try_into().expect("4")) as usize;
    if !(RECORD_HEADER..=limits::RECORD).contains(&len) {
        return Ok(Next::Bad("a bad record length"));
    }
    if len > rest.len() {
        return Ok(Next::Bad("a record past the end of the file"));
    }
    let crc = u32::from_le_bytes(rest[4..8].try_into().expect("4"));
    if crc32c(&rest[8..len]) != crc {
        return Ok(Next::Bad("a record checksum"));
    }
    // From here the bytes are what a writer meant: a decoding failure is
    // corruption wherever it is.
    let mut i = In::new(&rest[8..len], "journal record");
    let seq = i.u64()?;
    let boot = i.boot()?;
    let time = i.u64()?;
    let count = i.u32()? as usize;
    let mut ops = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
        ops.push(get_op(&mut i)?);
    }
    i.done()?;
    Ok(Next::Record(Record { seq, boot, time, ops }, len as u64))
}

// ---------------------------------------------------------- journal header

/// The journal header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogHeader {
    pub kind: HiveKind,
    pub hive_id: [u8; 16],
    /// The checkpoint's sequence this journal continues.
    pub base_seq: u64,
    /// The journal's length at its last flush: everything before it is on
    /// stable storage (D304).
    pub durable_len: u64,
}

impl LogHeader {
    pub fn encode(&self) -> [u8; LOG_HEADER as usize] {
        let mut o = Out(Vec::with_capacity(LOG_HEADER as usize));
        o.raw(LOG_MAGIC);
        o.u32(VERSION);
        o.u32(self.kind as u32);
        o.raw(&self.hive_id);
        o.u64(self.base_seq);
        o.u64(self.durable_len);
        o.raw(&[0; 12]);
        let crc = crc32c(&o.0);
        o.u32(crc);
        o.0.try_into().expect("64 bytes")
    }

    pub fn decode(b: &[u8]) -> Result<LogHeader, Error> {
        let bad = |m: &str| Error::Corrupt(format!("journal header: {m}"));
        if b.len() < LOG_HEADER as usize {
            return Err(bad("short"));
        }
        let h = &b[..LOG_HEADER as usize];
        if &h[0..8] != LOG_MAGIC {
            return Err(bad("magic"));
        }
        if crc32c(&h[..60]) != u32::from_le_bytes(h[60..64].try_into().expect("4")) {
            return Err(bad("checksum"));
        }
        let mut i = In::new(&h[8..60], "journal header");
        if !(1..=VERSION).contains(&i.u32()?) {
            return Err(bad("version"));
        }
        let kind = HiveKind::from_u32(i.u32()?).ok_or_else(|| bad("hive kind"))?;
        let hive_id = i.boot()?;
        let base_seq = i.u64()?;
        let durable_len = i.u64()?;
        Ok(LogHeader { kind, hive_id, base_seq, durable_len })
    }
}

// --------------------------------------------------------------- checkpoint

/// A checkpoint's header fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub kind: HiveKind,
    pub hive_id: [u8; 16],
    /// The last record it contains.
    pub seq: u64,
    /// The boot it was written in: the volatile keys it holds are that boot's.
    pub boot: BootId,
    /// Where the hive is mounted (`\REGISTRY\MACHINE`, ...).
    pub identity: Vec<u16>,
}

/// The bytes [`checkpoint_hive_id`] needs.
pub const CHECKPOINT_ID_END: usize = 32;

/// The hive id of a checkpoint that starts with `b`: a hive kind's file,
/// checked no further than its magic, version and kind.
pub fn checkpoint_hive_id(b: &[u8; CHECKPOINT_ID_END], kind: HiveKind) -> Option<[u8; 16]> {
    if &b[..8] != HIVE_MAGIC {
        return None;
    }
    let mut i = In::new(&b[8..], "checkpoint");
    let known = (1..=VERSION).contains(&i.u32().ok()?) && i.u32().ok()? == kind as u32;
    known.then(|| i.boot().ok()).flatten()
}

/// A checkpoint's bytes.
pub fn encode_checkpoint(c: &Checkpoint, tree: &Tree) -> Vec<u8> {
    let mut o = Out(Vec::new());
    o.raw(HIVE_MAGIC);
    o.u32(VERSION);
    o.u32(c.kind as u32);
    o.raw(&c.hive_id);
    o.u64(c.seq);
    o.u64(tree.next_id());
    o.raw(&c.boot);
    o.u32(tree.seed_level());
    o.u32(tree.key_count() as u32);
    o.str16(&c.identity);
    for k in tree.preorder() {
        o.u64(k.id());
        o.u64(k.parent());
        o.u32(k.flags());
        o.raw(&k.boot());
        o.u64(k.last_write());
        o.u32(k.user_flags());
        o.u32(k.control_flags());
        let m = k.marks();
        o.u32(m.subkey_name);
        o.u32(m.subkey_class);
        o.u32(m.value_name);
        o.u32(m.value_data);
        o.str16(k.name());
        o.opt_str16(k.class());
        o.opt_bytes(k.security());
        o.u32(k.values().len() as u32);
        for v in k.values() {
            o.str16(&v.name);
            o.u32(v.ty);
            o.bytes(&v.data);
        }
    }
    let crc = crc32c(&o.0);
    o.u32(crc);
    o.0
}

/// Read a checkpoint.
pub fn decode_checkpoint(b: &[u8]) -> Result<(Checkpoint, Tree), Error> {
    let bad = |m: &str| Error::Corrupt(format!("checkpoint: {m}"));
    if b.len() < 12 || &b[0..8] != HIVE_MAGIC {
        return Err(bad("magic"));
    }
    let (body, tail) = b.split_at(b.len() - 4);
    if crc32c(body) != u32::from_le_bytes(tail.try_into().expect("4")) {
        return Err(bad("checksum"));
    }
    let mut i = In::new(&body[8..], "checkpoint");
    let version = i.u32()?;
    if !(1..=VERSION).contains(&version) {
        return Err(bad("version"));
    }
    let kind = HiveKind::from_u32(i.u32()?).ok_or_else(|| bad("hive kind"))?;
    let hive_id = i.boot()?;
    let seq = i.u64()?;
    let next_id: KeyId = i.u64()?;
    let boot = i.boot()?;
    let seed_level = i.u32()?;
    let count = i.u32()? as usize;
    let identity = i.str16()?;
    let mut keys = Vec::with_capacity(count.min(1 << 16));
    for _ in 0..count {
        let id = i.u64()?;
        let parent = i.u64()?;
        let flags = i.u32()?;
        let kboot = i.boot()?;
        let last_write = i.u64()?;
        let user_flags = i.u32()?;
        let (control_flags, marks) = if version >= 2 {
            let control = i.u32()?;
            let m = Marks { subkey_name: i.u32()?, subkey_class: i.u32()?, value_name: i.u32()?, value_data: i.u32()? };
            (control, Some(m))
        } else {
            (0, None)
        };
        let name = i.str16()?;
        let class = i.opt_str16()?;
        let security = i.opt_bytes(limits::SECURITY)?;
        let n = i.u32()? as usize;
        let mut values = Vec::with_capacity(n.min(1 << 16));
        for _ in 0..n {
            let name = i.str16()?;
            let ty = i.u32()?;
            values.push(Value { name, ty, data: i.bytes(limits::VALUE_DATA)? });
        }
        keys.push(KeyParts {
            id,
            parent,
            name,
            class,
            flags,
            boot: kboot,
            last_write,
            user_flags,
            control_flags,
            security,
            marks,
            values,
        });
    }
    i.done()?;
    let tree = Tree::from_keys(keys, next_id, seed_level)?;
    Ok((Checkpoint { kind, hive_id, seq, boot, identity }, tree))
}
