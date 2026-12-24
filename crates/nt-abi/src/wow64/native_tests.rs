//! The conversions of D1222: `native.rs`, and the classes added to
//! `info.rs` with it.

use guest_mem::{VecMemory, field};
use nt_types::abi::{
    BuffPtr, KeyOpenSubkeysInformation, KeyPidArray, MemoryRegionInformation, RtlUserProcessParameters,
    TimerSetCoalescableTimerInfo, Win32MemoryRegionInformation,
};
use nt_types::create_process::user;
use nt_types::{Handle, NtStatus};

use super::*;
use crate::local::{self, LocalRequest};

const SCRATCH: u64 = 0x10_0000;
const CTX: Ctx = Ctx {
    scratch: SCRATCH,
    scratch_len: 0x4000,
    peb64: 0x7F00_0000,
    peb32: 0x7F01_0000,
    teb32_delta: 0x2000,
    user_max: 0x7FFE_FFFF,
    fs_redirect: true,
};
/// The caller's memory.
const M: u64 = 0x4_0000;

fn mem() -> VecMemory {
    let m = VecMemory::new();
    m.map(SCRATCH, CTX.scratch_len as usize).map(M, 0x4000);
    m
}

fn tr(nr: Sysno, args: &[u64], m: &VecMemory) -> Translated {
    translate(nr, &RawCall::new(nr, args), &CTX, m).unwrap()
}

fn end(t: &Translated, s: NtStatus, m: &VecMemory) -> NtStatus {
    finish(&t.fixups, s, &CTX, m)
}

fn words<const N: usize>(m: &VecMemory, at: u64) -> [u32; N] {
    std::array::from_fn(|i| m.read_u32(at + 4 * i as u64).unwrap())
}

fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// The text of the 32-bit `UNICODE_STRING` at `at`.
fn text32(m: &VecMemory, at: u64) -> String {
    let s = m.read_pod(GuestPtr::<UnicodeString32>::new(at)).unwrap();
    let b = m.read_vec(u64::from(s.buffer), usize::from(s.length)).unwrap();
    String::from_utf16(&b.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect::<Vec<_>>()).unwrap()
}

#[test]
fn only_thread_contexts_are_not_converted() {
    let none: Vec<Sysno> = (0..512).filter_map(Sysno::from_raw).filter(|&n| kind(n) == Kind32::NoneYet).collect();
    let contexts = [Sysno::NtGetContextThread, Sysno::NtSetContextThread];
    assert!(none.iter().all(|n| contexts.contains(n)), "{none:?}");
}

