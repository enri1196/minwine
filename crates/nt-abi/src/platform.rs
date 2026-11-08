//! Copy-once validation of the private M9 bridge. No SDL/guest addresses
//! survive as references: validated payloads and scalar slots are owned.
use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::{NtStatus, platform as wire};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub operation: u32,
    pub timeout_ms: u32,
    pub generation: u64,
    pub request_id: u64,
    pub payload: Vec<u8>,
    pub output: GuestPtr<u8>,
    pub capacity: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Callback {
    pub entry: u64,
    pub module: u64,
    pub arguments: Vec<u64>,
    pub float_mask: u32,
    pub output: GuestPtr<u64>,
}
fn word(b: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(b[offset..offset + 4].try_into().expect("validated size"))
}
fn quad(b: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(b[offset..offset + 8].try_into().expect("validated size"))
}
fn copy(mem: &dyn GuestMemory, address: u64, size: u64, min: usize, max: usize) -> Result<Vec<u8>, NtStatus> {
    if size < min as u64 || size > max as u64 {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    address.checked_add(size).ok_or(NtStatus::ACCESS_VIOLATION)?;
    Ok(mem.read_vec(address, size as usize)?)
}
pub fn decode(mem: &dyn GuestMemory, args: &[u64; 16]) -> Result<Request, NtStatus> {
    let b = copy(mem, args[0], args[1], wire::HEADER_SIZE, wire::HEADER_SIZE + wire::MAX_PAYLOAD)?;
    if word(&b, 0) != wire::VERSION {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    let operation = word(&b, 4);
    let payload = word(&b, 8) as usize;
    if wire::HEADER_SIZE.checked_add(payload) != Some(b.len()) {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !matches!(operation, wire::IDENTITY | wire::INITIALIZE_VIDEO) {
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    if operation == wire::INITIALIZE_VIDEO && payload != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let timeout_ms = word(&b, 12);
    if timeout_ms == 0 || timeout_ms > 30_000 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let capacity = usize::try_from(args[3]).map_err(|_| NtStatus::INFO_LENGTH_MISMATCH)?;
    if !(wire::COMPLETION_SIZE..=wire::MAX_COMPLETION).contains(&capacity)
        || capacity < wire::COMPLETION_SIZE + payload.max(if operation == wire::INITIALIZE_VIDEO { 7 } else { 0 })
    {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    args[2].checked_add(args[3]).ok_or(NtStatus::ACCESS_VIOLATION)?;
    let output = crate::out_ptr(args[2], 8)?;
    Ok(Request {
        operation,
        timeout_ms,
        generation: quad(&b, 16),
        request_id: quad(&b, 24),
        payload: b[wire::HEADER_SIZE..].to_vec(),
        output,
        capacity,
    })
}
pub fn decode_callback(mem: &dyn GuestMemory, args: &[u64; 16]) -> Result<Callback, NtStatus> {
    let b = copy(mem, args[2], args[3], wire::CALLBACK_HEADER, wire::CALLBACK_HEADER + wire::MAX_CALLBACK_ARGS * 8)?;
    if word(&b, 0) != wire::VERSION {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    let count = word(&b, 4) as usize;
    let float_mask = word(&b, 8);
    if count > 16 || wire::CALLBACK_HEADER.checked_add(count * 8) != Some(b.len()) {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if word(&b, 12) != 0 || float_mask & !((1u32 << count) - 1) != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    Ok(Callback {
        entry: args[0],
        module: args[1],
        arguments: b[16..].chunks_exact(8).map(|v| u64::from_le_bytes(v.try_into().expect("slot"))).collect(),
        float_mask,
        output: crate::out_ptr(args[4], 8)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use guest_mem::{GuestMemory, VecMemory};
    #[test]
    fn strict_sizes_overflow_versions_and_owned_copy() {
        let mem = VecMemory::new();
        mem.map(0x1000, 0x4000);
        let mut b = vec![0; 35];
        b[0..4].copy_from_slice(&1u32.to_le_bytes());
        b[4..8].copy_from_slice(&1u32.to_le_bytes());
        b[8..12].copy_from_slice(&3u32.to_le_bytes());
        b[12..16].copy_from_slice(&10u32.to_le_bytes());
        b[32..].copy_from_slice(b"abc");
        mem.write(0x1000, &b).unwrap();
        let mut a = [0; 16];
        a[..4].copy_from_slice(&[0x1000, 35, 0x2000, 67]);
        let r = decode(&mem, &a).unwrap();
        mem.write(0x1020, b"xxx").unwrap();
        assert_eq!(r.payload, b"abc");
        for length in [0, 31, 34, 36, u64::MAX] {
            a[1] = length;
            assert!(decode(&mem, &a).is_err(), "{length}");
        }
        a[1] = 35;
        a[0] = u64::MAX - 4;
        assert_eq!(decode(&mem, &a), Err(NtStatus::ACCESS_VIOLATION));
        a[0] = 0x1000;
        a[2] = u64::MAX - 7;
        assert_eq!(decode(&mem, &a), Err(NtStatus::ACCESS_VIOLATION));
        a[2] = 0x2000;
        a[3] = 66;
        assert_eq!(decode(&mem, &a), Err(NtStatus::INFO_LENGTH_MISMATCH));
        a[3] = 67;
        mem.write(0x1000, &2u32.to_le_bytes()).unwrap();
        assert_eq!(decode(&mem, &a), Err(NtStatus::NOT_SUPPORTED));
    }
    #[test]
    fn callback_counts_masks_bad_pointers_and_exact_length() {
        let mem = VecMemory::new();
        mem.map(0x1000, 0x4000);
        let mut b = [0; 144];
        b[0..4].copy_from_slice(&1u32.to_le_bytes());
        b[4..8].copy_from_slice(&16u32.to_le_bytes());
        mem.write(0x1000, &b).unwrap();
        let mut a = [0; 16];
        a[2] = 0x1000;
        a[3] = 144;
        a[4] = 0x2000;
        assert_eq!(decode_callback(&mem, &a).unwrap().arguments.len(), 16);
        mem.write(0x1004, &17u32.to_le_bytes()).unwrap();
        assert_eq!(decode_callback(&mem, &a), Err(NtStatus::INFO_LENGTH_MISMATCH));
        mem.write(0x1004, &0u32.to_le_bytes()).unwrap();
        a[3] = 16;
        mem.write(0x1008, &1u32.to_le_bytes()).unwrap();
        assert_eq!(decode_callback(&mem, &a), Err(NtStatus::INVALID_PARAMETER));
        a[2] = u64::MAX - 8;
        assert_eq!(decode_callback(&mem, &a), Err(NtStatus::ACCESS_VIOLATION));
    }
}
