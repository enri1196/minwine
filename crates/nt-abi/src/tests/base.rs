//! The object calls of D1300, decoded.

use super::*;
use crate::base::BaseRequest;

fn base(nr: Sysno, args: &[u64], m: &VecMemory) -> Result<BaseRequest, NtStatus> {
    d(RawCall::new(nr, args), m).map(|r| match r {
        NtRequest::Base(b) => b,
        r => panic!("{r:?}"),
    })
}

#[test]
fn a_boundary_is_read_by_its_size() {
    let m = mem();
    m.map(BUF + 0x1000, 0x100);
    let at = BUF + 0x1000;
    let head = |total: u32| {
        let words = [1u32, 0, total, 0];
        m.write(at, &words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<_>>()).unwrap();
    };
    head(0x20);
    let open = |out: u64, at: u64| base(Sysno::NtOpenPrivateNamespace, &[out, 3, 0, at], &m);
    let Ok(BaseRequest::PrivateNamespace { create: false, access: 3, attributes: 0, boundary, .. }) = open(OUT, at)
    else {
        panic!()
    };
    assert_eq!(boundary.len(), 0x20);
    // NULL is no descriptor to read either (native run 52106714478, D1417).
    for (out, p, want) in [
        (OUT, 0, NtStatus::ACCESS_VIOLATION),
        (OUT, at + 2, NtStatus::DATATYPE_MISALIGNMENT),
        (OUT, 0x7000_0000, NtStatus::ACCESS_VIOLATION),
        (0, at, NtStatus::ACCESS_VIOLATION),
        (OUT + 4, at, NtStatus::DATATYPE_MISALIGNMENT),
    ] {
        assert_eq!(open(out, p), Err(want), "{out:x} {p:x}");
    }
    // Past its memory, past every descriptor, and shorter than its head.
    for (total, want) in
        [(0x200, NtStatus::ACCESS_VIOLATION), (u32::MAX, NtStatus::INVALID_PARAMETER), (8, NtStatus::INVALID_PARAMETER)]
    {
        head(total);
        assert_eq!(open(OUT, at), Err(want), "{total:x}");
    }
}

#[test]
fn a_link_needs_its_target() {
    let m = mem();
    let link = |out: u64, oa: u64, target: u64| {
        base(Sysno::NtCreateSymbolicLinkObject, &[out, 0xF_0001, oa, target], &m).unwrap_err()
    };
    assert_eq!(link(OUT, 0, 0), NtStatus::ACCESS_VIOLATION);
    assert_eq!(link(OUT, 0, 0x7000_0000), NtStatus::ACCESS_VIOLATION);
    assert_eq!(link(OUT, 0x7000_0000, 0), NtStatus::ACCESS_VIOLATION);
    assert_eq!(link(0, 0, 0), NtStatus::ACCESS_VIOLATION);
    let out = base(Sysno::NtCreateDirectoryObjectEx, &[0, 3, 0, 0, 0], &m);
    assert_eq!(out, Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(
        base(Sysno::NtCompareObjects, &[8, u64::MAX], &m),
        Ok(BaseRequest::Compare { first: Handle(8), second: Handle(u64::MAX) })
    );
}

#[test]
fn a_volume_class_and_a_device_name_are_read_whole() {
    let m = mem();
    m.map(BUF + 0x1000, 0x100);
    let at = BUF + 0x1000;
    m.write(at, &[6, 0, 0, 0, b'a', 0]).unwrap();
    let set = |io: u64, at: u64, len: u64| base(Sysno::NtSetVolumeInformationFile, &[8, io, at, len, 2], &m);
    let Ok(BaseRequest::SetVolume { file: Handle(8), class: 2, data, .. }) = set(OUT, at, 6) else { panic!() };
    assert_eq!(data, [6, 0, 0, 0, b'a', 0]);
    for (io, at, len, want) in [
        (0, at, 6, NtStatus::ACCESS_VIOLATION),
        (OUT, 0, 6, NtStatus::ACCESS_VIOLATION),
        (OUT, at + 2, 6, NtStatus::DATATYPE_MISALIGNMENT),
        (OUT, at, 0x200, NtStatus::ACCESS_VIOLATION),
        (OUT, at, 0xFFFF_FFFF, NtStatus::INVALID_PARAMETER),
    ] {
        assert_eq!(set(io, at, len), Err(want), "{io:x} {at:x} {len:x}");
    }
    let devices = |name: u64, back: u64| base(Sysno::MinwineDosDevices, &[3, name, 0, 0, 0, back], &m);
    let Ok(BaseRequest::DosDevices(d)) = devices(0, 0) else { panic!() };
    assert_eq!((d.op, d.name.len(), d.target.len(), d.length, d.return_length), (3, 0, 0, 0, None));
    assert_eq!(devices(0x7000_0000, 0), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(devices(0, OUT + 2), Err(NtStatus::DATATYPE_MISALIGNMENT));
}
