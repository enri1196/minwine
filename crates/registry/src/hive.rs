//! One hive's files, its cached tree, commits, catch-up, checkpoints and
//! recovery (D304 "Commits", "Recovery and corruption").

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::format::{self, Checkpoint, LOG_HEADER, LogHeader, Next, Record};
use crate::store::Shared;
use crate::testing::{self, CrashPoint};
use crate::tree::{BootId, Change, KeyId, Op, Tree};
use crate::{Error, HiveKind, limits};

/// How many recent changes a hive remembers for [`Hive::changes_since`].
const HISTORY: usize = 4096;

/// (device, inode) of a file.
type FileId = (u64, u64);

fn file_id(m: &std::fs::Metadata) -> FileId {
    (m.dev(), m.ino())
}

fn missing(path: &Path) -> Error {
    Error::Corrupt(format!("{} is missing", path.file_name().unwrap_or_default().to_string_lossy()))
}

/// Write `bytes` to a new `path` (replacing it) and fsync it.
pub(crate) fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

pub(crate) fn sync_dir(dir: &Path) -> std::io::Result<()> {
    File::open(dir)?.sync_all()
}

/// A hive as this process has it.
#[derive(Debug)]
struct State {
    tree: Tree,
    /// The last record applied.
    seq: u64,
    /// The boot of the last record applied (or of the checkpoint).
    last_boot: BootId,
    log: File,
    log_file: FileId,
    hive_file: FileId,
    /// The offset after the last record applied.
    pos: u64,
    base_seq: u64,
    snapshot_len: u64,
    hive_id: [u8; 16],
    identity: Vec<u16>,
    /// The shared files generation when these files were last found to be
    /// the hive's.
    generation: u32,
    /// Loaded without the write lock between a checkpoint's two renames:
    /// the journal is the old one, which the next writer must replace
    /// before appending (D304 "Recovery").
    stale: bool,
    /// This process appended since its last flush.
    dirty: bool,
    /// Recent changes, with their record's sequence.
    history: VecDeque<(u64, Change)>,
    /// No history before this sequence (a load).
    history_from: u64,
}

impl State {
    fn remember(&mut self, seq: u64, changes: Vec<Change>) {
        for c in changes {
            if self.history.len() == HISTORY {
                let (s, _) = self.history.pop_front().expect("full");
                self.history_from = s;
            }
            self.history.push_back((seq, c));
        }
    }
}

#[derive(Debug)]
enum Slot {
    Ready(Box<State>),
    /// Not loaded, or dropped after an I/O error: the next access loads.
    Unloaded,
    Corrupt(Error),
}

/// One hive of a prefix's store, as this process sees it. Every method
/// takes the hive's in-process mutex; commits and catch-up also take its
/// OFD lock in `registry/shared`.
#[derive(Debug)]
pub struct Hive {
    kind: HiveKind,
    dir: PathBuf,
    boot: BootId,
    shared: Arc<Shared>,
    identity: Vec<u16>,
    slot: Mutex<Slot>,
}

/// The changes of one commit, made against the hive's current state.
/// Every method checks its operation first: an `Err` changes nothing.
#[derive(Debug)]
pub struct Txn<'a> {
    tree: &'a mut Tree,
    ops: Vec<Op>,
    changes: Vec<Change>,
    time: u64,
    boot: BootId,
    size: usize,
}

