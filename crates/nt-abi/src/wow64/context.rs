//! `NtGetContextThread` and `NtSetContextThread` from 32-bit code (D1190):
//! the x86 `CONTEXT` at the edge, minwine's marked x64 form of it
//! ([`Context::X86`]) behind it. As in native run 51756426351 (D1250), the
//! caller's structure is 4-byte aligned, and its `ExtendedRegisters` need to
//! be there only when `CONTEXT_EXTENDED_REGISTERS` selects them.

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr, to_bytes};
use nt_types::NtStatus;
use nt_types::abi::{Context, Context32, Plain};

use super::{Fixup, Thunk};

const LEGACY: usize = Context32::LEGACY_SIZE;

/// The caller's `CONTEXT` at `p`, its flags as
/// [`Context32::asked_parts`] takes them; what they do not select may be
/// missing past the first 0xCC bytes.
fn read(mem: &dyn GuestMemory, p: u64) -> Result<Context32, NtStatus> {
    if !p.is_multiple_of(4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let av = |_| NtStatus::ACCESS_VIOLATION;
    let mut image = [0u8; Context32::SIZE];
    mem.read(p, &mut image[..LEGACY]).map_err(av)?;
    let given = Context32::read_from(&image).unwrap_or_default().context_flags;
    let flags = Context32::asked_parts(given).ok_or(NtStatus::INVALID_PARAMETER)?;
    if selects_extended(flags) {
        mem.read(p + LEGACY as u64, &mut image[LEGACY..]).map_err(av)?;
    }
    Ok(Context32 { context_flags: flags, ..Context32::read_from(&image).unwrap_or_default() })
}

fn selects_extended(flags: u32) -> bool {
    flags & Context32::EXTENDED_REGISTERS == Context32::EXTENDED_REGISTERS
}

/// Argument 1 of the call, in the thunk area; `get` writes it back. A set's
/// EFLAGS and selectors are cut here, so that a get before the thread runs
/// shows what it will have.
pub(super) fn context(t: &mut Thunk<'_>, get: bool) -> Result<(), NtStatus> {
    let guest = t.call.args[1];
    let mut given = read(t.mem, guest)?;
    if !get {
        given.eflags = Context32::user_eflags(given.eflags);
        (given.seg_cs, given.seg_fs) = (Context32::USER_CS, Context32::USER_FS);
        (given.seg_ss, given.seg_ds) = (Context32::USER_DS, Context32::USER_DS);
        (given.seg_es, given.seg_gs) = (Context32::USER_DS, Context32::USER_DS);
    }
    let scratch = t.put(&to_bytes(&given.to_wide()))?;
    t.call.args[1] = scratch;
    if get {
        t.fixups.push(Fixup::Context { scratch, guest });
    }
    Ok(())
}

/// The parts the caller's flags select, from the handler's answer at
/// `scratch`, and the flags themselves.
pub(super) fn finish(mem: &dyn GuestMemory, scratch: u64, guest: u64) -> Result<(), NtStatus> {
    let av = |_| NtStatus::ACCESS_VIOLATION;
    let answer = Context32::from_wide(&mem.read_pod(GuestPtr::<Context>::new(scratch)).map_err(av)?);
    let mut c = read(mem, guest)?;
    let flags = c.context_flags;
    c.copy_parts(&answer, flags);
    c.context_flags = answer.context_flags;
    let image = to_bytes(&c);
    let len = if selects_extended(flags) { Context32::SIZE } else { LEGACY };
    mem.write(guest, &image[..len]).map_err(av)
}
