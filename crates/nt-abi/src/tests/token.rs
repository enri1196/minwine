//! The token calls of D1300, decoded.

use super::*;
use crate::token::{CheckByType, TokenRequest, TokenValue};
use nt_types::abi::SidAndAttributes;
use nt_types::token::class;

/// S-1-1-0.
const WORLD: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
const SID: u64 = NAME + 0x800;
const LIST: u64 = NAME + 0x100;

/// `mem` with [`WORLD`] at `SID` and a `TOKEN_GROUPS` of it at `LIST`.
fn token_mem(count: u32) -> VecMemory {
    let m = mem();
    m.write(SID, &WORLD).unwrap();
    m.write(LIST, &u64::from(count).to_le_bytes()).unwrap();
    m.write_pod(GuestPtr::new(LIST + 8), &SidAndAttributes { sid: SID, attributes: 4, ..Default::default() }).unwrap();
    m
}

fn token(nr: Sysno, args: &[u64], m: &VecMemory) -> Result<TokenRequest, NtStatus> {
    d(RawCall::new(nr, args), m).map(|r| match r {
        NtRequest::Token(t) => t,
        r => panic!("{r:?}"),
    })
}

fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

#[test]
fn a_filter_reads_its_three_lists() {
    let m = token_mem(1);
    m.write(BUF, &bytes(&[1, 23, 0])).unwrap();
    m.map(BUF + 0x1000, 0x100);
    let p = BUF + 0x1000;
    m.write(p, &bytes(&[1, 23, 0, 7])).unwrap();
    let r = token(Sysno::NtFilterToken, &[8, 1, LIST, p, 0, OUT], &m).unwrap();
    let TokenRequest::Filter { token: h, flags, disable, delete, restrict, .. } = r else { panic!() };
    assert_eq!((h, flags, disable), (Handle(8), 1, vec![(WORLD.to_vec(), 4)]));
    assert_eq!((delete, restrict), (vec![(23, 7)], vec![]));
    for (args, want) in [
        ([8, 0, LIST + 2, 0, 0, OUT], NtStatus::DATATYPE_MISALIGNMENT),
        ([8, 0, 0x7000_0000, 0, 0, OUT], NtStatus::ACCESS_VIOLATION),
        ([8, 0, 0, 0x7000_0000, 0, OUT], NtStatus::ACCESS_VIOLATION),
        ([8, 0, 0, 0, 0, 0], NtStatus::ACCESS_VIOLATION),
        ([8, 0, 0, 0, 0, OUT + 2], NtStatus::DATATYPE_MISALIGNMENT),
    ] {
        assert_eq!(token(Sysno::NtFilterToken, &args, &m).unwrap_err(), want, "{args:x?}");
    }
    // A count past the list, and one past every list.
    let past = token_mem(0x100);
    m.write(LIST, &u32::MAX.to_le_bytes()).unwrap();
    assert_eq!(token(Sysno::NtFilterToken, &[8, 0, LIST, 0, 0, OUT], &past), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(token(Sysno::NtFilterToken, &[8, 0, LIST, 0, 0, OUT], &m), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(token(Sysno::NtFilterToken, &[8, 0, 0, LIST, 0, OUT], &m), Err(NtStatus::INVALID_PARAMETER));
    // No SID.
    let bad = token_mem(1);
    bad.write(SID, &[9]).unwrap();
    assert_eq!(token(Sysno::NtFilterToken, &[8, 0, LIST, 0, 0, OUT], &bad), Err(NtStatus::INVALID_SID));
}

#[test]
fn a_value_is_read_by_its_class() {
    let m = token_mem(1);
    let set = |c: u32, p: u64, n: u64| match token(Sysno::NtSetInformationToken, &[8, u64::from(c), p, n], &m) {
        Ok(TokenRequest::Set { value, .. }) => Ok(value),
        Ok(r) => panic!("{r:?}"),
        Err(s) => Err(s),
    };
    m.write(OUT, &SID.to_le_bytes()).unwrap();
    m.write(OUT + 8, &0x20u64.to_le_bytes()).unwrap();
    assert_eq!(set(class::OWNER, OUT, 8), Ok(TokenValue::Sid(WORLD.to_vec())));
    assert_eq!(set(class::INTEGRITY_LEVEL, OUT, 16), Ok(TokenValue::Label((WORLD.to_vec(), 0x20))));
    assert_eq!(set(class::SESSION_ID, OUT + 8, 4), Ok(TokenValue::Number(0x20)));
    assert_eq!(set(class::DEFAULT_DACL, OUT + 0x20, 8), Ok(TokenValue::Dacl(None)));
    assert_eq!(set(class::STATISTICS, 0, 0), Ok(TokenValue::Other));
    assert_eq!(set(class::OWNER, OUT, 4), Err(NtStatus::INFO_LENGTH_MISMATCH));
    assert_eq!(set(class::OWNER, 0, 8), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(set(class::OWNER, OUT + 0x20, 8), Err(NtStatus::ACCESS_VIOLATION));
    // An ACL shorter than its head.
    m.write(SID, &[2, 0, 4, 0, 0, 0, 0, 0]).unwrap();
    assert_eq!(set(class::DEFAULT_DACL, OUT, 8), Err(NtStatus::INVALID_ACL));
}

#[test]
fn a_check_by_type_reads_its_nodes() {
    let m = token_mem(0);
    // A self-relative descriptor with nothing in it, a mapping, a length,
    // two nodes.
    m.write(BUF, &[1; 12]).unwrap();
    m.map(BUF + 0x1000, 0x200);
    let sd = BUF + 0x1000;
    m.write(sd, &bytes(&[0x8000_0001, 0, 0, 0, 0])).unwrap();
    let mapping = sd + 0x40;
    m.write(mapping, &bytes(&[1, 2, 3, 4])).unwrap();
    m.write(OUT, &bytes(&[64])).unwrap();
    let nodes = sd + 0x80;
    for (i, level) in [0u64, 1].into_iter().enumerate() {
        m.write(nodes + 16 * i as u64, &level.to_le_bytes()).unwrap();
        m.write(nodes + 16 * i as u64 + 8, &mapping.to_le_bytes()).unwrap();
    }
    let args = [sd, SID, 8, 5, nodes, 2, mapping, OUT + 0x40, OUT, OUT + 0x10, OUT + 0x20];
    let r = token(Sysno::NtAccessCheckByTypeResultList, &args, &m).unwrap();
    let TokenRequest::CheckByType(c) = r else { panic!() };
    let CheckByType { list, principal, types, mapping: map, given_length, .. } = *c;
    assert_eq!((list, principal, map, given_length), (true, Some(WORLD.to_vec()), [1, 2, 3, 4], 64));
    assert_eq!(types.iter().map(|t| t.0).collect::<Vec<_>>(), [0, 1]);
    let with = |i: usize, v: u64| {
        let mut a = args;
        a[i] = v;
        token(Sysno::NtAccessCheckByType, &a, &m).unwrap_err()
    };
    assert_eq!(with(0, 0), NtStatus::INVALID_SECURITY_DESCR);
    assert_eq!(with(4, 0), NtStatus::ACCESS_VIOLATION);
    assert_eq!(with(5, u64::from(u32::MAX)), NtStatus::INVALID_PARAMETER);
    assert_eq!(with(5, 0x100), NtStatus::ACCESS_VIOLATION);
    assert_eq!(with(6, mapping + 1), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(with(8, 0), NtStatus::ACCESS_VIOLATION);
    assert_eq!(with(10, OUT + 1), NtStatus::DATATYPE_MISALIGNMENT);
}

#[test]
fn the_small_token_calls() {
    let m = token_mem(1);
    m.map(BUF + 0x1000, 32);
    let set = BUF + 0x1000;
    m.write(set, &bytes(&[2, 1, 23, 0, 0, 19, 0, 2])).unwrap();
    let r = token(Sysno::NtPrivilegeCheck, &[8, set, OUT], &m).unwrap();
    let TokenRequest::PrivilegeCheck { control: 1, privileges, .. } = r else { panic!() };
    assert_eq!(privileges, [(23, 0), (19, 2)]);
    assert_eq!(token(Sysno::NtPrivilegeCheck, &[8, 0, OUT], &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(token(Sysno::NtPrivilegeCheck, &[8, set, 0], &m), Err(NtStatus::ACCESS_VIOLATION));
    m.write(set, &bytes(&[3])).unwrap();
    assert_eq!(token(Sysno::NtPrivilegeCheck, &[8, set, OUT], &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(token(Sysno::NtCompareTokens, &[8, 12, 0], &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(token(Sysno::NtAdjustGroupsToken, &[8, 0, 0, 0, 0, 0], &m), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(token(Sysno::NtAdjustGroupsToken, &[8, 0, LIST, 8, 4, 0], &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    // A copy's attributes: the wrong length.
    m.write(OA, &bytes(&[12])).unwrap();
    assert_eq!(token(Sysno::NtDuplicateToken, &[8, 0, OA, 0, 1, OUT], &m), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(token(Sysno::NtDuplicateToken, &[8, 0, OA + 2, 0, 1, OUT], &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
}

/// Pointers so near the end of the address space that what follows them is
/// past it: every call that reads or fills a structure refuses them.
#[test]
fn a_pointer_at_the_end_of_the_address_space_is_refused() {
    let m = token_mem(1);
    let calls: [(Sysno, &[usize]); 11] = [
        (Sysno::NtFilterToken, &[2, 3, 4]),
        (Sysno::NtAdjustGroupsToken, &[2]),
        (Sysno::NtPrivilegeCheck, &[1]),
        (Sysno::NtDuplicateToken, &[2]),
        (Sysno::NtSetInformationToken, &[2]),
        (Sysno::NtAccessCheckByType, &[0, 1, 4, 6, 8]),
        (Sysno::NtAccessCheck, &[0, 3, 5]),
        (Sysno::NtAdjustPrivilegesToken, &[2]),
        (Sysno::NtImpersonateThread, &[2]),
        (Sysno::NtCreatePrivateNamespace, &[2, 3]),
        (Sysno::NtSetEaFile, &[2]),
    ];
    for (nr, pointers) in calls {
        for &i in pointers {
            for back in 1..=64u64 {
                // Every other argument is a pointer to zeros, or one entry.
                let mut args = [OUT; 11];
                args[i] = back.wrapping_neg();
                match nr {
                    Sysno::NtFilterToken => (2..5).filter(|k| *k != i).for_each(|k| args[k] = 0),
                    Sysno::NtAccessCheckByType => (args[0], args[5]) = (if i == 0 { args[0] } else { BUF }, 1),
                    Sysno::NtAccessCheck if i != 0 => args[0] = BUF,
                    Sysno::NtSetInformationToken => (args[1], args[3]) = (u64::from(class::OWNER), 8),
                    Sysno::NtAdjustPrivilegesToken | Sysno::NtAdjustGroupsToken => args[1] = 0,
                    Sysno::NtCreatePrivateNamespace if i == 3 => args[2] = 0,
                    Sysno::NtSetEaFile => args[3] = 8,
                    _ => {}
                }
                m.write(BUF, &bytes(&[0x8000_0001])).unwrap();
                m.write(OUT, &[0; 16]).unwrap();
                let e = d(RawCall::new(nr, &args[..nr.desc().argc as usize]), &m).unwrap_err();
                let bad = [NtStatus::ACCESS_VIOLATION, NtStatus::DATATYPE_MISALIGNMENT];
                assert!(bad.contains(&e), "{nr:?} {i} -{back}: {e:?}");
            }
        }
    }
    // The second half of a status block there: no address, not a panic.
    let at = crate::IosbImage::new(8u64.wrapping_neg(), NtStatus::SUCCESS, 0).information().0;
    assert_eq!(at, 0);
}
