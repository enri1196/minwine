//! `NtSetInformationProcess(ProcessInstrumentationCallback)` from 32-bit code
//! (D1192): the callback's 4-byte address, or the 12-byte
//! `{Version, Reserved, Callback}`, as the x64 forms the handler takes. The
//! callback itself is entered by the 32-bit ntdll, as 32-bit code.

use guest_mem::{GuestMemoryExt, to_bytes};
use nt_types::NtStatus;
use nt_types::procinfo::InstrumentationCallback;

use super::{Thunk, info};

/// `Version` of a 32-bit callback, as public write-ups give it (inferred).
const VERSION_X86: u32 = 1;

/// Arguments 2 and 3 of the call. Any other length passes as 0 without the
/// buffer, which the handler refuses for its length, whatever the buffer's
/// alignment is; memory that cannot be read fails here, before a 4 or a 12
/// could reach the handler as a length.
pub(super) fn set(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    let len = t.call.args[3] as u32;
    if !matches!(len, 4 | 12) {
        (t.call.args[2], t.call.args[3]) = (0, 0);
        return Ok(());
    }
    if t.mem.read_vec(t.call.args[2], len as usize).is_err() {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    match len {
        12 => {
            info::widen_struct::<InstrumentationCallback>(t, [2, 3])?;
            let at = guest_mem::GuestPtr::<InstrumentationCallback>::new(t.call.args[2]);
            if t.call.args[3] == 16
                && let Ok(i) = t.mem.read_pod(at)
                && i.version == VERSION_X86
            {
                t.call.args[2] = t.put(&to_bytes(&InstrumentationCallback { version: 0, ..i }))?;
            }
        }
        _ => info::widen_ptr(t, [2, 3], false)?,
    }
    Ok(())
}
