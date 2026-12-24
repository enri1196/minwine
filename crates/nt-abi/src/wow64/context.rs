//! `NtGetContextThread` and `NtSetContextThread` from 32-bit code (D1190):
//! the x86 `CONTEXT` at the edge, minwine's marked x64 form of it
//! ([`Context::X86`]) behind it. The caller's structure may be anywhere and
//! at any alignment, and its `ExtendedRegisters` need to be there only when
//! `CONTEXT_EXTENDED_REGISTERS` selects them (both inferred: what Windows'
//! `wow64.dll` refuses here is not documented, probe
//! `m11_wow64_context_probe`).

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr, to_bytes};
use nt_types::NtStatus;
use nt_types::abi::{Context, Context32, Plain};

use super::{Fixup, Thunk};

const LEGACY: usize = Context32::LEGACY_SIZE;

/// The caller's `CONTEXT` at `p`; what its flags do not select may be
/// missing past the first 0xCC bytes.
fn read(mem: &dyn GuestMemory, p: u64) -> Result<Context32, NtStatus> {
    let av = |_| NtStatus::ACCESS_VIOLATION;
    let mut image = [0u8; Context32::SIZE];
    mem.read(p, &mut image[..LEGACY]).map_err(av)?;
    let flags = Context32::read_from(&image).unwrap_or_default().context_flags;
    if selects_extended(flags) {
        mem.read(p + LEGACY as u64, &mut image[LEGACY..]).map_err(av)?;
    }
    Ok(Context32::read_from(&image).unwrap_or_default())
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
    let flags = c.context_flags & !Context::AMD64;
    c.copy_parts(&answer, flags);
    // The bits the conversion took off are the caller's.
    c.context_flags = answer.context_flags | c.context_flags & (Context::AMD64 | Context::X86);
    let image = to_bytes(&c);
    let len = if selects_extended(flags) { Context32::SIZE } else { LEGACY };
    mem.write(guest, &image[..len]).map_err(av)
}
