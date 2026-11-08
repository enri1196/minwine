//! Fixed private bridge copy; Win32 pointer arguments are consumed by the adapter.
use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::{NtStatus, window as wire};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub operation: u32,
    pub args: [u64; 12],
    pub output: GuestPtr<u8>,
}
pub fn decode(mem: &dyn GuestMemory, a: &[u64; 16]) -> Result<Request, NtStatus> {
    let operation = u32::try_from(a[0]).map_err(|_| NtStatus::INVALID_PARAMETER)?;
    if !(wire::REGISTER..=wire::TRANSLATE).contains(&operation) {
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    a[1].checked_add(wire::ARG_BYTES as u64).ok_or(NtStatus::ACCESS_VIOLATION)?;
    a[2].checked_add(wire::RESULT_BYTES as u64).ok_or(NtStatus::ACCESS_VIOLATION)?;
    let b = mem.read_vec(a[1], wire::ARG_BYTES)?;
    let mut args = [0; 12];
    for (dst, src) in args.iter_mut().zip(b.chunks_exact(8)) {
        *dst = u64::from_le_bytes(src.try_into().expect("slot"));
    }
    Ok(Request { operation, args, output: crate::out_ptr(a[2], 8)? })
}
#[cfg(test)]
mod tests {
    use super::*;
    use guest_mem::VecMemory;
    #[test]
    fn bad_pointers_shapes_and_owned_arguments() {
        let m = VecMemory::new();
        m.map(0x1000, 0x1000);
        let mut a = [0; 16];
        a[..3].copy_from_slice(&[1, 0x1000, 0x1800]);
        assert_eq!(decode(&m, &a).unwrap().args, [0; 12]);
        a[1] = 0x1ff0;
        assert_eq!(decode(&m, &a), Err(NtStatus::ACCESS_VIOLATION));
        a[1] = u64::MAX - 4;
        assert_eq!(decode(&m, &a), Err(NtStatus::ACCESS_VIOLATION));
        a[1] = 0x1000;
        a[2] = 0;
        assert!(decode(&m, &a).is_err());
        a[0] = u64::MAX;
        assert_eq!(decode(&m, &a), Err(NtStatus::INVALID_PARAMETER));
    }
}