#[test]
fn a_timers_information_is_widened() {
    let m = mem();
    // DueTime -10000, routine, context, no wake context, period 20, delay 5,
    // PreviousState.
    for (i, v) in [-10_000i32 as u32, u32::MAX, 0x40_1000, 0x8000_0001, 0, 20, 5, M as u32 + 0x80].iter().enumerate() {
        m.write_u32(M + 4 * i as u64, *v).unwrap();
    }
    let t = tr(Sysno::NtSetTimerEx, &[8, 0, M, 32], &m);
    let r = local::decode(&t.call, &m).unwrap();
    let LocalRequest::SetTimerEx { timer, due, routine, context, wake, period, previous } = r else { panic!("{r:?}") };
    assert_eq!((timer, due, routine, context), (Handle(8), -10_000, 0x40_1000, 0x8000_0001));
    assert_eq!((wake, period, previous.map(|p| p.addr())), (false, 20, Some(M + 0x80)));
    // The decoder refuses the rest: another length, the x64 one, a class,
    // a NULL buffer.
    let refused = |class: u64, at: u64, len: u64| {
        local::decode(&tr(Sysno::NtSetTimerEx, &[8, class, at, len], &m).call, &m).unwrap_err()
    };
    assert_eq!(refused(0, M, 28), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(refused(0, M, TimerSetCoalescableTimerInfo::SIZE as u64), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(refused(1, M, 32), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(refused(0, 0, 32), NtStatus::ACCESS_VIOLATION);
}

/// `entries` as the handler writes them to a buffer at `at`.
fn directory64(m: &VecMemory, at: u64, entries: &[(&str, &str)]) {
    let mut text = at + (32 * (entries.len() + 1)) as u64;
    for (i, s) in entries.iter().flat_map(|(a, b)| [a, b]).enumerate() {
        let b = wide(s);
        let us =
            UnicodeString { length: b.len() as u16, maximum_length: b.len() as u16 + 2, buffer: BuffPtr::new(text) };
        m.write_pod(GuestPtr::new(at + 16 * i as u64), &us).unwrap();
        m.write(text, &b).unwrap();
        text += b.len() as u64 + 2;
    }
}

#[test]
fn directory_entries_narrow_and_only_those_that_fit_are_given() {
    let m = mem();
    let (buf, context, ret) = (M, M + 0x800, M + 0x804);
    let list = [("ab.dll", "Section"), ("c.dll", "Section")];
    // The entries' x86 length: 16 bytes each and a zeroed one, 14 + 16 and
    // 12 + 16 bytes of text.
    let ask = |len: u64| {
        m.write(buf, &[0xCC; 0x200]).unwrap();
        m.write_u32(context, 3).unwrap();
        m.write_u32(ret, 0).unwrap();
        let t = tr(Sysno::NtQueryDirectoryObject, &[8, buf, len, 0, 0, context, ret], &m);
        let a = t.call.args;
        assert!(a[1] >= SCRATCH && a[2] > 0x3000 && m.read_u32(a[5]).unwrap() == 3);
        directory64(&m, a[1], &list);
        m.write_u32(a[5], 5).unwrap();
        m.write_u32(a[6], 999).unwrap();
        (end(&t, NtStatus::SUCCESS, &m), m.read_u32(context).unwrap(), m.read_u32(ret).unwrap())
    };
    assert_eq!(ask(0x200), (NtStatus::SUCCESS, 5, 48 + 58));
    assert_eq!([0, 8, 16, 24].map(|o| text32(&m, buf + o)), ["ab.dll", "Section", "c.dll", "Section"]);
    assert_eq!(words::<4>(&m, buf + 32), [0; 4]);
    assert_eq!(ask(48 + 58).0, NtStatus::SUCCESS);
    // One of the two, and where to go on.
    assert_eq!(ask(48 + 57), (NtStatus::MORE_ENTRIES, 4, 32 + 30));
    assert_eq!([0, 8].map(|o| text32(&m, buf + o)), ["ab.dll", "Section"]);
    assert_eq!(words::<4>(&m, buf + 16), [0; 4]);
    // None: nothing written but the length of the first.
    assert_eq!(ask(32 + 29), (NtStatus::BUFFER_TOO_SMALL, 3, 32 + 30));
    assert_eq!(words::<1>(&m, buf), [0xCCCC_CCCC]);
    // A refusal leaves everything as it is.
    let t = tr(Sysno::NtQueryDirectoryObject, &[8, buf, 0x200, 0, 0, context, ret], &m);
    assert_eq!(end(&t, NtStatus::NO_MORE_ENTRIES, &m), NtStatus::NO_MORE_ENTRIES);
    assert_eq!((m.read_u32(context).unwrap(), m.read_u32(ret).unwrap()), (3, 32 + 30));
    // No return length, a NULL buffer.
    let t = tr(Sysno::NtQueryDirectoryObject, &[8, 0, 0x200, 0, 0, context, 0], &m);
    directory64(&m, t.call.args[1], &list);
    assert_eq!(end(&t, NtStatus::SUCCESS, &m), NtStatus::ACCESS_VIOLATION);
    // What the decoder refuses reaches it.
    for args in [[8, buf + 2, 0x200, 0, 0, context, ret], [8, buf, 0x200, 0, 0, 0, ret], [8, buf, 8, 0, 0, context, 6]]
    {
        assert_eq!(tr(Sysno::NtQueryDirectoryObject, &args, &m).call.args[..7], args);
    }
}

#[test]
fn open_subkeys_narrow_with_their_names() {
    let m = mem();
    // OBJECT_ATTRIBUTES32 with a name.
    let (oa, us, buf, required) = (M, M + 0x20, M + 0x100, M + 0x800);
    let name = wide(r"\REGISTRY\USER\x");
    m.write(M + 0x40, &name).unwrap();
    let n = name.len() as u16;
    m.write_pod(GuestPtr::new(us), &UnicodeString32 { length: n, maximum_length: n, buffer: M as u32 + 0x40 }).unwrap();
    let attributes = ObjectAttributes32 { length: 24, object_name: us as u32, ..Default::default() };
    m.write_pod(GuestPtr::new(oa), &attributes).unwrap();
    let ask = |len: u64, status: NtStatus| {
        m.write(buf, &[0xCC; 0x100]).unwrap();
        let t = tr(Sysno::NtQueryOpenSubKeysEx, &[oa, len, buf, required], &m);
        let a = t.call.args;
        let mut b = vec![0u8; 8 + 2 * 24];
        KeyOpenSubkeysInformation { count: 2, _pad0: 0 }.write_to(&mut b);
        for i in 0..2u64 {
            let at = a[2] + 56 + 4 * i;
            let key_name = UnicodeString { length: 4, maximum_length: 4, buffer: BuffPtr::new(at) };
            KeyPidArray { process_id: 0x44 + i, key_name }.write_to(&mut b[8 + 24 * i as usize..]);
        }
        b.extend(wide("abcd"));
        m.write(a[2], &b).unwrap();
        m.write_u32(a[3], 64).unwrap();
        (end(&t, status, &m), m.read_u32(required).unwrap())
    };
    assert_eq!(ask(36, NtStatus::SUCCESS), (NtStatus::SUCCESS, 36));
    assert_eq!(words::<3>(&m, buf), [2, 0x44, 0x4_0004]);
    assert_eq!(m.read_u32(buf + 16).unwrap(), 0x45);
    assert_eq!([8, 20].map(|o| text32(&m, buf + o)), ["ab", "cd"]);
    assert_eq!(ask(35, NtStatus::SUCCESS), (NtStatus::BUFFER_TOO_SMALL, 36));
    assert_eq!(words::<1>(&m, buf), [0xCCCC_CCCC]);
    // More than the thunk area holds: the x64 length, which is enough.
    assert_eq!(ask(36, NtStatus::BUFFER_TOO_SMALL), (NtStatus::BUFFER_TOO_SMALL, 64));
    m.write_u32(required, 7).unwrap();
    assert_eq!(ask(36, NtStatus::INVALID_PARAMETER), (NtStatus::INVALID_PARAMETER, 7));
}

const PARAMS: u64 = M + 0x1000;
const INFO: u64 = M + 0x1400;
const LIST: u64 = M + 0x1500;
const TEXT: u64 = M + 0x2000;

/// `attributes` (attribute, size, value) as an x86 `PS_ATTRIBUTE_LIST`.
fn attributes(m: &VecMemory, attributes: &[[u32; 3]]) {
    m.write_u32(LIST, 4 + 16 * attributes.len() as u32).unwrap();
    for (i, a) in attributes.iter().enumerate() {
        m.write_pod(GuestPtr::new(LIST + 4 + 16 * i as u64), &[a[0], a[1], a[2], 0]).unwrap();
    }
}

#[test]
fn a_user_process_is_created_from_x86_structures() {
    let m = mem();
    let at = |n: &str| PARAMS + RtlUserProcessParameters::x86_offset(n) as u64;
    let string = |to: u64, off: u64, s: &str| {
        m.write(TEXT + off, &wide(s)).unwrap();
        let n = 2 * s.len() as u16;
        m.write_pod(GuestPtr::new(to), &UnicodeString32 { length: n, maximum_length: n, buffer: (TEXT + off) as u32 })
            .unwrap();
    };
    m.write_u32(at("flags"), RtlUserProcessParameters::FLAG_NORMALIZED).unwrap();
    m.write_u32(at("console_handle"), u32::MAX).unwrap();
    m.write_u32(at("standard_output"), 0x44).unwrap();
    string(at("command_line"), 0, "child.exe arg");
    string(at("current_directory"), 0x100, r"C:\work\");
    let image = wide(r"\??\C:\work\child.exe");
    m.write(TEXT + 0x200, &image).unwrap();
    m.write(TEXT + 0x300, &[0x10, 0, 0, 0, 0xFE, 0xFF, 0xFF, 0xFF]).unwrap();
    let image = [user::ATTRIBUTE_IMAGE_NAME as u32, image.len() as u32, TEXT as u32 + 0x200];
    let me = [user::ATTRIBUTE_PARENT_PROCESS as u32, 4, u32::MAX];
    attributes(
        &m,
        &[
            image,
            [user::ATTRIBUTE_CLIENT_ID as u32, 8, M as u32 + 0x20],
            [user::ATTRIBUTE_HANDLE_LIST as u32, 8, TEXT as u32 + 0x300],
            me,
        ],
    );
    m.write_u32(INFO, user::CREATE_INFO_SIZE_X86 as u32).unwrap();
    m.write(INFO + 4, &[0xCC; 0x44]).unwrap();
    let args = [M, M + 4, 0, 0, 0, 0, 4, 0, PARAMS, INFO, LIST];
    let t = tr(Sysno::NtCreateUserProcess, &args, &m);
    let r = local::decode(&t.call, &m);
    let Ok(LocalRequest::CreateUserProcess(r)) = r else { panic!("{r:?}") };
    let units = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    assert_eq!(r.request.image, units(r"C:\work\child.exe"));
    assert_eq!(r.request.command_line, units("child.exe arg"));
    assert_eq!(r.request.current_directory, units(r"C:\work\"));
    assert_eq!(r.request.std_handles, [Handle(0), Handle(0x44), Handle(0)]);
    assert_eq!(r.request.handle_list, Some(vec![Handle(0x10), Handle(-2i64 as u64)]));
    assert_ne!(r.request.creation_flags & nt_types::create_process::DETACHED_PROCESS, 0, "ConsoleHandle -1");
    // What the runtime writes on success.
    m.write_u64(r.process_out.addr(), 0x50).unwrap();
    m.write_u64(r.thread_out.addr(), 0x54).unwrap();
    m.write_u32(r.create_info + user::STATE_OFFSET, user::STATE_SUCCESS).unwrap();
    let cid = r.client_id.unwrap();
    m.write_pod(GuestPtr::new(cid), &ClientId { unique_process: 0x60, unique_thread: 0x64 }).unwrap();
    assert_eq!(end(&t, NtStatus::SUCCESS, &m), NtStatus::SUCCESS);
    assert_eq!(words::<2>(&m, M), [0x50, 0x54]);
    assert_eq!(words::<2>(&m, M + 0x20), [0x60, 0x64]);
    assert_eq!(words::<2>(&m, INFO), [user::CREATE_INFO_SIZE_X86 as u32, user::STATE_SUCCESS]);
    assert_eq!(m.read_vec(INFO + 8, 0x40).unwrap(), [0; 0x40]);
    assert_eq!(m.read_u32(INFO + 0x48).unwrap(), 0, "not past the structure");

    // A refusal leaves the create info as it was.
    m.write_u32(INFO + 4, 0).unwrap();
    let t = tr(Sysno::NtCreateUserProcess, &args, &m);
    assert_eq!(end(&t, NtStatus::NOT_SUPPORTED, &m), NtStatus::NOT_SUPPORTED);
    assert_eq!(m.read_u32(INFO + 4).unwrap(), 0);

    // As 64-bit code is refused.
    let refused = |args: &[u64]| {
        let t = translate(Sysno::NtCreateUserProcess, &RawCall::new(Sysno::NtCreateUserProcess, args), &CTX, &m)?;
        local::decode(&t.call, &m).map(|_| ())
    };
    let with = |i: usize, v: u64| {
        let mut a = args;
        a[i] = v;
        refused(&a)
    };
    assert_eq!(with(9, 0), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(with(8, 0), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(with(10, 0), Err(NtStatus::INVALID_PARAMETER), "no image name");
    assert_eq!(with(10, 0x7000_0000), Err(NtStatus::ACCESS_VIOLATION));
    m.write_u32(INFO, user::CREATE_INFO_SIZE as u32).unwrap();
    assert_eq!(refused(&args), Err(NtStatus::INVALID_PARAMETER), "the x64 size");
    m.write_u32(INFO, user::CREATE_INFO_SIZE_X86 as u32).unwrap();
    for bad in [
        [user::ATTRIBUTE_CLIENT_ID as u32, 4, M as u32 + 0x20],
        [user::ATTRIBUTE_HANDLE_LIST as u32, 4 * (nt_types::create_process::MAX_HANDLES + 1), TEXT as u32],
    ] {
        attributes(&m, &[image, bad]);
        assert_eq!(refused(&args), Err(NtStatus::INVALID_PARAMETER), "{bad:X?}");
    }
    attributes(&m, &[image, [user::ATTRIBUTE_HANDLE_LIST as u32, 4, 0x7000_0000]]);
    assert_eq!(refused(&args), Err(NtStatus::ACCESS_VIOLATION));
    m.write_u32(LIST, 4 + 16 * 65).unwrap();
    assert_eq!(refused(&args), Err(NtStatus::INVALID_PARAMETER), "too many attributes");
    attributes(&m, &[image, me]);
    m.write_u32(at("flags"), 0).unwrap();
    assert_eq!(refused(&args), Err(NtStatus::INVALID_PARAMETER), "not normalized");
}

#[test]
fn a_memory_region_narrows_in_both_lengths() {
    let m = mem();
    let (buf, ret) = (M, M + 0x100);
    let ask = |len: u64| {
        m.write(buf, &[0xCC; 0x40]).unwrap();
        tr(Sysno::NtQueryVirtualMemory, &[u64::MAX, 0x40_0000, 3, buf, len, ret], &m)
    };
    let head = Win32MemoryRegionInformation {
        allocation_base: 0x40_0000,
        allocation_protect: 4,
        region_type: 1,
        region_size: 0x2_0000,
        commit_size: 0x1000,
    };
    let t = ask(28);
    assert_eq!(t.call.args[4] as usize, MemoryRegionInformation::SIZE);
    let p = GuestPtr::<MemoryRegionInformation>::new(t.call.args[3]);
    m.write_pod(GuestPtr::new(p.addr()), &head).unwrap();
    m.write_pod(field!(p, MemoryRegionInformation.partition_id), &9).unwrap();
    m.write_u64(t.call.args[5], 48).unwrap();
    assert_eq!(end(&t, NtStatus::SUCCESS, &m), NtStatus::SUCCESS);
    assert_eq!(words::<8>(&m, buf), [0x40_0000, 4, 1, 0x2_0000, 0x1000, 9, 0, 0xCCCC_CCCC]);
    assert_eq!(m.read_u32(ret).unwrap(), 28);
    // The documented part alone.
    let t = ask(20);
    assert_eq!(t.call.args[4] as usize, Win32MemoryRegionInformation::SIZE);
    m.write_pod(GuestPtr::new(t.call.args[3]), &head).unwrap();
    m.write_u64(t.call.args[5], 32).unwrap();
    assert_eq!(end(&t, NtStatus::SUCCESS, &m), NtStatus::SUCCESS);
    assert_eq!(words::<6>(&m, buf), [0x40_0000, 4, 1, 0x2_0000, 0x1000, 0xCCCC_CCCC]);
    assert_eq!(m.read_u32(ret).unwrap(), 20);
    assert!(ask(16).call.args[4] < 32, "for the handler to refuse");
}

#[test]
fn a_class_nobody_has_is_the_handlers_to_refuse() {
    let m = mem();
    for (nr, args) in [
        (Sysno::NtQueryVirtualMemory, [u64::MAX, 0x40_0000, 99, M, 28, 0]),
        (Sysno::NtQuerySection, [8, 99, M, 28, 0, 0]),
    ] {
        let n = usize::from(nr.desc().argc as u8);
        assert_eq!(tr(nr, &args[..n], &m).call.args[..n], args[..n]);
    }
    let own = u64::from(nt_types::memory::MEMORY_WORKING_SET_X86) | 1;
    let c = RawCall::new(Sysno::NtQueryVirtualMemory, &[u64::MAX, 0, own, M, 28, 0]);
    assert_eq!(translate(Sysno::NtQueryVirtualMemory, &c, &CTX, &m).unwrap_err(), NtStatus::INVALID_INFO_CLASS);
    // The original base of an image section: one pointer.
    let t = tr(Sysno::NtQuerySection, &[8, 3, M, 4, M + 8], &m);
    m.write_u64(t.call.args[2], 0x40_0000).unwrap();
    m.write_u64(t.call.args[4], 8).unwrap();
    assert_eq!(end(&t, NtStatus::SUCCESS, &m), NtStatus::SUCCESS);
    assert_eq!(words::<3>(&m, M), [0x40_0000, 0, 4]);
}

#[test]
fn several_subordinate_keys_are_the_handlers_to_refuse() {
    let m = mem();
    let nr = Sysno::NtNotifyChangeMultipleKeys;
    let t = tr(nr, &[8, 2, M, 0, 0, 0, M + 0x100, 1, 0, 0, 0, 1], &m);
    assert_eq!((t.call.args[1], t.call.args[2]), (2, M));
}
