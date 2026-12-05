//! Copy-once validation of the private M9 bridge. No SDL/guest addresses
//! survive as references: validated payloads and scalar slots are owned.
use core::mem::offset_of;
use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::NtStatus;
use nt_types::abi::Plain;
use nt_types::platform::{self as wire, CallbackFrame, PlatformCompletion, PlatformRequest};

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
fn copy(mem: &dyn GuestMemory, address: u64, size: u64, min: usize, max: usize) -> Result<Vec<u8>, NtStatus> {
    if size < min as u64 || size > max as u64 {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    address.checked_add(size).ok_or(NtStatus::ACCESS_VIOLATION)?;
    Ok(mem.read_vec(address, size as usize)?)
}
pub fn decode(mem: &dyn GuestMemory, args: &[u64; 16]) -> Result<Request, NtStatus> {
    let b = copy(mem, args[0], args[1], PlatformRequest::SIZE, PlatformRequest::SIZE + wire::MAX_PAYLOAD)?;
    let header = PlatformRequest::read_from(&b).expect("validated size");
    if header.version != wire::VERSION {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    let operation = header.operation;
    let payload = header.length as usize;
    if PlatformRequest::SIZE.checked_add(payload) != Some(b.len()) {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !matches!(operation, wire::IDENTITY | wire::INITIALIZE_VIDEO) {
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    if operation == wire::INITIALIZE_VIDEO && payload != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let timeout_ms = header.timeout_ms;
    if timeout_ms == 0 || timeout_ms > 30_000 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let capacity = usize::try_from(args[3]).map_err(|_| NtStatus::INFO_LENGTH_MISMATCH)?;
    if !(PlatformCompletion::SIZE..=wire::MAX_COMPLETION).contains(&capacity)
        || capacity < PlatformCompletion::SIZE + payload.max(if operation == wire::INITIALIZE_VIDEO { 7 } else { 0 })
    {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    args[2].checked_add(args[3]).ok_or(NtStatus::ACCESS_VIOLATION)?;
    let output = crate::out_ptr(args[2], 8)?;
    Ok(Request {
        operation,
        timeout_ms,
        generation: header.generation,
        request_id: header.request_id,
        payload: b[PlatformRequest::SIZE..].to_vec(),
        output,
        capacity,
    })
}
pub fn decode_callback(mem: &dyn GuestMemory, args: &[u64; 16]) -> Result<Callback, NtStatus> {
    const HEADER: usize = offset_of!(CallbackFrame, args);
    let b = copy(mem, args[2], args[3], HEADER, CallbackFrame::SIZE)?;
    // The slots past the length the call gave are not sent: zero here.
    let mut whole = [0; CallbackFrame::SIZE];
    whole[..b.len()].copy_from_slice(&b);
    let frame = CallbackFrame::read_from(&whole).expect("a whole frame");
    if frame.version != wire::VERSION {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    let count = frame.count as usize;
    let float_mask = frame.float_mask;
    if count > wire::MAX_CALLBACK_ARGS || HEADER.checked_add(count * 8) != Some(b.len()) {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if frame.reserved != 0 || float_mask & !((1u32 << count) - 1) != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    Ok(Callback {
        entry: args[0],
        module: args[1],
        arguments: frame.args[..count].to_vec(),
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
