//! `MinwineMsi` calls (D921): the package reads and the views' SQL on the
//! host.

use alloc::vec::Vec;

use guest_common::ptr::{self, addr_of};
use nt_types::abi::Plain;
use nt_types::msi::{Chunk, MAX_TRANSFER, Outcome, ValueHeader, op, reason};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::imports::{self as k, ProcessHeap};
use crate::{ERROR_FUNCTION_FAILED, ERROR_INVALID_HANDLE, ERROR_NOT_ENOUGH_MEMORY, ERROR_OPEN_FAILED};

pub(crate) type Bytes = Vec<u8, ProcessHeap>;

pub(crate) fn bytes() -> Bytes {
    Vec::new_in(ProcessHeap::new())
}

/// The output room of a call answered by its outcome alone.
pub(crate) const OUTCOME_ONLY: usize = Outcome::SIZE;
/// The most stream bytes one call asks for.
pub(crate) const CHUNK: u64 = 1 << 16;

/// One `MinwineMsi` call: its outcome and what followed it, or the error
/// of a status. The output grows to the size the host asks for.
pub(crate) fn call(package: u64, operation: u32, input: &[u8], hint: usize) -> Result<(Outcome, Bytes), u32> {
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

/// Open the package at `path` on the host: its id. A file that does not
/// open, or is not a package, is `ERROR_OPEN_FAILED` (inferred).
pub(crate) fn open(path: &[u16]) -> Result<u64, u32> {
    let file = crate::open_file(path).ok_or(ERROR_OPEN_FAILED)?;
    let answer = call(0, op::OPEN, &file.to_le_bytes(), Outcome::SIZE + 8);
    k::CloseHandle(file);
    match answer {
        Ok((o, rest)) if o.reason == reason::OK => u64::read_from(&rest).ok_or(ERROR_FUNCTION_FAILED),
        Ok(_) => Err(ERROR_OPEN_FAILED),
        Err(ERROR_NOT_ENOUGH_MEMORY) => Err(ERROR_NOT_ENOUGH_MEMORY),
        Err(_) => Err(ERROR_OPEN_FAILED),
    }
}

/// STREAM: `room` bytes of stream `name` from `offset`, after its
/// `ChunkHeader`.
pub(crate) fn stream_chunk(package: u64, name: &[u8], offset: u64, room: usize) -> Result<(Outcome, Bytes), u32> {
    let mut input = bytes();
    if input.try_reserve(Chunk::SIZE).is_err() {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    input.resize(Chunk::SIZE, 0);
    Chunk { offset }.write_to(&mut input);
    if !push_str(&mut input, name) {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    call(package, op::STREAM, &input, Outcome::SIZE + 8 + room)
}
