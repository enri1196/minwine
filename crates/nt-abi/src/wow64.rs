//! The calls of 32-bit code (WoW64, D1107 option 2; D1112).
//!
//! The 32-bit ntdll builds the same [`RawCall`] record as the 64-bit one:
//! each argument widened to 64 bits, handles sign-extended (D1109). What
//! differs is the structures the arguments point at: a pointer-sized field
//! is 4 bytes in 32-bit code. Each call therefore has one of three kinds:
//!
//! - [`Kind32::Same`]: no argument points at anything with a pointer-sized
//!   field, so the 64-bit decoder takes the call as it is;
//! - [`Kind32::Native32`]: a translation here rewrites the call for the
//!   64-bit decoder and converts its outputs back;
//! - [`Kind32::NoneYet`]: not converted yet, `STATUS_NOT_IMPLEMENTED`
//!   ("fail visibly").
//!
//! Calls move from `NoneYet` as the programs that need them are ported.

use guest_mem::GuestMemory;
use nt_types::abi::{IoStatusBlock, IoStatusBlock32, Plain};
use nt_types::{NtStatus, RawCall, Sysno};

/// How a call from 32-bit code is handled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind32 {
    Same,
    Native32,
    NoneYet,
}

/// The kind of call `nr` from 32-bit code.
pub fn kind(nr: Sysno) -> Kind32 {
    match nr {
        // Handles and plain values only.
        Sysno::NtClose
        | Sysno::NtTerminateProcess
        | Sysno::NtTerminateThread
        | Sysno::NtYieldExecution
        | Sysno::LdrShutdownProcess
        // A byte buffer and its length.
        | Sysno::MinwineLog => Kind32::Same,
        // An IO_STATUS_BLOCK: 8 bytes in 32-bit code, 16 in 64-bit.
        Sysno::NtWriteFile | Sysno::NtReadFile => Kind32::Native32,
        _ => Kind32::NoneYet,
    }
}

/// `IO_STATUS_BLOCK` on x86: `Status`/`Pointer`, then `Information`, 4
/// bytes each, 4-byte aligned.
pub const IO_STATUS_BLOCK32: usize = IoStatusBlock32::SIZE;

/// Written into the scratch block's `Status` before a call: a 64-bit
/// `IO_STATUS_BLOCK` never holds it, since the decoders zero-extend a
/// 32-bit status (`Output::io_status`). Still there after the call, it
/// means the call wrote no status block.
pub const SCRATCH_UNWRITTEN: u64 = u64::MAX;

/// What to do once the 64-bit handler has returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fixup {
    /// Copy the 64-bit `IO_STATUS_BLOCK` at `scratch` to the caller's
    /// 32-bit one at `iosb32`, if the call wrote it.
    IoStatus { scratch: u64, iosb32: u64 },
}

/// A call from 32-bit code, as the 64-bit decoder takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Translated {
    pub call: RawCall,
    pub fixup: Option<Fixup>,
}

/// Translate `call` (number `nr`) from 32-bit code. `scratch` is the
/// calling thread's 16-byte, 8-aligned block for a 64-bit
/// `IO_STATUS_BLOCK` (`TebBlock::wow64_io_status` in its TEB64). `Err` is
/// the status the caller receives; nothing has happened then.
pub fn translate(nr: Sysno, call: &RawCall, scratch: u64, mem: &dyn GuestMemory) -> Result<Translated, NtStatus> {
    match kind(nr) {
        Kind32::Same => Ok(Translated { call: *call, fixup: None }),
        Kind32::NoneYet => Err(NtStatus::NOT_IMPLEMENTED),
        Kind32::Native32 => match nr {
            Sysno::NtWriteFile | Sysno::NtReadFile => transfer(call, scratch, mem),
            _ => Err(NtStatus::NOT_IMPLEMENTED),
        },
    }
}

/// `NtReadFile`/`NtWriteFile(FileHandle, Event, ApcRoutine, ApcContext,
/// IoStatusBlock, Buffer, Length, ByteOffset, Key)`, synchronous only: an
/// event, an APC or a completion context means the status block may be
/// written after the call returns, which the scratch block cannot follow
/// (D1112), so such a call is not converted yet.
fn transfer(call: &RawCall, scratch: u64, mem: &dyn GuestMemory) -> Result<Translated, NtStatus> {
    let a = &call.args;
    if a[1] != 0 || a[2] != 0 || a[3] != 0 {
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    let iosb32 = a[4];
    if iosb32 == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    if !iosb32.is_multiple_of(4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    mem.write(scratch, &SCRATCH_UNWRITTEN.to_le_bytes()).map_err(|_| NtStatus::ACCESS_VIOLATION)?;
    let mut t = *call;
    t.args[4] = scratch;
    Ok(Translated { call: t, fixup: Some(Fixup::IoStatus { scratch, iosb32 }) })
}

/// Finish a translated call whose handler returned `status`: the status
/// the 32-bit caller receives. A status block the caller cannot receive is
/// `STATUS_ACCESS_VIOLATION`, the operation itself done, as
/// [`crate::complete`] does for a 64-bit caller.
pub fn finish(fixup: Option<Fixup>, status: NtStatus, mem: &dyn GuestMemory) -> NtStatus {
    let Some(Fixup::IoStatus { scratch, iosb32 }) = fixup else { return status };
    let mut b = [0u8; IoStatusBlock::SIZE];
    if mem.read(scratch, &mut b).is_err() {
        return NtStatus::ACCESS_VIOLATION;
    }
    let x64 = IoStatusBlock::read_from(&b).expect("the buffer is the block's size");
    if x64.status == SCRATCH_UNWRITTEN {
        return status;
    }
    // `Status` is an NTSTATUS, and `Information` a `ULONG_PTR`, 32 bits
    // wide in 32-bit code.
    let iosb = IoStatusBlock32 { status: x64.status as u32, information: x64.information as u32 };
    let mut out = [0u8; IO_STATUS_BLOCK32];
    iosb.write_to(&mut out);
    match mem.write(iosb32, &out) {
        Ok(()) => status,
        Err(_) => NtStatus::ACCESS_VIOLATION,
    }
}

#[cfg(test)]
mod tests;