impl<'a> Txn<'a> {
    /// A transaction on a tree in memory (a hive file, D308); a store's
    /// hives make theirs through [`Hive::write`].
    pub fn new(tree: &'a mut Tree, time: u64, boot: BootId) -> Txn<'a> {
        Txn { tree, ops: Vec::new(), changes: Vec::new(), time, boot, size: format::RECORD_HEADER }
    }

    /// The state with this commit's changes so far.
    pub fn tree(&self) -> &Tree {
        self.tree
    }

    /// The commit's FILETIME.
    pub fn time(&self) -> u64 {
        self.time
    }

    fn push(&mut self, op: Op, size: usize) -> Result<(), Error> {
        // An identical re-set is no change (D305): checked, not recorded.
        if !self.tree.changes(&op) {
            return self.tree.check(&op);
        }
        let size = self.size.saturating_add(size);
        if size > limits::RECORD {
            return Err(Error::TooLarge);
        }
        self.tree.apply(&op, self.time, &self.boot, &mut self.changes)?;
        self.size = size;
        self.ops.push(op);
        Ok(())
    }

    /// Open `name` below `parent`, or create it: `(id, true)` if created.
    /// `flags` ([`crate::flags`]) and `class` apply to a new key only.
    pub fn create_key(
        &mut self,
        parent: KeyId,
        name: &[u16],
        class: Option<&[u16]>,
        flags: u32,
    ) -> Result<(KeyId, bool), Error> {
        if let Some(id) = self.tree.key(parent).ok_or(Error::KeyDeleted)?.child(name) {
            return Ok((id, false));
        }
        let id = self.tree.next_id();
        let size = 40 + 2 * (name.len() + class.map_or(0, <[u16]>::len));
        let op = Op::CreateKey { id, parent, name: name.to_vec(), class: class.map(<[u16]>::to_vec), flags };
        self.push(op, size)?;
        Ok((id, true))
    }

    /// Delete a key without subkeys.
    pub fn delete_key(&mut self, id: KeyId) -> Result<(), Error> {
        self.push(Op::DeleteKey { id }, 16)
    }

    /// Rename a key (`NtRenameKey`).
    pub fn rename_key(&mut self, id: KeyId, name: &[u16]) -> Result<(), Error> {
        self.push(Op::RenameKey { id, name: name.to_vec() }, 16 + 2 * name.len())
    }

    /// Set (create or replace) a value.
    pub fn set_value(&mut self, key: KeyId, name: &[u16], ty: u32, data: &[u8]) -> Result<(), Error> {
        let size = 24 + 2 * name.len() + data.len();
        self.push(Op::SetValue { key, name: name.to_vec(), ty, data: data.to_vec() }, size)
    }

    /// Delete a value; [`Error::NotFound`] if there is none.
    pub fn delete_value(&mut self, key: KeyId, name: &[u16]) -> Result<(), Error> {
        self.push(Op::DeleteValue { key, name: name.to_vec() }, 16 + 2 * name.len())
    }

    /// Set a key's last write time (`KeyWriteTimeInformation`).
    pub fn set_last_write(&mut self, key: KeyId, time: u64) -> Result<(), Error> {
        self.push(Op::SetLastWrite { key, time }, 24)
    }

    /// Set a key's user flags (`KeyUserFlagsInformation`).
    pub fn set_user_flags(&mut self, key: KeyId, flags: u32) -> Result<(), Error> {
        self.push(Op::SetUserFlags { key, flags }, 16)
    }

    /// Set or clear a key's security descriptor (opaque bytes).
    pub fn set_security(&mut self, key: KeyId, security: Option<&[u8]>) -> Result<(), Error> {
        let size = 16 + security.map_or(0, <[u8]>::len);
        self.push(Op::SetSecurity { key, security: security.map(<[u8]>::to_vec) }, size)
    }

    /// Set a key's control flags (`KeyControlFlagsInformation`, D305).
    pub fn set_control_flags(&mut self, key: KeyId, flags: u32) -> Result<(), Error> {
        self.push(Op::SetControlFlags { key, flags }, 16)
    }

    pub(crate) fn set_seed_level(&mut self, level: u32) -> Result<(), Error> {
        self.push(Op::SeedLevel { level }, 8)
    }

    pub(crate) fn into_ops(self) -> Vec<Op> {
        self.ops
    }

    /// The changes made so far, for notification (D306).
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }
}

/// The result of reading records.
struct Replayed {
    /// The offset after the last record applied.
    end: u64,
    /// Where a torn tail starts, if any.
    cut: Option<u64>,
}

/// Apply the records in `bytes` (the journal from file offset `start`).
fn replay(
    st_tree: &mut Tree,
    seq: &mut u64,
    last_boot: &mut BootId,
    bytes: &[u8],
    start: u64,
    durable_len: u64,
    mut on_record: impl FnMut(u64, Vec<Change>),
) -> Result<Replayed, Error> {
    let mut off = start;
    loop {
        match format::next_record(bytes, off - start)? {
            Next::End => return Ok(Replayed { end: off, cut: None }),
            Next::Bad(what) => {
                if off >= durable_len {
                    return Ok(Replayed { end: off, cut: Some(off) });
                }
                return Err(Error::Corrupt(format!("journal: {what} at byte {off}, before the durable length")));
            }
            Next::Record(r, len) => {
                if r.seq != *seq + 1 {
                    return Err(Error::Corrupt(format!("journal: record {} after {}", r.seq, seq)));
                }
                let mut changes = Vec::new();
                if r.boot != *last_boot {
                    changes.extend(st_tree.prune_volatile(&r.boot));
                    *last_boot = r.boot;
                }
                for op in &r.ops {
                    st_tree
                        .apply(op, r.time, &r.boot, &mut changes)
                        .map_err(|e| Error::Corrupt(format!("journal: record {} does not apply: {e}", r.seq)))?;
                }
                *seq = r.seq;
                on_record(r.seq, changes);
                off += len;
            }
        }
    }
}

