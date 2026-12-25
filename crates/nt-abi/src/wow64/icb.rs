//! `NtSetInformationProcess(ProcessInstrumentationCallback)` from 32-bit code
//! (D1192, D1253): the first 4 bytes are the callback's address, whatever the
//! length, and reach the handler as the x64 address form. The
//! `{Version, Reserved, Callback}` form is not read as one: native run
//! 51756426351 cleared the callback with `{0, 0, address}` and crashed with
//! `{1, 0, address}`. The callback itself is entered by the 32-bit ntdll, as
//! 32-bit code.

use guest_mem::GuestMemoryExt;
use nt_types::NtStatus;

use super::Thunk;

/// Arguments 2 and 3 of the call. A length below 4 passes as 0 without the
/// buffer, which the handler refuses for its length (0 was observed, 1 to 3
/// are inferred, as are lengths that are no multiple of 4).
pub(super) fn set(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    if (t.call.args[3] as u32) < 4 {
        (t.call.args[2], t.call.args[3]) = (0, 0);
        return Ok(());
    }
    let callback = t.mem.read_u32(t.call.args[2]);
    let callback = callback.map_err(|_| NtStatus::ACCESS_VIOLATION)?;
    (t.call.args[2], t.call.args[3]) = (t.put(&u64::from(callback).to_le_bytes())?, 8);
    Ok(())
}
