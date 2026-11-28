//! Private owned platform bridge (D231). Not a Windows export. Byte slices
//! remain borrowed only until the synchronous gate returns; host copies them.
use nt_types::{NtStatus, RawCall, Sysno};
pub fn request(envelope: &[u8], completion: &mut [u8]) -> NtStatus {
    crate::ptr::gate_call(&RawCall::new(
        Sysno::MinwinePlatformRequest,
        &[envelope.as_ptr() as u64, envelope.len() as u64, completion.as_mut_ptr() as u64, completion.len() as u64],
    ))
}
