//! The per-thread chain of catch records (D168). A record lives in the
//! frame of the consolidation callback that runs the catch; the chain's
//! head is the third u64 of the thread's exception block (`docs/abi.md`).
//! Records are keyed by the frame the catch's unwind stopped at.

use super::{Error, Result};

/// A record's fields (byte offsets).
pub mod field {
    pub const NEXT: u64 = 0;
    pub const TARGET: u64 = 8;
    pub const STATE: u64 = 16;
    /// The exception record the catch handles.
    pub const RECORD: u64 = 24;
    /// The current exception and context before the catch.
    pub const PREVIOUS: u64 = 32;
    pub const PREVIOUS_CONTEXT: u64 = 40;
    pub const STATUS: u64 = 48;
    /// The thrown object (0 for a structured exception).
    pub const OBJECT: u64 = 56;
}

/// Bytes of one record.
pub const SIZE: u64 = 64;

/// `STATUS` values.
pub const ACTIVE: u64 = 1;
/// The catch was left by an exception; the target frame has not been
/// unwound yet.
pub const UNWOUND: u64 = 2;

/// Most records walked: a longer chain (or a cycle) is corrupt.
pub const MAX_RECORDS: u32 = 4096;

/// Word access to the records and the head.
pub trait Words {
    fn get(&self, addr: u64) -> Result<u64>;
    fn set(&mut self, addr: u64, v: u64) -> Result<()>;
}

/// The records from the newest, as (address of the link to it, record).
fn walk<W: Words + ?Sized>(w: &W, head: u64, mut f: impl FnMut(u64, u64) -> Result<bool>) -> Result<()> {
    let mut link = head;
    for _ in 0..MAX_RECORDS {
        let r = w.get(link)?;
        if r == 0 {
            return Ok(());
        }
        if !f(link, r)? {
            return Ok(());
        }
        link = r + field::NEXT;
    }
    Err(Error::Table("catch record chain too long"))
}

/// Unlink every record for which `drop` is true.
fn retain<W: Words + ?Sized>(w: &mut W, head: u64, mut drop: impl FnMut(&W, u64) -> Result<bool>) -> Result<()> {
    let mut link = head;
    for _ in 0..MAX_RECORDS {
        let r = w.get(link)?;
        if r == 0 {
            return Ok(());
        }
        if drop(w, r)? {
            let next = w.get(r + field::NEXT)?;
            w.set(link, next)?;
        } else {
            link = r + field::NEXT;
        }
    }
    Err(Error::Table("catch record chain too long"))
}

/// Link the filled record `rec` as the newest, after dropping every record
/// whose target frame is at or below `rec`'s: those frames are unwound.
pub fn push<W: Words + ?Sized>(w: &mut W, head: u64, rec: u64) -> Result<()> {
    let target = w.get(rec + field::TARGET)?;
    retain(w, head, |w, r| Ok(w.get(r + field::TARGET)? <= target))?;
    let first = w.get(head)?;
    w.set(rec + field::NEXT, first)?;
    w.set(head, rec)
}

/// Unlink `rec` and every record pushed after it (the catch returned).
pub fn pop<W: Words + ?Sized>(w: &mut W, head: u64, rec: u64) -> Result<()> {
    let mut found = false;
    walk(w, head, |_, r| {
        found |= r == rec;
        Ok(!found)
    })?;
    if found {
        let next = w.get(rec + field::NEXT)?;
        w.set(head, next)?;
    }
    Ok(())
}

/// The state of the newest record whose target is `frame`.
pub fn state<W: Words + ?Sized>(w: &W, head: u64, frame: u64) -> Result<Option<i32>> {
    let mut out = None;
    walk(w, head, |_, r| {
        if w.get(r + field::TARGET)? == frame {
            out = Some(w.get(r + field::STATE)? as i64 as i32);
            return Ok(false);
        }
        Ok(true)
    })?;
    Ok(out)
}

/// Drop the unwound records whose target is `frame` (it is being unwound).
pub fn consume<W: Words + ?Sized>(w: &mut W, head: u64, frame: u64) -> Result<()> {
    retain(w, head, |w, r| Ok(w.get(r + field::TARGET)? == frame && w.get(r + field::STATUS)? == UNWOUND))
}
