use super::*;
use guest_mem::VecMemory;
use nt_types::Handle;
use nt_types::abi::{ProcessBasicInformation, ThreadBasicInformation};

const SCRATCH: u64 = 0x10_0000;
const SCRATCH_LEN: u64 = 0x1_0000;
const IOSB32: u64 = 0x2_0000;
const BUF: u64 = 0x3_0000;
pub(super) const OUT: u64 = 0x4_0000;
/// Named slots past [`OUT`]: an x86 `OBJECT_ATTRIBUTES`, a size, and the
/// x86 return lengths.
const OA_AT: u64 = OUT + 0x40;
const SIZE_AT: u64 = OUT + 4;
const RET_AT: u64 = OUT + 0x100;
const RET8_AT: u64 = OUT + 8;
const RET_FAR: u64 = OUT + 0x800;

pub(super) const CTX: Ctx = Ctx {
    scratch: SCRATCH,
    scratch_len: SCRATCH_LEN,
    peb64: 0x7F00_0000,
    peb32: 0x7F01_0000,
    teb32_delta: 0x2000,
    user_max: 0x7FFE_FFFF,
    fs_redirect: true,
};

pub(super) fn mem() -> VecMemory {
    let m = VecMemory::new();
    m.map(SCRATCH, SCRATCH_LEN as usize);
    m.map(IOSB32, 8);
    m.map_bytes(BUF, b"hello");
    m.map(OUT, 0x1000);
    m
}

pub(super) fn rd(m: &VecMemory, at: u64, n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    m.read(at, &mut b).unwrap();
    b
}

fn write_call(iosb: u64) -> RawCall {
    RawCall::new(Sysno::NtWriteFile, &[Handle::STD_OUTPUT.0, 0, 0, 0, iosb, BUF, 5, 0, 0])
}

pub(super) fn tr(nr: Sysno, args: &[u64], m: &VecMemory) -> Result<Translated, NtStatus> {
    translate(nr, &RawCall::new(nr, args), &CTX, m)
}

#[test]
fn every_table_entry_has_its_calls_argument_count() {
    for n in 0..512 {
        let Some(nr) = Sysno::from_raw(n) else { continue };
        if let Some(s) = shapes(nr) {
            assert_eq!(s.len(), nr.desc().argc as usize, "{nr:?}");
        }
    }
}

#[test]
fn calls_are_the_same_or_converted() {
    assert_eq!(kind(Sysno::NtTerminateProcess), Kind32::Same);
    assert_eq!(kind(Sysno::MinwineLog), Kind32::Same);
    assert_eq!(kind(Sysno::NtWriteFile), Kind32::Native32);
    assert_eq!(kind(Sysno::NtCreateFile), Kind32::Native32);
    assert_eq!(kind(Sysno::NtQueryInformationProcess), Kind32::Native32);
    // Another thread's x86 CONTEXT (D1190).
    assert_eq!(kind(Sysno::NtGetContextThread), Kind32::Native32);
    assert_eq!(kind(Sysno::NtQueueApcThread), Kind32::Same);
    let m = mem();
    let c = RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, 7]);
    let t = translate(Sysno::NtTerminateProcess, &c, &CTX, &m).unwrap();
    assert_eq!((t.call, t.fixups.len(), t.answer), (c, 0, None));
}

#[test]
fn a_status_block_keeps_the_callers_address_and_is_written_in_the_x86_layout() {
    let m = mem();
    m.map(IOSB32 + 8, 8);
    m.write(IOSB32 + 8, &[0xAA; 8]).unwrap();
    let t = translate(Sysno::NtWriteFile, &write_call(IOSB32), &CTX, &m).unwrap();
    let block = t.call.args[4];
    assert_eq!((block, t.call.args[5], t.call.args[6]), (crate::iosb32(IOSB32 as u32), BUF, 5));
    assert!(t.fixups.is_empty(), "a pended request writes it long after the call");
    let o = crate::Output::io_status(crate::io_status_ptr(block).unwrap(), NtStatus::BUFFER_OVERFLOW, 5);
    m.write(o.addr, &o.data).unwrap();
    assert_eq!(rd(&m, IOSB32, 8), [5, 0, 0, 0x80, 5, 0, 0, 0]);
    let b = crate::IosbImage::new(block, NtStatus::BUFFER_OVERFLOW, 5);
    assert_eq!(b.status(), (IOSB32, &[5, 0, 0, 0x80][..]));
    assert_eq!(b.information(), (IOSB32 + 4, &[5, 0, 0, 0][..]));
    // The x64 form, for 64-bit code.
    let b = crate::IosbImage::new(IOSB32, NtStatus::SUCCESS, 1 << 33);
    assert_eq!(b.information(), (IOSB32 + 8, &[0, 0, 0, 0, 2, 0, 0, 0][..]));
    // A cancel names the request by the same address.
    let c = tr(Sysno::NtCancelIoFileEx, &[8, IOSB32, OUT], &m).unwrap();
    assert_eq!(c.call.args[1], block);
    assert_eq!(tr(Sysno::NtCancelIoFileEx, &[8, 0, OUT], &m).unwrap().call.args[1], 0);
}

#[test]
fn an_unwritten_status_block_is_left_alone() {
    let m = mem();
    m.write(IOSB32, &[0xAA; 8]).unwrap();
    let t = translate(Sysno::NtWriteFile, &write_call(IOSB32), &CTX, &m).unwrap();
    // The handler refused the call before writing anything.
    assert_eq!(finish(&t.fixups, NtStatus::INVALID_HANDLE, &CTX, &m), NtStatus::INVALID_HANDLE);
    assert_eq!(rd(&m, IOSB32, 8), [0xAA; 8]);
}

#[test]
fn a_pointer_the_thunk_cannot_read_passes_on_for_the_handler_to_refuse() {
    let m = mem();
    for (p, refused) in [(0, NtStatus::ACCESS_VIOLATION), (IOSB32 + 2, NtStatus::DATATYPE_MISALIGNMENT)] {
        let t = translate(Sysno::NtWriteFile, &write_call(p), &CTX, &m).unwrap();
        assert_eq!(t.call.args[4], p);
        assert!(t.fixups.is_empty());
        assert_eq!(crate::io_status_ptr(p).unwrap_err(), refused);
    }
    // An unmapped one faults where the handler writes it.
    let t = translate(Sysno::NtWriteFile, &write_call(0x7000_0000), &CTX, &m).unwrap();
    let o = crate::Output::io_status(crate::io_status_ptr(t.call.args[4]).unwrap(), NtStatus::SUCCESS, 5);
    assert_eq!(o.addr, 0x7000_0000);
    assert!(m.write(o.addr, &o.data).is_err());
    // A 4-aligned block is enough on x86.
    let t = translate(Sysno::NtWriteFile, &write_call(0x2_1004), &CTX, &m).unwrap();
    assert!(crate::io_status_ptr(t.call.args[4]).is_ok());
}

