//! M11 (D1120): `FILE_OPEN_BY_FILE_ID`, the open behind `OpenFileById`.
//! Calls go through the real decoder over mock memory.

use super::*;
use crate::handles::{Access, Object};

const READ: u32 = acc::GENERIC_READ | acc::SYNCHRONIZE;

impl T {
    /// `NtCreateFile` with the bytes `id` as the name, relative to `root`.
    fn by_id(&mut self, root: u64, id: &[u8], disposition: u32, options: u32) -> (NtStatus, Handle) {
        self.set_name(root, "");
        let text = NAME + UnicodeString::SIZE as u64;
        let n = id.len() as u16;
        let us = UnicodeString { length: n, maximum_length: n, buffer: BuffPtr::new(text) };
        self.m.write_pod(GuestPtr::new(NAME), &us).unwrap();
        self.m.write(text, id).unwrap();
        self.m.write_u64(OUT, 0).unwrap();
        let options = SYNC | opt::FILE_OPEN_BY_FILE_ID | options;
        let s = self.call(RawCall::new(
            Sysno::NtCreateFile,
            &[OUT, READ as u64, OA, IOSB, 0, 0, 7, disposition as u64, options as u64, 0, 0],
        ));
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    /// `FileInternalInformation`.
    fn handle_id(&mut self, h: Handle) -> u64 {
        assert_eq!(self.query_file(h, 6, 8), NtStatus::SUCCESS);
        self.m.read_u64(BUF).unwrap()
    }
}

#[test]
fn a_file_opens_by_the_id_the_program_was_given() {
    let mut t = T::new("m11-openid");
    let (s, h) = t.create(0, r"\??\C:\work\a.txt", RW | acc::DELETE, disp::FILE_CREATE, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    t.write(h, b"by id", None);
    let id = t.handle_id(h);
    // The hint is any file or directory of the volume.
    let root = t.open(r"\??\C:\app", acc::GENERIC_READ);
    for hint in [root, h] {
        let (s, f) = t.by_id(hint.0, &id.to_le_bytes(), disp::FILE_OPEN, opt::FILE_NON_DIRECTORY_FILE);
        assert_eq!(s, NtStatus::SUCCESS);
        assert_eq!(t.info(), created::FILE_OPENED);
        assert_eq!(t.read(f, 16, None), (NtStatus::SUCCESS, b"by id".to_vec()));
        t.close(f);
    }
    // The 128-bit form (`FileIdInformation`).
    let wide = u128::from(id).to_le_bytes();
    let (s, f) = t.by_id(root.0, &wide, disp::FILE_OPEN, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    t.close(f);
    // After the volume's name, with no root handle.
    for volume in [r"\??\C:\", r"\??\c:\", r"\Device\HarddiskVolume1\"] {
        let mut name: Vec<u8> = volume.encode_utf16().flat_map(u16::to_le_bytes).collect();
        name.extend(id.to_le_bytes());
        let (s, f) = t.by_id(0, &name, disp::FILE_OPEN, 0);
        assert_eq!(s, NtStatus::SUCCESS, "{volume}");
        t.close(f);
        assert_eq!(t.by_id(0, &name[..name.len() - 2], disp::FILE_OPEN, 0).0, NtStatus::INVALID_PARAMETER);
    }
    // A rename through a handle is followed.
    let units: Vec<u8> = r"\??\C:\work\b.txt".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut rename = vec![0u8; 16];
    rename.extend((units.len() as u32).to_le_bytes());
    rename.extend(units);
    let at = field!(buf(), Buf.info).addr();
    t.m.write(at, &rename).unwrap();
    let call = RawCall::new(Sysno::NtSetInformationFile, &[h.0, IOSB, at, rename.len() as u64, 10]);
    assert_eq!(t.call(call), NtStatus::SUCCESS);
    let (s, f) = t.by_id(root.0, &id.to_le_bytes(), disp::FILE_OPEN, 0);
    assert_eq!(s, NtStatus::SUCCESS, "renamed");
    t.close(f);
    // Another file under its name is not it; nor is no file.
    std::fs::rename(t._dirs.path("work/b.txt"), t._dirs.path("work/gone")).unwrap();
    assert_eq!(t.by_id(root.0, &id.to_le_bytes(), disp::FILE_OPEN, 0).0, NtStatus::INVALID_PARAMETER);
    std::fs::write(t._dirs.path("work/b.txt"), b"other").unwrap();
    assert_eq!(t.by_id(root.0, &id.to_le_bytes(), disp::FILE_OPEN, 0).0, NtStatus::INVALID_PARAMETER);
    // A directory.
    let dir = t.handle_id(root);
    let id = dir.to_le_bytes();
    let non_dir = opt::FILE_NON_DIRECTORY_FILE;
    assert_eq!(t.by_id(h.0, &id, disp::FILE_OPEN, non_dir).0, NtStatus::FILE_IS_A_DIRECTORY);
    assert_eq!(t.by_id(h.0, &id, disp::FILE_OPEN, opt::FILE_OPEN_FOR_BACKUP_INTENT).0, NtStatus::SUCCESS);
}

/// `FileIdBothDirectoryInformation` gives ids of files not opened yet.
#[test]
fn a_listed_id_opens_its_file() {
    let mut t = T::new("m11-openid-list");
    std::fs::write(t._dirs.path("work/one.txt"), b"1").unwrap();
    let d = t.open(r"\??\C:\work", acc::GENERIC_READ);
    let mut found = None;
    for _ in 0..3 {
        let s = t.call(RawCall::new(Sysno::NtQueryDirectoryFile, &[d.0, 0, 0, 0, IOSB, BUF, 512, 37, 1, 0, 0]));
        assert_eq!(s, NtStatus::SUCCESS);
        let e: nt_types::abi::FileIdBothDirInformation = t.buf();
        found = Some(e.file_id);
    }
    let id = found.unwrap().to_le_bytes();
    let (s, f) = t.by_id(d.0, &id, disp::FILE_OPEN, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.read(f, 4, None).1, b"1");
}

#[test]
fn bad_opens_by_id() {
    let mut t = T::new("m11-openid-bad");
    let root = t.open(r"\??\C:\work", acc::GENERIC_READ);
    let id = t.handle_id(root).to_le_bytes();
    let open = disp::FILE_OPEN;
    // An id no file has, an object id, other lengths, another disposition.
    assert_eq!(t.by_id(root.0, &u64::MAX.to_le_bytes(), open, 0).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.by_id(root.0, &0u64.to_le_bytes(), open, 0).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.by_id(root.0, &[7; 16], open, 0).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(t.by_id(root.0, &[], open, 0).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.by_id(root.0, &id[..6], open, 0).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.by_id(root.0, &id, disp::FILE_OPEN_IF, 0).0, NtStatus::INVALID_PARAMETER);
    // The root: none, a pseudo handle, a forged one, a stale one, an object
    // that is no file, a pipe.
    assert_eq!(t.by_id(0, &id, open, 0).0, NtStatus::OBJECT_PATH_SYNTAX_BAD);
    assert_eq!(t.by_id(u64::MAX, &id, open, 0).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.by_id(0x1234, &id, open, 0).0, NtStatus::INVALID_HANDLE);
    let p = t.b.handles.insert(Object::Process, Access(0)).unwrap();
    assert_eq!(t.by_id(p.0, &id, open, 0).0, NtStatus::OBJECT_TYPE_MISMATCH);
    let (r, _w) = t.anon(super::m9_pipes::Create::default());
    assert_eq!(t.by_id(r.0, &id, open, 0).0, NtStatus::INVALID_PARAMETER);
    // A name past the mapping.
    t.set_name(root.0, "");
    let us = UnicodeString { length: 8, maximum_length: 8, buffer: BuffPtr::new(NAME + 0xFFC) };
    t.m.write_pod(GuestPtr::new(NAME), &us).unwrap();
    let options = SYNC | opt::FILE_OPEN_BY_FILE_ID;
    let call =
        RawCall::new(Sysno::NtCreateFile, &[OUT, READ as u64, OA, IOSB, 0, 0, 7, open as u64, options as u64, 0, 0]);
    assert_eq!(t.call(call), NtStatus::ACCESS_VIOLATION);
    t.close(root);
    assert_eq!(t.by_id(root.0, &id, open, 0).0, NtStatus::INVALID_HANDLE, "stale");
}
