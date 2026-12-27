//! `MinwineMsi` calls (D921): the package reads and the views' SQL on the
//! host.

use alloc::vec::Vec;

use guest_common::sync::SpinLock;
use nt_types::abi::Plain;
use nt_types::msi::{
    Chunk, ColumnRecord, MAX_TRANSFER, Outcome, SummaryEntry, SummaryHeader, ValueHeader, op, reason, vt,
};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::imports::ProcessHeap;
use crate::object::SLOTS;
use crate::ptr::{self, addr_of};
use crate::{ERROR_FUNCTION_FAILED, ERROR_INVALID_HANDLE, ERROR_NOT_ENOUGH_MEMORY, ERROR_OPEN_FAILED};

pub(crate) type Bytes = Vec<u8, ProcessHeap>;

pub(crate) fn bytes() -> Bytes {
    Vec::new_in(ProcessHeap::new())
}

pub(crate) fn bytes_of(s: &[u8]) -> Result<Bytes, u32> {
    let mut b = bytes();
    b.try_reserve_exact(s.len()).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    b.extend_from_slice(s);
    Ok(b)
}

/// The output room of a call answered by its outcome alone.
pub(crate) const OUTCOME_ONLY: usize = Outcome::SIZE;
/// The most stream bytes one call asks for.
pub(crate) const CHUNK: u64 = 1 << 16;

/// One `MinwineMsi` call on the package of host id `package` (0 to open one):
/// its outcome and what followed it, or the error of a status. The output
/// grows to the size the host asks for.
fn request(package: u64, operation: u32, input: &[u8], hint: usize) -> Result<(Outcome, Bytes), u32> {
    let mut cap = hint.max(Outcome::SIZE);
    loop {
        let mut out = bytes();
        if out.try_reserve_exact(cap).is_err() {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        out.resize(cap, 0);
        let mut ret = 0u32;
        let args = [
            package,
            u64::from(operation),
            if input.is_empty() { 0 } else { input.as_ptr() as u64 },
            input.len() as u64,
            out.as_mut_ptr() as u64,
            cap as u64,
            addr_of(&mut ret),
        ];
        let st = ptr::gate_call(&RawCall::new(Sysno::MinwineMsi, &args));
        if st == NtStatus::BUFFER_TOO_SMALL && (ret as usize) > cap && ret <= MAX_TRANSFER {
            cap = ret as usize;
            continue;
        }
        if st == NtStatus::INVALID_HANDLE {
            return Err(ERROR_INVALID_HANDLE);
        }
        if !st.is_success() {
            return Err(ERROR_FUNCTION_FAILED);
        }
        let o = Outcome::read_from(&out).ok_or(ERROR_FUNCTION_FAILED)?;
        let end = (ret as usize).clamp(Outcome::SIZE, cap);
        out.copy_within(Outcome::SIZE..end, 0);
        out.truncate(end - Outcome::SIZE);
        return Ok((o, out));
    }
}

/// Append `s` with its `u32` length; false with no room.
pub(crate) fn push_str(out: &mut Bytes, s: &[u8]) -> bool {
    if out.try_reserve(4 + s.len()).is_err() {
        return false;
    }
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s);
    true
}

/// Append a [`ValueHeader`] and its text; false with no room.
pub(crate) fn push_value(out: &mut Bytes, tag: u32, value: u32, text: &[u8]) -> bool {
    if out.try_reserve(ValueHeader::SIZE + text.len()).is_err() {
        return false;
    }
    let at = out.len();
    out.resize(at + ValueHeader::SIZE, 0);
    ValueHeader { tag, value }.write_to(&mut out[at..]);
    out.extend_from_slice(text);
    true
}

// --------------------------------------------------------------- packages

/// A package that the host has open (D1350). What reads it shares it: a
/// `clone` is one more owner, and the host closes it when the last one drops.
/// So it is open for as long as an object or a call has one.
#[derive(PartialEq, Eq)]
pub(crate) struct Package {
    /// The host's id, never 0.
    id: u64,
}

/// An open package and how many [`Package`]s there are of it. Id 0 is a free
/// slot.
struct Owners {
    id: u64,
    count: u32,
}

/// The open packages: each live object has one at most, and each call.
static OPEN: SpinLock<[Owners; SLOTS + 64]> = SpinLock::new([const { Owners { id: 0, count: 0 } }; SLOTS + 64]);

impl Clone for Package {
    fn clone(&self) -> Package {
        if let Some(owners) = OPEN.lock().iter_mut().find(|o| o.id == self.id) {
            owners.count += 1;
        }
        Package { id: self.id }
    }
}

impl Drop for Package {
    fn drop(&mut self) {
        let last = match OPEN.lock().iter_mut().find(|o| o.id == self.id) {
            Some(owners) => {
                owners.count -= 1;
                if owners.count == 0 {
                    owners.id = 0;
                }
                owners.count == 0
            }
            None => false,
        };
        if last {
            close(self.id);
        }
    }
}

fn close(id: u64) {
    let _ = request(id, op::CLOSE, &[], OUTCOME_ONLY);
}