#[test]
fn apc_routines_pass_as_they_are() {
    let m = mem();
    let mut c = write_call(IOSB32);
    (c.args[1], c.args[2], c.args[3]) = (0x44, 0x40_1000, 0x40_2000);
    let t = translate(Sysno::NtWriteFile, &c, &CTX, &m).unwrap();
    assert_eq!(t.call.args[1..4], [0x44, 0x40_1000, 0x40_2000]);
    // The APC's IoStatusBlock argument is the marked address, whose low half
    // ntdll passes on (D1143).
    assert_eq!(t.call.args[4] as u32, IOSB32 as u32);
    let c = RawCall::new(Sysno::NtSetTimer, &[0x44, OUT, 0x40_1000, 5, 0, 0, 0]);
    assert_eq!(translate(Sysno::NtSetTimer, &c, &CTX, &m).unwrap().call, c);
}

#[test]
fn a_huge_information_value_keeps_its_low_32_bits() {
    let m = mem();
    let t = translate(Sysno::NtReadFile, &write_call(IOSB32), &CTX, &m).unwrap();
    let block = crate::io_status_ptr(t.call.args[4]).unwrap();
    let o = crate::Output::io_status(block, NtStatus(0x8000_0005), 0x1_0000_0010);
    m.write(o.addr, &o.data).unwrap();
    assert_eq!(rd(&m, IOSB32, 8), [5, 0, 0, 0x80, 0x10, 0, 0, 0]);
}

#[test]
fn object_attributes_and_their_name_are_widened_and_the_handle_narrowed() {
    let m = mem();
    // UNICODE_STRING32 at OUT+0x100 over "Ev" at OUT+0x200; the
    // OBJECT_ATTRIBUTES32 at OUT+0x40, root directory -1.
    m.write(OUT + 0x200, &[b'E', 0, b'v', 0]).unwrap();
    m.write_pod(GuestPtr::new(RET_AT), &UnicodeString32 { length: 4, maximum_length: 4, buffer: (OUT + 0x200) as u32 })
        .unwrap();
    let oa = ObjectAttributes32 {
        length: 24,
        root_directory: u32::MAX,
        object_name: (RET_AT) as u32,
        attributes: 0x40,
        security_descriptor: 0,
        security_quality_of_service: 0,
    };
    m.write_pod(GuestPtr::new(OA_AT), &oa).unwrap();
    m.write_u32(OUT, 0xCCCC_CCCC).unwrap();
    let t = tr(Sysno::NtCreateEvent, &[OUT, 0x1F_0003, OA_AT, 0, 0], &m).unwrap();
    let oa64: ObjectAttributes = m.read_pod(GuestPtr::new(t.call.args[2])).unwrap();
    assert_eq!(oa64.length as usize, ObjectAttributes::SIZE);
    assert_eq!(oa64.root_directory, u64::MAX, "sign-extended");
    assert_eq!(oa64.attributes, 0x40);
    let name: UnicodeString = m.read_pod(GuestPtr::new(oa64.object_name)).unwrap();
    assert_eq!((name.length, name.buffer.addr()), (4, OUT + 0x200));
    // The handler writes a handle into the 8-byte slot.
    let slot = t.call.args[0];
    assert_eq!(m.read_u64(slot).unwrap(), 0xFFFF_FFFF_CCCC_CCCC, "read in, sign-extended");
    m.write_u64(slot, 0x1234).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    assert_eq!(m.read_u32(OUT).unwrap(), 0x1234);
    // A wrong length reaches the decoder as one it refuses.
    m.write_u32(OA_AT, 48).unwrap();
    let t = tr(Sysno::NtCreateEvent, &[OUT, 0x1F_0003, OA_AT, 0, 0], &m).unwrap();
    let oa64: ObjectAttributes = m.read_pod(GuestPtr::new(t.call.args[2])).unwrap();
    assert_eq!(oa64.length, 0);
}

#[test]
fn an_allocation_reads_and_writes_back_its_base_and_size() {
    let m = mem();
    m.write_u32(OUT, 0).unwrap();
    m.write_u32(SIZE_AT, 0x1_0000).unwrap();
    let t = tr(Sysno::NtAllocateVirtualMemory, &[Handle::CURRENT_PROCESS.0, OUT, 0, SIZE_AT, 0x3000, 4], &m).unwrap();
    assert_eq!(m.read_u64(t.call.args[3]).unwrap(), 0x1_0000);
    m.write_u64(t.call.args[1], 0x50_0000).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    assert_eq!((m.read_u32(OUT).unwrap(), m.read_u32(SIZE_AT).unwrap()), (0x50_0000, 0x1_0000));
}

