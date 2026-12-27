//! The token calls of D1300 from 32-bit code.

use super::tests::{CTX, OUT, mem, rd, tr};
use super::*;
use nt_types::token::class;

const LIST: u64 = OUT + 0x200;
const SID: u64 = OUT + 0x300;

fn words(m: &guest_mem::VecMemory, at: u64, w: &[u32]) {
    m.write(at, &w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<_>>()).unwrap();
}

fn u64_at(m: &guest_mem::VecMemory, at: u64) -> u64 {
    u64::from_le_bytes(rd(m, at, 8).try_into().unwrap())
}

#[test]
fn a_group_list_is_widened() {
    let m = mem();
    words(&m, LIST, &[2, SID as u32, 4, SID as u32 + 0x20, 7]);
    let t = tr(Sysno::NtFilterToken, &[8, 0, LIST, 0, 0, OUT], &m).unwrap();
    let list = t.call.args[2];
    assert_eq!(u64_at(&m, list), 2);
    assert_eq!((u64_at(&m, list + 8), u64_at(&m, list + 16)), (SID, 4));
    assert_eq!((u64_at(&m, list + 24), u64_at(&m, list + 32)), (SID + 0x20, 7));
    assert_eq!(t.call.args[4], 0);
    // Too many, and a list the mapping ends in.
    words(&m, LIST, &[u32::MAX]);
    assert_eq!(tr(Sysno::NtFilterToken, &[8, 0, LIST, 0, 0, OUT], &m).unwrap_err(), NtStatus::INVALID_PARAMETER);
    words(&m, OUT + 0xFFC, &[1]);
    assert_eq!(tr(Sysno::NtFilterToken, &[8, 0, OUT + 0xFFC, 0, 0, OUT], &m).unwrap_err(), NtStatus::ACCESS_VIOLATION);
    assert_eq!(tr(Sysno::NtFilterToken, &[8, 0, 0x100, 0, 0, OUT], &m).unwrap().call.args[2], 0x100);
}

#[test]
fn a_set_value_is_widened_by_its_class() {
    let m = mem();
    words(&m, LIST, &[SID as u32, 0x20]);
    let set = |c: u32, n: u64| tr(Sysno::NtSetInformationToken, &[8, u64::from(c), LIST, n], &m).unwrap().call.args;
    let owner = set(class::OWNER, 4);
    assert_eq!((u64_at(&m, owner[2]), owner[3]), (SID, 8));
    let label = set(class::INTEGRITY_LEVEL, 8);
    assert_eq!((u64_at(&m, label[2]), u64_at(&m, label[2] + 8), label[3]), (SID, 0x20, 16));
    assert_eq!(set(class::OWNER, 2)[3], 0, "too short stays too short");
    assert_eq!(set(class::SESSION_ID, 4)[2..4], [LIST, 4]);
    // A value that cannot be read, as in 64-bit code (D1327).
    for (c, n) in [(class::OWNER, 4), (class::DEFAULT_DACL, 4), (class::INTEGRITY_LEVEL, 8)] {
        for at in [0, 0x100, 0x7000_0000] {
            let r = tr(Sysno::NtSetInformationToken, &[8, u64::from(c), at, n], &m);
            assert_eq!(r.unwrap_err(), NtStatus::ACCESS_VIOLATION, "class {c} at {at:#x}");
        }
    }
}

#[test]
fn object_types_are_widened() {
    let m = mem();
    words(&m, LIST, &[0x0000_0001, SID as u32]);
    let sd = OUT + 0x400;
    words(&m, sd, &[0x8000_0001, 0, 0, 0, 0]);
    let mut args = [sd, 0, 8, 1, LIST, 1, OUT, OUT, OUT, OUT, OUT];
    let t = tr(Sysno::NtAccessCheckByType, &args, &m).unwrap();
    assert_eq!((u64_at(&m, t.call.args[4]), u64_at(&m, t.call.args[4] + 8)), (1, SID));
    args[5] = u64::from(u32::MAX);
    assert_eq!(tr(Sysno::NtAccessCheckByType, &args, &m).unwrap_err(), NtStatus::INVALID_PARAMETER);
    args[4] = 0x7000_0000;
    args[5] = 1;
    assert_eq!(tr(Sysno::NtAccessCheckByType, &args, &m).unwrap_err(), NtStatus::ACCESS_VIOLATION);
}

#[test]
fn groups_and_privileges_are_narrowed_with_their_lists() {
    use nt_types::Handle;
    let m = mem();
    let c = u64::from(class::GROUPS_AND_PRIVILEGES);
    let t = tr(Sysno::NtQueryInformationToken, &[Handle(8).0, c, LIST, 0x200, OUT], &m).unwrap();
    let at = t.call.args[2];
    // One group whose SID follows, one privilege: x64's 56-byte head.
    let (g, sid, p) = (at + 56, at + 72, at + 84);
    m.write(at, &[0; 0x80]).unwrap();
    words(&m, at, &[1, 28]);
    m.write(at + 8, &g.to_le_bytes()).unwrap();
    words(&m, at + 32, &[1, 12]);
    m.write(at + 40, &p.to_le_bytes()).unwrap();
    m.write(g, &sid.to_le_bytes()).unwrap();
    words(&m, g + 8, &[7]);
    m.write(sid, &[1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0]).unwrap();
    words(&m, p, &[23, 0, 3]);
    m.write(t.call.args[4], &96u32.to_le_bytes()).unwrap();
    assert_eq!(finish(&t.fixups, NtStatus::SUCCESS, &CTX, &m), NtStatus::SUCCESS);
    let head: Vec<u32> = rd(&m, LIST, 40).as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
    assert_eq!((head[0], head[6]), (1, 1));
    let group = u64::from(head[2]);
    assert_eq!(rd(&m, group + 4, 4), [7, 0, 0, 0]);
    let sid = u32::from_le_bytes(rd(&m, group, 4).try_into().unwrap());
    assert_eq!(rd(&m, u64::from(sid), 8), [1, 1, 0, 0, 0, 0, 0, 1]);
    assert_eq!(rd(&m, u64::from(head[8]), 4), [23, 0, 0, 0]);
}

/// Native run 51923981536: `TokenProcessTrustLevel` of no trust level is one
/// pointer, and the length says so without a buffer too.
#[test]
fn a_lone_pointer_asks_for_four_bytes() {
    let m = mem();
    for (buffer, len, status) in [(0, 0, NtStatus::BUFFER_TOO_SMALL), (LIST, 256, NtStatus::SUCCESS)] {
        let args = [8, u64::from(class::PROCESS_TRUST_LEVEL), buffer, len, OUT];
        let t = tr(Sysno::NtQueryInformationToken, &args, &m).unwrap();
        m.write(t.call.args[4], &8u32.to_le_bytes()).unwrap();
        assert_eq!(finish(&t.fixups, status, &CTX, &m), status);
        assert_eq!(rd(&m, OUT, 4), [4, 0, 0, 0]);
    }
}