impl Hive {
    fn path(&self, ext: &str) -> PathBuf {
        self.dir.join(format!("{}.{ext}", self.kind.stem()))
    }

    /// Open the hive `kind` of the store in `dir` and load it (recovering
    /// it under its exclusive lock).
    pub(crate) fn open(dir: &Path, kind: HiveKind, shared: Arc<Shared>, boot: BootId) -> Result<Hive, Error> {
        let mut hive =
            Hive { kind, dir: dir.to_path_buf(), boot, shared, identity: Vec::new(), slot: Mutex::new(Slot::Unloaded) };
        {
            let _g = hive.shared.lock(kind, true)?;
            let st = hive.load(true)?;
            hive.shared.publish(kind, st.seq);
            hive.identity = st.identity.clone();
            *hive.slot.get_mut().unwrap_or_else(PoisonError::into_inner) = Slot::Ready(Box::new(st));
        }
        Ok(hive)
    }

    pub fn kind(&self) -> HiveKind {
        self.kind
    }

    /// The NT path the hive is mounted at.
    pub fn identity(&self) -> &[u16] {
        &self.identity
    }

    /// Load the checkpoint and its journal. With `exclusive` (the hive's
    /// write lock held), repair what a crash left: leftover temporary
    /// files, a torn tail, the journal of an interrupted checkpoint.
    fn load(&self, exclusive: bool) -> Result<State, Error> {
        if exclusive {
            for ext in ["hive.tmp", "log.tmp"] {
                match std::fs::remove_file(self.path(ext)) {
                    Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
                    _ => {}
                }
            }
        }
        let hive_path = self.path("hive");
        let hive_file = File::open(&hive_path).map_err(|e| match e.kind() {
            ErrorKind::NotFound => missing(&hive_path),
            k => Error::Io(k),
        })?;
        let hive_meta = hive_file.metadata()?;
        let mut snap = Vec::with_capacity(hive_meta.len() as usize);
        std::io::Read::read_to_end(&mut &hive_file, &mut snap)?;
        let (ck, tree) = format::decode_checkpoint(&snap)?;
        if ck.kind != self.kind {
            return Err(Error::Corrupt(format!("{} holds another hive", hive_path.display())));
        }
        let log_path = self.path("log");
        let log = OpenOptions::new().read(true).write(true).open(&log_path).map_err(|e| match e.kind() {
            ErrorKind::NotFound => missing(&log_path),
            k => Error::Io(k),
        })?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut &log, &mut bytes)?;
        let hdr = LogHeader::decode(&bytes)?;
        if hdr.kind != self.kind || hdr.hive_id != ck.hive_id {
            return Err(Error::Corrupt("the journal belongs to another hive".into()));
        }
        if hdr.base_seq > ck.seq {
            return Err(Error::Corrupt("the journal is newer than its checkpoint".into()));
        }
        if hdr.durable_len < LOG_HEADER || hdr.durable_len > bytes.len() as u64 {
            return Err(Error::Corrupt("the journal is shorter than its durable length".into()));
        }
        let mut st = State {
            generation: self.shared.generation(self.kind),
            stale: false,
            tree,
            seq: ck.seq,
            last_boot: ck.boot,
            log_file: file_id(&log.metadata()?),
            hive_file: file_id(&hive_meta),
            log,
            pos: LOG_HEADER,
            base_seq: hdr.base_seq,
            snapshot_len: snap.len() as u64,
            hive_id: ck.hive_id,
            identity: ck.identity,
            dirty: false,
            history: VecDeque::new(),
            history_from: ck.seq,
        };
        if hdr.base_seq < ck.seq {
            // A checkpoint stopped between its two renames: the checkpoint
            // holds everything this journal does (D304).
            if exclusive {
                self.new_log(&mut st)?;
            } else {
                st.pos = bytes.len() as u64;
                st.stale = true;
            }
        } else {
            let r = replay(
                &mut st.tree,
                &mut st.seq,
                &mut st.last_boot,
                &bytes[LOG_HEADER as usize..],
                LOG_HEADER,
                hdr.durable_len,
                |_, _| {},
            )?;
            st.pos = r.end;
            if let (Some(cut), true) = (r.cut, exclusive) {
                st.log.set_len(cut)?;
            }
            st.history_from = st.seq;
        }
        if st.last_boot != self.boot {
            st.tree.prune_volatile(&self.boot);
            st.last_boot = self.boot;
        }
        Ok(st)
    }

    /// Replace the journal with an empty one that continues `st.seq`.
    fn new_log(&self, st: &mut State) -> Result<(), Error> {
        let hdr = LogHeader { kind: self.kind, hive_id: st.hive_id, base_seq: st.seq, durable_len: LOG_HEADER };
        let tmp = self.path("log.tmp");
        write_new(&tmp, &hdr.encode())?;
        testing::hit(CrashPoint::CheckpointLogTmp);
        std::fs::rename(&tmp, self.path("log"))?;
        sync_dir(&self.dir)?;
        let log = OpenOptions::new().read(true).write(true).open(self.path("log"))?;
        st.log_file = file_id(&log.metadata()?);
        st.log = log;
        st.pos = LOG_HEADER;
        st.base_seq = st.seq;
        st.generation = self.shared.replaced(self.kind);
        Ok(())
    }

    /// Bring `st` up to the journal's end (under the hive's lock). False if
    /// the files are no longer the ones `st` has: load them again.
    fn catch_up(&self, st: &mut State, exclusive: bool) -> Result<bool, Error> {
        if st.stale && exclusive {
            // Repair the interrupted checkpoint before appending (D304).
            return Ok(false);
        }
        // Files are replaced only under the exclusive lock, which raises the
        // generation, and only by a checkpoint after its commit is published
        // or by recovery from one: with neither moved since `st` last found
        // its files current, they still are, and only the journal's length
        // needs a look (D311).
        let generation = self.shared.generation(self.kind);
        if st.stale || generation != st.generation || self.shared.seq(self.kind) != st.seq {
            let hive_now = file_id(&std::fs::metadata(self.path("hive")).map_err(|e| match e.kind() {
                ErrorKind::NotFound => missing(&self.path("hive")),
                k => Error::Io(k),
            })?);
            let log_now = file_id(&std::fs::metadata(self.path("log")).map_err(|e| match e.kind() {
                ErrorKind::NotFound => missing(&self.path("log")),
                k => Error::Io(k),
            })?);
            if hive_now != st.hive_file || log_now != st.log_file {
                // Another process checked out: start from its files.
                return Ok(false);
            }
            st.generation = generation;
        }
        let len = st.log.metadata()?.len();
        if len != st.pos {
            let mut head = [0u8; LOG_HEADER as usize];
            st.log.read_exact_at(&mut head, 0)?;
            let hdr = LogHeader::decode(&head)?;
            if hdr.hive_id != st.hive_id || hdr.base_seq != st.base_seq || hdr.durable_len > len {
                return Err(Error::Corrupt("the journal changed under its lock".into()));
            }
            if len < st.pos {
                return Err(Error::Corrupt("the journal lost records already read".into()));
            }
            let mut bytes = vec![0u8; (len - st.pos) as usize];
            st.log.read_exact_at(&mut bytes, st.pos)?;
            let mut got = Vec::new();
            let r =
                replay(&mut st.tree, &mut st.seq, &mut st.last_boot, &bytes, st.pos, hdr.durable_len, |seq, ch| {
                    got.push((seq, ch))
                })?;
            for (seq, ch) in got {
                st.remember(seq, ch);
            }
            st.pos = r.end;
            if let (Some(cut), true) = (r.cut, exclusive) {
                st.log.set_len(cut)?;
            }
        }
        if st.last_boot != self.boot {
            let ch = st.tree.prune_volatile(&self.boot);
            st.last_boot = self.boot;
            let seq = st.seq;
            st.remember(seq, ch);
        }
        Ok(true)
    }

    /// Make the slot current (the caller holds the hive's lock).
    fn refresh(&self, slot: &mut Slot, exclusive: bool) -> Result<(), Error> {
        let result = match slot {
            Slot::Corrupt(e) => return Err(e.clone()),
            Slot::Ready(st) => match self.catch_up(st, exclusive) {
                Ok(true) => Ok(()),
                Ok(false) => self.load(exclusive).map(|n| **st = n),
                Err(e) => Err(e),
            },
            Slot::Unloaded => self.load(exclusive).map(|n| *slot = Slot::Ready(Box::new(n))),
        };
        match result {
            Ok(()) => {
                if let Slot::Ready(st) = slot {
                    self.shared.publish(self.kind, st.seq);
                }
                Ok(())
            }
            Err(e @ Error::Corrupt(_)) => {
                *slot = Slot::Corrupt(e.clone());
                Err(e)
            }
            Err(e) => {
                *slot = Slot::Unloaded;
                Err(e)
            }
        }
    }

    fn lock_slot(&self) -> std::sync::MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run `f` on the hive's current state. Takes no lock across processes
    /// unless another process committed since this one last looked.
    pub fn read<R>(&self, f: impl FnOnce(&Tree) -> R) -> Result<R, Error> {
        let mut slot = self.lock_slot();
        let fresh = matches!(&*slot, Slot::Ready(st) if self.shared.seq(self.kind) == st.seq);
        if !fresh {
            if let Slot::Corrupt(e) = &*slot {
                return Err(e.clone());
            }
            let _g = self.shared.lock(self.kind, false)?;
            self.refresh(&mut slot, false)?;
        }
        let Slot::Ready(st) = &*slot else { unreachable!("refreshed") };
        Ok(f(&st.tree))
    }

    /// Commit the changes `f` makes, atomically, against the state every
    /// process of the prefix agrees on. `Ok` only once the record is in the
    /// journal and published (D304 "Commits"). A commit without changes
    /// writes nothing.
    pub fn write<R>(&self, f: impl FnOnce(&mut Txn<'_>) -> Result<R, Error>) -> Result<R, Error> {
        let mut slot = self.lock_slot();
        if let Slot::Corrupt(e) = &*slot {
            return Err(e.clone());
        }
        let _g = self.shared.lock(self.kind, true)?;
        self.refresh(&mut slot, true)?;
        let Slot::Ready(st) = &mut *slot else { unreachable!("refreshed") };
        let time = crate::filetime_now();
        let mut txn = Txn::new(&mut st.tree, time, self.boot);
        let result = f(&mut txn);
        let Txn { ops, changes, .. } = txn;
        let value = match result {
            Ok(v) => v,
            Err(e) => {
                if !ops.is_empty() {
                    // Undo the changes made so far: reload from the files.
                    *slot = Slot::Unloaded;
                }
                return Err(e);
            }
        };
        if ops.is_empty() {
            return Ok(value);
        }
        let record = Record { seq: st.seq + 1, boot: self.boot, time, ops };
        let Some(bytes) = record.encode() else {
            *slot = Slot::Unloaded;
            return Err(Error::TooLarge);
        };
        if let Err(e) = self.append(st, &bytes) {
            let _ = st.log.set_len(st.pos);
            *slot = Slot::Unloaded;
            return Err(e.into());
        }
        st.pos += bytes.len() as u64;
        st.seq += 1;
        st.dirty = true;
        let seq = st.seq;
        st.remember(seq, changes);
        self.shared.publish(self.kind, seq);
        self.shared.notify(self.kind);
        if st.pos > testing::checkpoint_min().max(st.snapshot_len) && self.checkpoint(st).is_err() {
            // The commit stands (its record is in the journal); start again
            // from whatever the files now hold.
            *slot = Slot::Unloaded;
        }
        Ok(value)
    }

    fn append(&self, st: &State, bytes: &[u8]) -> std::io::Result<()> {
        if testing::is(CrashPoint::MidAppend) {
            st.log.write_all_at(&bytes[..bytes.len() / 2], st.pos)?;
            testing::hit(CrashPoint::MidAppend);
        }
        st.log.write_all_at(bytes, st.pos)?;
        testing::hit(CrashPoint::AfterAppend);
        Ok(())
    }

    /// Write a checkpoint of `st` and start a new journal (D304).
    fn checkpoint(&self, st: &mut State) -> Result<(), Error> {
        let ck = Checkpoint {
            kind: self.kind,
            hive_id: st.hive_id,
            seq: st.seq,
            boot: self.boot,
            identity: st.identity.clone(),
        };
        let bytes = format::encode_checkpoint(&ck, &st.tree);
        let tmp = self.path("hive.tmp");
        write_new(&tmp, &bytes)?;
        testing::hit(CrashPoint::CheckpointTmp);
        std::fs::rename(&tmp, self.path("hive"))?;
        st.generation = self.shared.replaced(self.kind);
        sync_dir(&self.dir)?;
        st.hive_file = file_id(&std::fs::metadata(self.path("hive"))?);
        st.snapshot_len = bytes.len() as u64;
        testing::hit(CrashPoint::CheckpointRenamed);
        self.new_log(st)?;
        st.dirty = false;
        Ok(())
    }

    /// Write a checkpoint now, as a commit past the threshold does (tests).
    #[doc(hidden)]
    pub fn write_checkpoint(&self) -> Result<(), Error> {
        let mut slot = self.lock_slot();
        if let Slot::Corrupt(e) = &*slot {
            return Err(e.clone());
        }
        let _g = self.shared.lock(self.kind, true)?;
        self.refresh(&mut slot, true)?;
        let Slot::Ready(st) = &mut *slot else { unreachable!("refreshed") };
        let r = self.checkpoint(st);
        if r.is_err() {
            *slot = Slot::Unloaded;
        }
        r
    }

    /// Put every committed record of the hive on stable storage
    /// (`NtFlushKey`), and record the journal's durable length.
    pub fn flush(&self) -> Result<(), Error> {
        let mut slot = self.lock_slot();
        if let Slot::Corrupt(e) = &*slot {
            return Err(e.clone());
        }
        let _g = self.shared.lock(self.kind, true)?;
        self.refresh(&mut slot, true)?;
        let Slot::Ready(st) = &mut *slot else { unreachable!("refreshed") };
        st.log.sync_data()?;
        let hdr = LogHeader { kind: self.kind, hive_id: st.hive_id, base_seq: st.base_seq, durable_len: st.pos };
        st.log.write_all_at(&hdr.encode(), 0)?;
        st.log.sync_data()?;
        st.dirty = false;
        Ok(())
    }

    /// The sequence of the last commit this process has applied, after
    /// catching up.
    pub fn sequence(&self) -> Result<u64, Error> {
        self.read(|_| ())?;
        match &*self.lock_slot() {
            Slot::Ready(st) => Ok(st.seq),
            Slot::Corrupt(e) => Err(e.clone()),
            Slot::Unloaded => Err(Error::Io(ErrorKind::Other)),
        }
    }

    /// The changes committed after `seq`, oldest first, after catching up;
    /// `None` if this process no longer knows them all (then treat every
    /// key as changed).
    pub fn changes_since(&self, seq: u64) -> Result<Option<Vec<Change>>, Error> {
        self.read(|_| ())?;
        match &*self.lock_slot() {
            Slot::Ready(st) if seq >= st.history_from => {
                Ok(Some(st.history.iter().filter(|(s, _)| *s > seq).map(|(_, c)| *c).collect()))
            }
            Slot::Ready(_) => Ok(None),
            Slot::Corrupt(e) => Err(e.clone()),
            Slot::Unloaded => Err(Error::Io(ErrorKind::Other)),
        }
    }

    /// The hive's change counter: it changes at every commit of any
    /// process of the prefix.
    pub fn change_counter(&self) -> u32 {
        self.shared.counter(Some(self.kind))
    }

    /// Sleep until the change counter differs from `seen`, at most
    /// `timeout`. False if the timeout passed.
    pub fn wait_change(&self, seen: u32, timeout: Duration) -> bool {
        self.shared.wait(Some(self.kind), seen, timeout)
    }

    /// Commit seed entries newer than the hive's seed level (D304 "Seeds").
    pub(crate) fn upgrade_seeds(&self, ctx: &crate::seed::Context<'_>) -> Result<(), Error> {
        if self.read(|t| t.seed_level())? >= crate::seed::LEVEL {
            return Ok(());
        }
        self.write(|txn| {
            if txn.tree().seed_level() < crate::seed::LEVEL {
                crate::seed::apply(txn, self.kind, ctx)?;
            }
            Ok(())
        })
    }
}

impl Drop for Hive {
    fn drop(&mut self) {
        let dirty = matches!(&*self.lock_slot(), Slot::Ready(st) if st.dirty);
        if dirty {
            let _ = self.flush();
        }
    }
}