impl Package {
    /// Open the package at `path` on the host. A file that does not open, or
    /// is not a package, is `ERROR_OPEN_FAILED` (inferred).
    pub(crate) fn open(path: &[u16]) -> Result<Package, u32> {
        let file = crate::install::open_wide(path).map_err(|_| ERROR_OPEN_FAILED)?;
        let answer = request(0, op::OPEN, &file.handle().wide().to_le_bytes(), Outcome::SIZE + 8);
        drop(file);
        let id = match answer {
            Ok((o, rest)) if o.reason == reason::OK => u64::read_from(&rest).ok_or(ERROR_FUNCTION_FAILED)?,
            Err(ERROR_NOT_ENOUGH_MEMORY) => return Err(ERROR_NOT_ENOUGH_MEMORY),
            Ok(_) | Err(_) => return Err(ERROR_OPEN_FAILED),
        };
        let free = match OPEN.lock().iter_mut().find(|o| o.id == 0) {
            Some(owners) => {
                *owners = Owners { id, count: 1 };
                true
            }
            None => false,
        };
        if !free {
            close(id);
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        Ok(Package { id })
    }

    /// Ask the host for `operation` on this package; see [`request`].
    pub(crate) fn call(&self, operation: u32, input: &[u8], hint: usize) -> Result<(Outcome, Bytes), u32> {
        request(self.id, operation, input, hint)
    }

    /// STREAM: `room` bytes of stream `name` from `offset`, after its
    /// `ChunkHeader`.
    pub(crate) fn stream_chunk(&self, name: &[u8], offset: u64, room: usize) -> Result<(Outcome, Bytes), u32> {
        let mut input = bytes();
        if input.try_reserve(Chunk::SIZE).is_err() {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        input.resize(Chunk::SIZE, 0);
        Chunk { offset }.write_to(&mut input);
        if !push_str(&mut input, name) {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        self.call(op::STREAM, &input, Outcome::SIZE + 8 + room)
    }

    /// The size of stream `name`.
    pub(crate) fn stream_size(&self, name: &[u8]) -> Option<u64> {
        let (outcome, rest) = self.stream_chunk(name, 0, 0).ok()?;
        (outcome.reason == reason::OK).then(|| u64::read_from(&rest)).flatten()
    }

    /// Table `table`'s columns, or `None` when the package has no such table.
    pub(crate) fn columns(&self, table: &[u8]) -> Result<Option<Columns>, u32> {
        let mut input = bytes();
        if !push_str(&mut input, table) {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        let (outcome, rest) = self.call(op::COLUMNS, &input, 4096)?;
        match outcome.reason {
            reason::OK => {}
            reason::NO_TABLE => return Ok(None),
            _ => return Err(ERROR_FUNCTION_FAILED),
        }
        let count = u32::read_from(&rest).ok_or(ERROR_FUNCTION_FAILED)?;
        Ok(Some(Columns { count, records: bytes_of(&rest[4..])? }))
    }

    /// The summary information; `None` when it does not read.
    pub(crate) fn summary(&self) -> Result<Option<Summary>, u32> {
        let (outcome, answer) = self.call(op::SUMMARY, &[], 4096)?;
        Ok((outcome.reason == reason::OK).then_some(Summary { answer }))
    }
}

/// The columns of a table or of a view, as the host gives them: their
/// [`ColumnRecord`]s, each with its name.
pub(crate) struct Columns {
    pub(crate) count: u32,
    pub(crate) records: Bytes,
}

impl Columns {
    /// `f` on each column's record and name; false if they do not read.
    pub(crate) fn each(&self, mut f: impl FnMut(&ColumnRecord, &[u8])) -> bool {
        let mut at = 0usize;
        for _ in 0..self.count {
            let Some(c) = self.records.get(at..).and_then(ColumnRecord::read_from) else { return false };
            at += ColumnRecord::SIZE;
            let Some(name) = self.records.get(at..at + c.name_len as usize) else { return false };
            f(&c, name);
            at += c.name_len as usize;
        }
        true
    }
}

/// A package's summary information: the host's SUMMARY answer.
pub(crate) struct Summary {
    answer: Bytes,
}

impl Summary {
    /// How many properties it has.
    pub(crate) fn count(&self) -> Option<u32> {
        SummaryHeader::read_from(&self.answer).map(|s| s.count)
    }

    /// Property `pid`, `None` for one the package lacks: its entry and, for a
    /// string, its bytes. `Err` if the answer does not read.
    pub(crate) fn property(&self, pid: u32) -> Result<Option<(SummaryEntry, &[u8])>, u32> {
        let count = self.count().ok_or(ERROR_FUNCTION_FAILED)?;
        let mut at = SummaryHeader::SIZE;
        for _ in 0..count {
            let e = self.answer.get(at..).and_then(SummaryEntry::read_from).ok_or(ERROR_FUNCTION_FAILED)?;
            at += SummaryEntry::SIZE;
            let text = if e.vt == vt::LPSTR {
                let s = self.answer.get(at..at + e.value as usize).ok_or(ERROR_FUNCTION_FAILED)?;
                at += e.value as usize;
                s
            } else {
                &[]
            };
            if e.pid == pid {
                return Ok(Some((e, text)));
            }
        }
        Ok(None)
    }
}