#[test]
fn a_wait_on_several_handles_gets_them_sign_extended() {
    let m = mem();
    m.write(OUT, &[0x10, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF]).unwrap();
    let t = tr(Sysno::NtWaitForMultipleObjects, &[2, OUT, 0, 0, 0], &m).unwrap();
    assert_eq!(rd(&m, t.call.args[1], 16), [0x10, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
}

#[test]
fn process_basic_information_is_narrowed_with_the_peb32() {
    let m = mem();
    let t = tr(Sysno::NtQueryInformationProcess, &[Handle::CURRENT_PROCESS.0, 0, OUT, 24, RET_AT], &m).unwrap();
    assert_eq!(t.call.args[3] as usize, ProcessBasicInformation::SIZE);
    let pbi = ProcessBasicInformation {
        peb_base_address: CTX.peb64,
        affinity_mask: 0xF,
        base_priority: 8,
        unique_process_id: 0x20,
        ..Default::default()
    };
    m.write_pod(GuestPtr::new(t.call.args[2]), &pbi).unwrap();
    m.write_u32(t.call.args[4], ProcessBasicInformation::SIZE as u32).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    let x86 = rd(&m, OUT, 24);
    let w = |i: usize| u32::from_le_bytes(x86[i..i + 4].try_into().unwrap());
    // ExitStatus, PebBaseAddress, AffinityMask, BasePriority, UniqueProcessId.
    assert_eq!([w(0), w(4), w(8), w(12), w(16)], [0, CTX.peb32 as u32, 0xF, 8, 0x20]);
    assert_eq!(m.read_u32(RET_AT).unwrap(), 24);
}

#[test]
fn a_short_buffer_is_told_the_x86_length() {
    let m = mem();
    let t = tr(Sysno::NtQuerySystemInformation, &[0, OUT, 8, RET_AT], &m).unwrap();
    assert_eq!(t.answer, Some(NtStatus::INFO_LENGTH_MISMATCH));
    assert_eq!(m.read_u32(RET_AT).unwrap(), 44);
}

/// D1645: a class's checks are the ones of its x86 row (run 52788880156).
#[test]
fn an_information_class_is_checked_as_32_bit_code_has_it() {
    let m = mem();
    let ended = |nr, args: &[u64]| {
        m.write_u32(RET_AT, !0).unwrap();
        let t = tr(nr, args, &m)?;
        Ok((t.answer, m.read_u32(RET_AT).unwrap()))
    };
    let (sys, process, ex) =
        (Sysno::NtQuerySystemInformation, Sysno::NtQueryInformationProcess, Sysno::NtQuerySystemInformationEx);
    let me = Handle::CURRENT_PROCESS.0;
    // No class of that number, whatever the rest is.
    assert_eq!(ended(sys, &[4000, 0, 0, 0]), Err(NtStatus::INVALID_INFO_CLASS));
    assert_eq!(ended(process, &[0, 4000, OUT + 1, 4, 0]), Err(NtStatus::INVALID_INFO_CLASS));
    // Its own length, told by the system call only.
    let short = Some(NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(ended(sys, &[0, OUT, 64, RET_AT]), Ok((short, 44)));
    assert_eq!(ended(process, &[me, 0, OUT, 48, RET_AT]), Ok((short, !0)));
    // A class that WOW64 converts takes any address; one that it passes on
    // does not.
    assert_eq!(ended(sys, &[28, OUT + 2, 12, RET_AT]).map(|r| r.0), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert_eq!(ended(sys, &[0, OUT + 2, 44, RET_AT]).map(|r| r.0), Ok(None));
    assert_eq!(ended(process, &[me, 38, OUT + 2, 16, RET_AT]).map(|r| r.0), Ok(None));
    // A class that Windows answers and minwine does not.
    assert_eq!(ended(sys, &[2, OUT, 344, RET_AT]).map(|r| r.0), Ok(Some(NtStatus::NOT_IMPLEMENTED)));
    // Succeeds with nothing written.
    assert_eq!(ended(sys, &[51, OUT, 128, RET_AT]), Ok((Some(NtStatus::SUCCESS), 0)));
    // The Ex call: the class, where 64-bit code hears of its input first.
    assert_eq!(ended(ex, &[4000, 0, 0, OUT, 0, RET_AT]), Err(NtStatus::INVALID_INFO_CLASS));
    assert_eq!(ended(ex, &[175, 0, 0, OUT, 0, RET_AT]), Err(NtStatus::INVALID_PARAMETER));
}

#[test]
fn a_cpu_set_query_widens_its_process_handle() {
    let m = mem();
    m.write_u32(OUT, u32::MAX).unwrap();
    let a = [175, OUT, 4, OUT + 0x200, 0x100, RET_AT];
    let t = tr(Sysno::NtQuerySystemInformationEx, &a, &m).unwrap();
    assert_eq!((t.answer, t.call.args[2]), (None, 8));
    assert_eq!(m.read_u64(t.call.args[1]).unwrap(), u64::MAX, "the pseudo handle");
    let gone = [175, 0xF_0000, 4, OUT + 0x200, 0x100, RET_AT];
    assert_eq!(tr(Sysno::NtQuerySystemInformationEx, &gone, &m).err(), Some(NtStatus::ACCESS_VIOLATION));
}

#[test]
fn the_extended_basic_information_is_the_x86_one() {
    use nt_types::procinfo::ProcessExtendedBasicInformation as Long;
    let m = mem();
    let t = tr(Sysno::NtQueryInformationProcess, &[Handle::CURRENT_PROCESS.0, 0, OUT, 32, RET_AT], &m).unwrap();
    assert_eq!(t.call.args[3], 64);
    let long = Long {
        size: 64,
        basic: ProcessBasicInformation { peb_base_address: CTX.peb64, unique_process_id: 0x20, ..Default::default() },
        flags: 2,
        ..Default::default()
    };
    m.write_pod(GuestPtr::new(t.call.args[2]), &long).unwrap();
    m.write_u32(t.call.args[4], 64).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    let x86 = rd(&m, OUT, 32);
    let w = |i: usize| u32::from_le_bytes(x86[i..i + 4].try_into().unwrap());
    // Size, ExitStatus, PebBaseAddress, UniqueProcessId, Flags.
    assert_eq!([w(0), w(4), w(8), w(20), w(28)], [32, 0, CTX.peb32 as u32, 0x20, 2]);
    assert_eq!(m.read_u32(RET_AT).unwrap(), 32);
}

#[test]
fn thread_basic_information_narrows_its_client_id_and_gives_the_teb32() {
    let m = mem();
    let t = tr(Sysno::NtQueryInformationThread, &[Handle::CURRENT_THREAD.0, 0, OUT, 28, 0], &m).unwrap();
    let tbi = ThreadBasicInformation {
        exit_status: 0x103,
        teb_base_address: 0x7EF0_0000,
        client_id: nt_types::abi::ClientId { unique_process: 0x20, unique_thread: 0x24 },
        affinity_mask: 3,
        priority: 9,
        base_priority: -1,
        ..Default::default()
    };
    m.write_pod(GuestPtr::new(t.call.args[2]), &tbi).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    let x86 = rd(&m, OUT, 28);
    let w = |i: usize| u32::from_le_bytes(x86[i..i + 4].try_into().unwrap());
    assert_eq!([w(0), w(4), w(8), w(12), w(16), w(20), w(24)], [0x103, 0x7EF0_2000, 0x20, 0x24, 3, 9, u32::MAX]);
}

#[test]
fn a_process_s_peb32_is_a_4_byte_value_in_32_bit_code() {
    let m = mem();
    let t = tr(Sysno::NtQueryInformationProcess, &[0x44, 26, OUT, 4, RET8_AT], &m).unwrap();
    assert_eq!((t.answer, t.call.args[3]), (None, 8));
    m.write_pod(GuestPtr::new(t.call.args[2]), &0x7FFD_E000u64).unwrap();
    m.write_pod(GuestPtr::new(t.call.args[4]), &8u32).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    assert_eq!((m.read_u32(OUT).unwrap(), m.read_u32(RET8_AT).unwrap()), (0x7FFD_E000, 4));
}

#[test]
fn an_object_name_moves_its_buffer_with_the_shorter_head() {
    let m = mem();
    let t = tr(Sysno::NtQueryObject, &[0x44, 1, OUT, 0x100, RET_FAR], &m).unwrap();
    let (b, len64) = (t.call.args[2], t.call.args[3]);
    assert_eq!(len64, 0x108);
    let name = UnicodeString { length: 4, maximum_length: 6, buffer: nt_types::abi::BuffPtr::new(b + 16) };
    m.write_pod(GuestPtr::new(b), &name).unwrap();
    m.write(b + 16, &[b'\\', 0, b'A', 0, 0, 0]).unwrap();
    m.write_u32(t.call.args[4], 22).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    let s: UnicodeString32 = m.read_pod(GuestPtr::new(OUT)).unwrap();
    assert_eq!((s.length, s.maximum_length, u64::from(s.buffer)), (4, 6, OUT + 8));
    assert_eq!(rd(&m, OUT + 8, 6), [b'\\', 0, b'A', 0, 0, 0]);
    assert_eq!(m.read_u32(RET_FAR).unwrap(), 14);
}

#[test]
fn a_token_user_points_at_its_sid_after_the_shorter_head() {
    let m = mem();
    let t = tr(Sysno::NtQueryInformationToken, &[0x44, 1, OUT, 0x40, RET_FAR], &m).unwrap();
    let b = t.call.args[2];
    let sid = [1u8, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
    m.write_pod(GuestPtr::new(b), &nt_types::abi::SidAndAttributes { sid: b + 16, attributes: 0, _pad: 0 }).unwrap();
    m.write(b + 16, &sid).unwrap();
    m.write_u32(t.call.args[4], 28).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    assert_eq!(m.read_u32(OUT).unwrap() as u64, OUT + 8);
    assert_eq!(rd(&m, OUT + 8, 12), sid);
    assert_eq!(m.read_u32(RET_FAR).unwrap(), 20);
}

/// `TokenRestrictedSids` (11) is a `TOKEN_GROUPS`: the entries start after
/// the count's hole in a 64-bit one, right after the count in a 32-bit one.
#[test]
fn restricting_sids_are_token_groups() {
    let m = mem();
    let t = tr(Sysno::NtQueryInformationToken, &[0x44, 11, OUT, 0x40, RET_FAR], &m).unwrap();
    let b = t.call.args[2];
    let sid = [1u8, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
    m.write_u32(b, 1).unwrap();
    m.write_pod(GuestPtr::new(b + 8), &nt_types::abi::SidAndAttributes { sid: b + 24, attributes: 7, _pad: 0 })
        .unwrap();
    m.write(b + 24, &sid).unwrap();
    m.write_u32(t.call.args[4], 36).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    let head: Vec<u8> = [1, OUT as u32 + 12, 7].iter().flat_map(|v: &u32| v.to_le_bytes()).collect();
    assert_eq!(rd(&m, OUT, 12), head);
    assert_eq!(rd(&m, OUT + 12, 12), sid);
    // None: the count alone.
    let t = tr(Sysno::NtQueryInformationToken, &[0x44, 11, OUT, 0x40, RET_FAR], &m).unwrap();
    m.write_u32(t.call.args[2], 0).unwrap();
    m.write_u32(t.call.args[4], 4).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    assert_eq!((m.read_u32(OUT).unwrap(), m.read_u32(RET_FAR).unwrap()), (0, 4));
    // Asked for the length alone, the handler sees no room.
    let t = tr(Sysno::NtQueryInformationToken, &[0x44, 11, 0, 0, RET_FAR], &m).unwrap();
    assert_eq!((t.call.args[2], t.call.args[3]), (0, 0));
    // `TokenAccessInformation` is another shape.
    let e = tr(Sysno::NtQueryInformationToken, &[0x44, 22, OUT, 0x40, RET_FAR], &m).unwrap_err();
    assert_eq!(e, NtStatus::NOT_IMPLEMENTED);
}

#[test]
fn memory_past_the_32_bit_limit_is_refused_and_a_free_region_ends_there() {
    let m = mem();
    let args = |a: u64| [Handle::CURRENT_PROCESS.0, a, 0, OUT, 28, 0];
    assert_eq!(tr(Sysno::NtQueryVirtualMemory, &args(0x8000_0000), &m).unwrap_err(), NtStatus::INVALID_PARAMETER);
    let t = tr(Sysno::NtQueryVirtualMemory, &args(0x7000_0000), &m).unwrap();
    let mbi = nt_types::abi::MemoryBasicInformation {
        base_address: 0x7000_0000,
        region_size: 0x7FFF_0000_0000,
        state: 0x1_0000,
        protect: 1,
        ..Default::default()
    };
    m.write_pod(GuestPtr::new(t.call.args[3]), &mbi).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    let x86 = rd(&m, OUT, 28);
    let w = |i: usize| u32::from_le_bytes(x86[i..i + 4].try_into().unwrap());
    // BaseAddress, RegionSize, State, Protect.
    assert_eq!([w(0), w(12), w(16), w(20)], [0x7000_0000, 0x0FFF_0000, 0x1_0000, 1]);
}

#[test]
fn a_rename_widens_its_root_handle_and_keeps_its_name() {
    let m = mem();
    // ReplaceIfExists 1, RootDirectory 8, FileNameLength 4, "ab".
    m.write(OUT, &[1, 0, 0, 0, 8, 0, 0, 0, 4, 0, 0, 0, b'a', 0, b'b', 0]).unwrap();
    let t = tr(Sysno::NtSetInformationFile, &[0x44, IOSB32, OUT, 16, 10], &m).unwrap();
    assert_eq!(t.call.args[3], 24);
    let x64 = rd(&m, t.call.args[2], 24);
    assert_eq!(x64, [1, 0, 0, 0, 0, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0, b'a', 0, b'b', 0]);
}

#[test]
fn a_full_thunk_area_refuses_the_call() {
    let m = mem();
    let ctx = Ctx { scratch_len: 16, ..CTX };
    m.write_u32(OUT, 0).unwrap();
    let c = RawCall::new(Sysno::NtAllocateVirtualMemory, &[Handle::CURRENT_PROCESS.0, OUT, 0, OUT, 0x3000, 4]);
    assert_eq!(translate(Sysno::NtAllocateVirtualMemory, &c, &ctx, &m).unwrap_err(), NtStatus::INSUFFICIENT_RESOURCES);
}

#[test]
fn system32_names_syswow64_except_its_exempt_folders_and_sysnative_names_system32() {
    let r = |s: &str, on: bool| {
        super::redirect_system32(&s.encode_utf16().collect::<Vec<_>>(), on).map(|v| String::from_utf16(&v).unwrap())
    };
    assert_eq!(
        r(r"\??\C:\Windows\System32\kernel32.dll", true).as_deref(),
        Some(r"\??\C:\Windows\SysWOW64\kernel32.dll")
    );
    assert_eq!(r(r"\??\c:\WINDOWS\SYSTEM32", true).as_deref(), Some(r"\??\c:\WINDOWS\SysWOW64"));
    assert_eq!(r(r"\SystemRoot\system32\x", true).as_deref(), Some(r"\SystemRoot\SysWOW64\x"));
    assert_eq!(r(r"\??\C:\Windows\System32\kernel32.dll", false), None);
    assert_eq!(r(r"\??\C:\Windows\System32\drivers\etc\hosts", true), None);
    assert_eq!(
        r(r"\??\C:\Windows\System32\drivers\x.sys", true).as_deref(),
        Some(r"\??\C:\Windows\SysWOW64\drivers\x.sys")
    );
    assert_eq!(r(r"\??\C:\Windows\System32\spool\a", true), None);
    assert_eq!(r(r"\??\C:\Windows\System32\spooler", true).as_deref(), Some(r"\??\C:\Windows\SysWOW64\spooler"));
    assert_eq!(
        r(r"\??\C:\Windows\Sysnative\kernel32.dll", true).as_deref(),
        Some(r"\??\C:\Windows\System32\kernel32.dll")
    );
    assert_eq!(
        r(r"\??\C:\Windows\Sysnative\kernel32.dll", false).as_deref(),
        Some(r"\??\C:\Windows\System32\kernel32.dll")
    );
    assert_eq!(r(r"\??\C:\Windows\System32x\a", true), None);
    assert_eq!(r(r"\??\D:\Windows\System32\a", true), None);
}

#[test]
fn a_file_open_under_system32_is_redirected_and_a_key_is_not() {
    let m = mem();
    let name: Vec<u8> = r"\??\C:\Windows\System32\a.dll".encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    m.map(0x5000, 0x1000);
    m.write(0x5000, &name).unwrap();
    let us =
        nt_types::abi::UnicodeString32 { length: name.len() as u16, maximum_length: name.len() as u16, buffer: 0x5000 };
    m.write(0x5100, &guest_mem::to_bytes(&us)).unwrap();
    let oa =
        nt_types::abi::ObjectAttributes32 { length: 24, object_name: 0x5100, attributes: 0x40, ..Default::default() };
    m.write(0x5200, &guest_mem::to_bytes(&oa)).unwrap();
    let read_name = |t: &Translated, oa_arg: usize| {
        let oa: ObjectAttributes = m.read_pod(GuestPtr::new(t.call.args[oa_arg])).unwrap();
        let us: UnicodeString = m.read_pod(GuestPtr::new(oa.object_name)).unwrap();
        let b = rd(&m, us.buffer.addr(), us.length as usize);
        String::from_utf16(&b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap()
    };
    let t = tr(Sysno::NtOpenFile, &[OUT, 1, 0x5200, OUT + 8, 1, 0], &m).unwrap();
    assert_eq!(read_name(&t, 2), r"\??\C:\Windows\SysWOW64\a.dll");
    let t = tr(Sysno::NtOpenKey, &[OUT, 1, 0x5200], &m).unwrap();
    assert_eq!(read_name(&t, 2), r"\??\C:\Windows\System32\a.dll");
}

#[test]
fn a_misaligned_information_buffer_is_bounced_and_copied_back() {
    let m = mem();
    // NtQueryVolumeInformationFile(h, iosb, OUT + 4, 24, class 1).
    let t = tr(Sysno::NtQueryVolumeInformationFile, &[8, IOSB32, OUT + 4, 24, 1], &m).unwrap();
    let bounced = t.call.args[2];
    assert!(bounced.is_multiple_of(8) && bounced != OUT + 4);
    m.write(bounced, &[0xAB; 24]).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    assert_eq!(rd(&m, OUT + 4, 24), vec![0xAB; 24]);
    // An aligned one passes on as it is.
    let t = tr(Sysno::NtQueryVolumeInformationFile, &[8, IOSB32, OUT + 8, 24, 1], &m).unwrap();
    assert_eq!(t.call.args[2], OUT + 8);
}

#[test]
fn a_mutant_owner_is_a_narrowed_client_id() {
    let m = mem();
    let t = tr(Sysno::NtQueryMutant, &[8, 1, OUT, 8, 0], &m).unwrap();
    assert_ne!(t.call.args[2], OUT);
    assert_eq!(t.call.args[3], 16);
    let id = nt_types::abi::ClientId { unique_process: 0x20, unique_thread: 0x24 };
    m.write_pod(GuestPtr::new(t.call.args[2]), &id).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    assert_eq!(rd(&m, OUT, 8), [0x20, 0, 0, 0, 0x24, 0, 0, 0]);
    // MutantBasicInformation is the same on both.
    let t = tr(Sysno::NtQueryMutant, &[8, 0, OUT, 8, 0], &m).unwrap();
    assert_eq!(t.call.args[2], OUT);
}

#[test]
fn a_key_is_opened_in_the_32_bit_view_unless_a_view_is_named() {
    use nt_types::registry::access as acc;
    let m = mem();
    let oa = nt_types::abi::ObjectAttributes32 { length: 24, ..Default::default() };
    m.map(0x5000, 0x1000);
    m.write(0x5200, &guest_mem::to_bytes(&oa)).unwrap();
    for (nr, args) in [
        (Sysno::NtOpenKey, vec![OUT, u64::from(acc::QUERY_VALUE), 0x5200]),
        (Sysno::NtOpenKeyEx, vec![OUT, u64::from(acc::QUERY_VALUE), 0x5200, 0]),
        (Sysno::NtCreateKey, vec![OUT, u64::from(acc::QUERY_VALUE), 0x5200, 0, 0, 0, 0]),
    ] {
        let t = tr(nr, &args, &m).unwrap();
        assert_eq!(t.call.args[1] as u32, acc::QUERY_VALUE | acc::WOW64_32KEY, "{nr:?}");
        let mut named = args.clone();
        named[1] |= u64::from(acc::WOW64_64KEY);
        let t = tr(nr, &named, &m).unwrap();
        assert_eq!(t.call.args[1] as u32, acc::QUERY_VALUE | acc::WOW64_64KEY, "{nr:?}");
    }
    // A name relative to a key: the nt-layer gives it that key's view.
    let oa = nt_types::abi::ObjectAttributes32 { length: 24, root_directory: 0x54, ..Default::default() };
    m.write(0x5200, &guest_mem::to_bytes(&oa)).unwrap();
    let t = tr(Sysno::NtOpenKey, &[OUT, u64::from(acc::QUERY_VALUE), 0x5200], &m).unwrap();
    assert_eq!(t.call.args[1] as u32, acc::QUERY_VALUE);
}

#[test]
fn quota_limits_change_layout_both_ways() {
    use nt_types::procinfo::{PROCESS_QUOTA_LIMITS, QuotaLimits, QuotaLimitsEx};
    let m = mem();
    let class = u64::from(PROCESS_QUOTA_LIMITS);
    let me = Handle::CURRENT_PROCESS.0;
    let x86: Vec<u8> = (1..=14u32).flat_map(u32::to_le_bytes).collect();
    m.write(OUT, &x86).unwrap();
    // The long form, the short one, and neither.
    let t = tr(Sysno::NtSetInformationProcess, &[me, class, OUT, 56], &m).unwrap();
    assert_eq!(t.call.args[3], 88);
    let e: QuotaLimitsEx = m.read_pod(GuestPtr::new(t.call.args[2])).unwrap();
    assert_eq!((e.min_working_set, e.max_working_set, e.pagefile), (3, 4, 5));
    assert_eq!((e.time_limit, e.working_set_limit, e.flags, e.cpu_rate_limit), (7 | 8 << 32, 9, 13, 14));
    let t = tr(Sysno::NtSetInformationProcess, &[me, class, OUT, 32], &m).unwrap();
    assert_eq!(t.call.args[3], 48);
    let q: QuotaLimits = m.read_pod(GuestPtr::new(t.call.args[2])).unwrap();
    assert_eq!((q.paged_pool, q.pagefile, q.time_limit), (1, 5, 7 | 8 << 32));
    let refused = tr(Sysno::NtSetInformationProcess, &[me, class, OUT, 88], &m).unwrap();
    assert_eq!(refused.call.args[3], 0, "the x64 size");
    for (len, x64) in [(56u64, guest_mem::to_bytes(&e)), (32, guest_mem::to_bytes(&q))] {
        let t = tr(Sysno::NtQueryInformationProcess, &[me, class, OUT + 0x200, len, RET_AT], &m).unwrap();
        assert_eq!(t.call.args[3], x64.len() as u64);
        m.write(t.call.args[2], &x64).unwrap();
        m.write_u32(t.call.args[4], x64.len() as u32).unwrap();
        assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
        assert_eq!(rd(&m, OUT + 0x200, 20), x86[..20]);
        assert_eq!(rd(&m, OUT + 0x218, 8), x86[24..32]);
        assert_eq!(m.read_u32(RET_AT).unwrap(), len as u32);
    }
}

#[test]
fn a_32_bit_instrumentation_callback_is_the_first_4_bytes() {
    let m = mem();
    let class = u64::from(nt_types::memory::PROCESS_INSTRUMENTATION_CALLBACK);
    let set = |at: u64, len: u64| tr(Sysno::NtSetInformationProcess, &[u64::MAX, class, at, len], &m);
    // {0, 0x80401000, ...}: at OUT it clears the callback, at OUT + 4 it is
    // an address, not sign-extended (D1253).
    m.write(OUT, &[0, 0, 0, 0, 0, 0x10, 0x40, 0x80]).unwrap();
    for len in [4, 8, 12, 16, 20, 24] {
        for (at, callback) in [(OUT, 0), (OUT + 4, 0x8040_1000)] {
            let c = set(at, len).unwrap().call;
            assert_eq!((c.args[3], m.read_u64(c.args[2]).unwrap()), (8, callback), "length {len}");
        }
    }
    assert_eq!([0, 3].map(|n| set(OUT + 4, n).unwrap().call.args[2..4] == [0, 0]), [true; 2]);
    assert_eq!(set(0x10, 4).err(), Some(NtStatus::ACCESS_VIOLATION));
}

#[test]
fn a_registry_quota_and_memory_ranges_change_layout() {
    use nt_types::procinfo::{MemoryRange, RegistryQuota, SYSTEM_REGISTRY_QUOTA_INFORMATION, VM_MAX_RANGES};
    let m = mem();
    let class = u64::from(SYSTEM_REGISTRY_QUOTA_INFORMATION);
    let t = tr(Sysno::NtQuerySystemInformation, &[class, OUT, 12, RET_AT], &m).unwrap();
    assert_eq!(t.call.args[2], 16);
    m.write_pod(GuestPtr::new(t.call.args[1]), &RegistryQuota { allowed: 9, used: 4, paged_pool: 7 }).unwrap();
    m.write_u32(t.call.args[3], 16).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    assert_eq!([0, 1, 2].map(|i| m.read_pod(GuestPtr::<u32>::new(OUT).add(i)).unwrap()), [9, 4, 7]);
    assert_eq!(m.read_u32(RET_AT).unwrap(), 12);

    for (i, v) in [0x40_0000u32, 0x1000, 0xFFFF_0000, 0x2000].into_iter().enumerate() {
        m.write_pod(GuestPtr::<u32>::new(OUT).add(i), &v).unwrap();
    }
    let ranges = |count: u64, list: u64| {
        tr(Sysno::NtSetInformationVirtualMemory, &[u64::MAX, 0, count, list, OUT + 0x80, 4], &m).unwrap()
    };
    let list = GuestPtr::<MemoryRange>::new(ranges(2, OUT).call.args[3]);
    assert_eq!(m.read_pod(list).unwrap(), MemoryRange { address: 0x40_0000, size: 0x1000 });
    assert_eq!(m.read_pod(list.add(1)).unwrap(), MemoryRange { address: 0xFFFF_0000, size: 0x2000 });
    // The handler refuses these itself.
    for (count, list) in [(0, OUT), (VM_MAX_RANGES + 1, OUT), (1, 0), (1, 0x10)] {
        assert_eq!(ranges(count, list).call.args[3], list);
    }
}

#[test]
fn a_working_set_query_asks_for_4_byte_blocks() {
    use nt_types::memory::{MEMORY_WORKING_SET_EX_INFORMATION, MEMORY_WORKING_SET_INFORMATION, MEMORY_WORKING_SET_X86};
    let m = mem();
    for class in [MEMORY_WORKING_SET_INFORMATION, MEMORY_WORKING_SET_EX_INFORMATION] {
        let ask = |ret| tr(Sysno::NtQueryVirtualMemory, &[u64::MAX, 0, u64::from(class), OUT, 64, ret], &m).unwrap();
        let t = ask(RET_AT);
        assert_eq!(t.call.args[2..5], [u64::from(class | MEMORY_WORKING_SET_X86), OUT, 64]);
        m.write(RET_AT, &[0xAB; 8]).unwrap();
        m.write_u64(t.call.args[5], 12).unwrap();
        // The length needed comes back with a refusal too.
        let s = finish(&t.fixups, NtStatus::INFO_LENGTH_MISMATCH, &CTX, &m);
        assert_eq!(s, NtStatus::INFO_LENGTH_MISMATCH);
        assert_eq!([0, 1].map(|i| m.read_pod(GuestPtr::<u32>::new(RET_AT).add(i)).unwrap()), [12, 0xABAB_ABAB]);
        assert_eq!(ask(0).call.args[5], 0);
    }
}

#[test]
fn job_limits_change_layout_both_ways() {
    use nt_types::abi::{JobObjectBasicLimitInformation as Basic, JobObjectExtendedLimitInformation as Extended};
    use nt_types::sync::job as j;
    let m = mem();
    assert_eq!((Basic::X86_SIZE, Extended::X86_SIZE), (48, 112));
    let mut x86 = [0u8; 112];
    x86[16..20].copy_from_slice(&0x2000u32.to_le_bytes());
    x86[28..32].copy_from_slice(&3u32.to_le_bytes());
    x86[96..100].copy_from_slice(&0x8000_0000u32.to_le_bytes());
    m.write(OUT, &x86).unwrap();
    let class = u64::from(j::EXTENDED_LIMIT_INFORMATION);
    let t = tr(Sysno::NtSetInformationJobObject, &[8, class, OUT, 112], &m).unwrap();
    assert_eq!(t.call.args[3], 144);
    let e: Extended = m.read_pod(GuestPtr::new(t.call.args[2])).unwrap();
    assert_eq!((e.basic.limit_flags, e.basic.active_process_limit), (0x2000, 3));
    assert_eq!(e.process_memory_limit, 0x8000_0000);
    // The x64 size is not one 32-bit code may give.
    assert_eq!(tr(Sysno::NtSetInformationJobObject, &[8, class, OUT, 144], &m).unwrap().call.args[3], 0);
    let t = tr(Sysno::NtQueryInformationJobObject, &[8, class, OUT + 0x200, 112, RET_AT], &m).unwrap();
    m.write_pod(GuestPtr::new(t.call.args[2]), &e).unwrap();
    m.write(t.call.args[4], &144u32.to_le_bytes()).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    assert_eq!(rd(&m, OUT + 0x200, 112), x86);
    assert_eq!(rd(&m, RET_AT, 4), 112u32.to_le_bytes());
}

#[test]
fn processor_records_shrink_one_by_one_and_only_a_whole_answer_is_given() {
    use nt_types::abi::{CacheRelationship, GroupRelationship, ProcessorRelationship};
    let m = mem();
    m.map(SCRATCH + SCRATCH_LEN, 1);
    let mut x64 =
        guest_mem::to_bytes(&ProcessorRelationship { size: 48, group_count: 1, mask: 3, ..Default::default() });
    x64.extend(guest_mem::to_bytes(&CacheRelationship { relationship: 2, size: 56, mask: 3, ..Default::default() }));
    x64.extend(guest_mem::to_bytes(&GroupRelationship {
        relationship: 4,
        size: 80,
        active_processor_mask: 0xF,
        ..Default::default()
    }));
    let run = |guest: u64, len: u64| {
        m.write(RET_AT, &[0; 4]).unwrap();
        let class = u64::from(nt_types::memory::SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION);
        let t = tr(Sysno::NtQuerySystemInformationEx, &[class, OUT + 0x900, 4, guest, len, RET_AT], &m).unwrap();
        assert!(t.call.args[3] != 0 && t.call.args[4] >= x64.len() as u64);
        m.write(t.call.args[3], &x64).unwrap();
        m.write(t.call.args[5], &(x64.len() as u32).to_le_bytes()).unwrap();
        let s = finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m);
        (s, u32::from_le_bytes(rd(&m, RET_AT, 4).try_into().unwrap()))
    };
    const ALL: u32 = 44 + 52 + 76;
    assert_eq!(run(0, 0), (NtStatus::INFO_LENGTH_MISMATCH, ALL));
    assert_eq!(run(OUT, u64::from(ALL) - 1), (NtStatus::INFO_LENGTH_MISMATCH, ALL));
    assert_eq!(rd(&m, OUT, 4), [0; 4], "nothing of a short answer");
    assert_eq!(run(OUT, u64::from(ALL)), (NtStatus::SUCCESS, ALL));
    let b = rd(&m, OUT, ALL as usize);
    let at = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    assert_eq!((at(4), at(32)), (44, 3));
    assert_eq!((at(44), at(48), at(84)), (2, 52, 3));
    assert_eq!((at(96), at(100), at(168)), (4, 76, 0xF));
}

#[test]
fn a_symbolic_links_target_length_comes_back() {
    let m = mem();
    m.write_pod(GuestPtr::new(OUT), &UnicodeString32 { length: 0, maximum_length: 64, buffer: BUF as u32 }).unwrap();
    let t = tr(Sysno::NtQuerySymbolicLinkObject, &[8, OUT, RET_AT], &m).unwrap();
    let at = GuestPtr::<UnicodeString>::new(t.call.args[1]);
    let s = m.read_pod(at).unwrap();
    assert_eq!((s.maximum_length, s.buffer.addr()), (64, BUF));
    m.write_pod(at, &UnicodeString { length: 10, ..s }).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::BUFFER_TOO_SMALL, &CTX, &m), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(rd(&m, OUT, 2), [0, 0]);
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    assert_eq!(rd(&m, OUT, 4), [10, 0, 64, 0]);
}

#[test]
fn a_console_reads_header_names_an_x86_status_block() {
    use nt_types::console::{InputHeader, ReadHeader, input_op};
    let m = mem();
    let h = ReadHeader { io_status: IOSB32, ..ReadHeader::default() };
    m.write_pod(GuestPtr::new(OUT), &h).unwrap();
    let args = |op: u32| [8, u64::from(op), OUT, ReadHeader::SIZE as u64, BUF, 5, 0];
    tr(Sysno::MinwineConsole, &args(input_op::GET_EVENT_COUNT), &m).unwrap();
    assert_eq!(m.read_pod(GuestPtr::<ReadHeader>::new(OUT)).unwrap(), h);
    tr(Sysno::MinwineConsole, &args(input_op::READ), &m).unwrap();
    assert_eq!(m.read_pod(GuestPtr::<ReadHeader>::new(OUT)).unwrap().io_status, crate::iosb32(IOSB32 as u32));
    // The records' header has it too.
    let h = InputHeader { flags: 0, reserved: 0, io_status: IOSB32 };
    m.write_pod(GuestPtr::new(OUT), &h).unwrap();
    let args = [8, u64::from(input_op::READ_INPUT), OUT, InputHeader::SIZE as u64, BUF, 5, 0];
    tr(Sysno::MinwineConsole, &args, &m).unwrap();
    assert_eq!(m.read_pod(GuestPtr::<InputHeader>::new(OUT)).unwrap().io_status, crate::iosb32(IOSB32 as u32));
}

#[test]
fn the_process_list_narrows_in_place() {
    use nt_types::abi::{BuffPtr, SystemProcessInformation, SystemThreadInformation};
    let m = mem();
    let name: Vec<u8> = "app.exe".encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    let fixed = SystemProcessInformation::SIZE + SystemThreadInformation::SIZE;
    // Two entries: the idle process, which has no thread and no name, and
    // `app.exe` with one thread.
    let first = SystemProcessInformation::SIZE as u32 + 8;
    let second = OUT + u64::from(first);
    let idle = SystemProcessInformation { next_entry_offset: first, ..Default::default() };
    let app = SystemProcessInformation {
        number_of_threads: 1,
        create_time: 0x1_0000_0002,
        image_name: nt_types::abi::UnicodeString {
            length: 14,
            maximum_length: 16,
            buffer: BuffPtr::new(second + fixed as u64),
        },
        unique_process_id: 0x44,
        inherited_from_unique_process_id: 0x40,
        handle_count: 9,
        ..Default::default()
    };
    let thread = SystemThreadInformation {
        start_address: 0x40_1000,
        client_id: nt_types::abi::ClientId { unique_process: 0x44, unique_thread: 0x48 },
        base_priority: 8,
        ..Default::default()
    };
    // A 4-aligned buffer is passed on as it is.
    let returned = OUT + 0x800;
    let len = first + fixed as u32 + 16;
    let call = RawCall::new(Sysno::NtQuerySystemInformation, &[5, OUT, u64::from(len), returned]);
    let t = translate(Sysno::NtQuerySystemInformation, &call, &CTX, &m).unwrap();
    assert_eq!(t.call, call);
    m.write_pod(GuestPtr::new(OUT), &idle).unwrap();
    m.write_pod(GuestPtr::new(second), &app).unwrap();
    m.write_pod(GuestPtr::new(second + SystemProcessInformation::SIZE as u64), &thread).unwrap();
    m.write(second + fixed as u64, &name).unwrap();
    m.write_u32(returned, len).unwrap();
    // A refusal changes nothing.
    assert_eq!(finish(&t.fixups, NtStatus::INFO_LENGTH_MISMATCH, &CTX, &m), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(m.read_u32(returned).unwrap(), len);
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    let w = |at: u64| m.read_u32(at).unwrap();
    let (process, thread) = (SystemProcessInformation::X86_SIZE as u64, SystemThreadInformation::X86_SIZE as u64);
    let next = u64::from(w(OUT));
    assert_eq!(next, (process + 2).next_multiple_of(8));
    let e = OUT + next;
    let f = |n: &str| e + SystemProcessInformation::x86_offset(n) as u64;
    assert_eq!([w(e), w(f("number_of_threads")), w(f("handle_count"))], [0, 1, 9]);
    assert_eq!(m.read_u64(f("create_time")).unwrap(), 0x1_0000_0002);
    assert_eq!([w(f("unique_process_id")), w(f("inherited_from_unique_process_id"))], [0x44, 0x40]);
    assert_eq!([w(f("image_name")), w(f("image_name") + 4)], [0x10_000E, (e + process + thread) as u32]);
    assert_eq!(rd(&m, e + process + thread, 16), name);
    let th = |n: &str| w(e + process + SystemThreadInformation::x86_offset(n) as u64);
    assert_eq!([th("start_address"), th("client_id"), th("base_priority")], [0x40_1000, 0x44, 8]);
    assert_eq!(u64::from(w(returned)), next + (process + thread + 16).next_multiple_of(8));
}

#[test]
fn value_entries_widen_with_their_names_and_bring_back_what_was_written() {
    use nt_types::abi::{KeyValueEntry, KeyValueEntry32};
    let m = mem();
    let (entries, names) = (OUT, OUT + 0x100);
    for i in 0..2u32 {
        let name = UnicodeString32 { length: 2 + 2 * i as u16, maximum_length: 8, buffer: 0x5000 + i };
        m.write_pod(GuestPtr::new(names + 8 * u64::from(i)), &name).unwrap();
        let e = KeyValueEntry32 { value_name: names as u32 + 8 * i, ..Default::default() };
        m.write_pod(GuestPtr::new(entries + 16 * u64::from(i)), &e).unwrap();
    }
    let t = tr(Sysno::NtQueryMultipleValueKey, &[8, entries, 2, OUT + 0x200, OUT + 0x300, 0], &m).unwrap();
    let list = GuestPtr::<KeyValueEntry>::new(t.call.args[1]);
    for i in 0..2 {
        let mut e = m.read_pod(list.add(i)).unwrap();
        let name = m.read_pod(GuestPtr::<UnicodeString>::new(e.value_name)).unwrap();
        assert_eq!((name.length, name.buffer.addr()), (2 + 2 * i as u16, 0x5000 + i as u64));
        (e.data_length, e.data_offset, e.type_) = (4, 8 * i as u32, 1 + i as u32);
        m.write_pod(list.add(i), &e).unwrap();
    }
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    let e = m.read_pod(GuestPtr::<KeyValueEntry32>::new(entries + 16)).unwrap();
    assert_eq!(e, KeyValueEntry32 { value_name: names as u32 + 8, data_length: 4, data_offset: 8, type_: 2 });
}

/// An x86 CONTEXT at `at`, with `flags`; every other byte is 0xAA.
fn put_context(m: &VecMemory, at: u64, len: usize, flags: u32) {
    m.write(at, &vec![0xAA; len]).unwrap();
    m.write(at, &flags.to_le_bytes()).unwrap();
}

#[test]
fn a_thread_context_is_widened_and_only_the_asked_parts_come_back() {
    use nt_types::abi::{Context, Context32};
    let m = mem();
    // 4-byte aligned, and no room for ExtendedRegisters.
    let at = OUT + 0x1000 - 0xCC;
    put_context(&m, at, 0xCC, Context32::CONTROL);
    let t = tr(Sysno::NtGetContextThread, &[Handle::CURRENT_THREAD.0, at], &m).unwrap();
    let p = GuestPtr::<Context>::new(t.call.args[1]);
    assert_eq!(p.addr() % 16, 0);
    let mut c = m.read_pod(p).unwrap();
    assert_eq!((c.context_flags, c.rip), (Context::X86 | Context32::CONTROL, 0xAAAA_AAAA));
    (c.rip, c.rbp, c.rax) = (0x1000, 0x2000, 0x3000);
    c.context_flags |= Context::EXCEPTION_REPORTING;
    m.write_pod(p, &c).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::UNSUCCESSFUL, &CTX, &m), NtStatus::UNSUCCESSFUL);
    let got = || {
        let mut b = [0u8; size_of::<Context32>()];
        m.read(at, &mut b[..Context32::LEGACY_SIZE]).unwrap();
        <Context32 as nt_types::abi::Plain>::read_from(&b).unwrap()
    };
    assert_eq!(got().eip, 0xAAAA_AAAA, "a refused get writes nothing");
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    let c = got();
    assert_eq!([c.eip, c.ebp, c.eax], [0x1000, 0x2000, 0xAAAA_AAAA], "EIP and EBP, not EAX");
    assert_eq!(c.context_flags, Context::EXCEPTION_REPORTING | Context32::CONTROL);

    // ExtendedRegisters, asked for, must be there.
    put_context(&m, at, 0xCC, Context32::EXTENDED_REGISTERS);
    for nr in [Sysno::NtGetContextThread, Sysno::NtSetContextThread] {
        assert_eq!(tr(nr, &[0, at], &m).unwrap_err(), NtStatus::ACCESS_VIOLATION);
        for misaligned in [OUT + 1, OUT + 2, OUT + 3] {
            assert_eq!(tr(nr, &[0, misaligned], &m).unwrap_err(), NtStatus::DATATYPE_MISALIGNMENT);
        }
        assert_eq!(tr(nr, &[0, 0], &m).unwrap_err(), NtStatus::ACCESS_VIOLATION);
        assert_eq!(tr(nr, &[0, 0x7000_0000], &m).unwrap_err(), NtStatus::ACCESS_VIOLATION);
    }
    // Flags without CONTEXT_i386 select their parts, whatever else they have
    // (D1250).
    put_context(&m, at, 0xCC, 1 | Context::AMD64);
    let t = tr(Sysno::NtGetContextThread, &[0, at], &m).unwrap();
    let mut c = m.read_pod(GuestPtr::<Context>::new(t.call.args[1])).unwrap();
    assert_eq!(c.context_flags, Context::X86 | Context32::CONTROL);
    (c.rip, c.rax) = (1, 2);
    m.write_pod(GuestPtr::new(t.call.args[1]), &c).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    assert_eq!([got().eip, got().eax, got().context_flags], [1, 0xAAAA_AAAA, Context32::CONTROL]);
    // CONTEXT_XSTATE has no place in this CONTEXT; its flags stay.
    put_context(&m, at, 0xCC, Context32::I386 | 0x40);
    for nr in [Sysno::NtGetContextThread, Sysno::NtSetContextThread] {
        assert_eq!(tr(nr, &[0, at], &m).unwrap_err(), NtStatus::INVALID_PARAMETER);
    }
    assert_eq!(got().context_flags, Context32::I386 | 0x40);
}

#[test]
fn a_set_context_has_both_floating_point_forms() {
    use nt_types::abi::{Context, Context32};
    let m = mem();
    let mut c = Context32 { context_flags: Context32::ALL, eip: 0x40_1000, eflags: u32::MAX, ..Context32::default() };
    c.float_save.control_word = 0x37F;
    c.float_save.tag_word = 0xFFFF_FFFF;
    c.extended_registers[0][..2].copy_from_slice(&0x27Fu16.to_le_bytes());
    c.extended_registers[0][24..28].copy_from_slice(&0x1F80u32.to_le_bytes());
    m.write(OUT + 4, &guest_mem::to_bytes(&c)).unwrap();
    let t = tr(Sysno::NtSetContextThread, &[0, OUT + 4], &m).unwrap();
    assert!(t.fixups.is_empty());
    let w = m.read_pod(GuestPtr::<Context>::new(t.call.args[1])).unwrap();
    assert_eq!((w.rip, w.mx_csr, w.flt_save.control_word), (0x40_1000, 0x1F80, 0x37F), "x87 from FloatSave");
    assert_eq!(w.eflags, 0x0021_0FD5, "the flags 32-bit code may set");
    let selectors = [w.seg_cs, w.seg_ss, w.seg_ds, w.seg_es, w.seg_fs, w.seg_gs];
    assert_eq!(selectors, [0x23, 0x2B, 0x2B, 0x2B, 0x53, 0x2B], "whatever the caller's are");
}
