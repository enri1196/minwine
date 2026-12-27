//! M4 handler tests: the information classes, delete and rename, directory
//! scans, path queries, flush, volume information, handle duplication and
//! object information, byte-range locks. As in the M3 tests, every call
//! goes through the real decoder and copy-out over mock memory, and every
//! handler has malicious-argument cases.

use guest_mem::field;
use nt_types::abi::{
    FileAllInformation, FileBasicInformation, FileBothDirInformation, FileDirectoryInformation,
    FileFsAttributeInformation, FileFsDeviceInformation, FileFsFullSizeInformation, FileFsSizeInformation,
    FileFsVolumeInformation, FileFullDirInformation, FileIdBothDirInformation, FileIdFullDirInformation,
    FileIdInformation, FileNameInformation, FileNamesInformation, FileNetworkOpenInformation, FileRenameInformation,
    FileStandardInformation, FileStreamInformation, ObjectBasicInformation, Plain, UnicodeString,
};
use nt_types::file::{attribute, device as dev, duplicate as dupo, info_class as ic};
use nt_types::sync::process as pr;

use super::*;

const DELETE_RW: u32 = RW | acc::DELETE;

impl T {
    fn put(&self, rel: &str, data: &[u8]) {
        std::fs::write(self._dirs.path(rel), data).unwrap();
    }

    fn exists(&self, rel: &str) -> bool {
        self._dirs.path(rel).exists()
    }

    /// Open a directory for listing.
    fn dir(&mut self, name: &str, access: u32) -> Handle {
        let (s, h) = self.create(0, name, access | acc::SYNCHRONIZE, disp::FILE_OPEN, SYNC | opt::FILE_DIRECTORY_FILE);
        assert_eq!(s, NtStatus::SUCCESS, "{name}");
        h
    }

    /// `NtQueryDirectoryFile` into BUF with `len` bytes; the pattern, if
    /// any, goes in the UNICODE_STRING at NAME.
    fn list(
        &mut self,
        h: Handle,
        class: u32,
        len: u64,
        single: bool,
        pattern: Option<&str>,
        restart: bool,
    ) -> NtStatus {
        let name = match pattern {
            Some(p) => {
                self.set_name(0, p);
                NAME
            }
            None => 0,
        };
        let c = RawCall::new(
            Sysno::NtQueryDirectoryFile,
            &[h.0, 0, 0, 0, IOSB, BUF, len, class as u64, single as u64, name, restart as u64],
        );
        self.call(c)
    }

    /// The names in BUF after a directory query of `class`.
    fn names(&self, class: u32) -> Vec<String> {
        let name_at = match class {
            ic::FILE_NAMES_INFORMATION => FileNamesInformation::SIZE,
            ic::FILE_DIRECTORY_INFORMATION => FileDirectoryInformation::SIZE,
            ic::FILE_FULL_DIRECTORY_INFORMATION => FileFullDirInformation::SIZE,
            ic::FILE_BOTH_DIRECTORY_INFORMATION => FileBothDirInformation::SIZE,
            ic::FILE_ID_BOTH_DIRECTORY_INFORMATION => FileIdBothDirInformation::SIZE,
            _ => FileIdFullDirInformation::SIZE,
        };
        let mut out = Vec::new();
        let mut at = BUF;
        loop {
            let n = if class == ic::FILE_NAMES_INFORMATION {
                let e = GuestPtr::<FileNamesInformation>::new(at);
                self.m.read_pod(field!(e, FileNamesInformation.file_name_length)).unwrap()
            } else {
                let e = GuestPtr::<FileDirectoryInformation>::new(at);
                self.m.read_pod(field!(e, FileDirectoryInformation.file_name_length)).unwrap()
            } as usize;
            let b = self.m.read_vec(at + name_at as u64, n).unwrap();
            out.push(
                String::from_utf16(&b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap(),
            );
            let next = self.m.read_u32(at).unwrap();
            if next == 0 {
                return out;
            }
            assert_eq!(next % 8, 0, "entries are 8-byte aligned");
            at += next as u64;
        }
    }

    fn set_file(&mut self, h: Handle, class: u32, data: &[u8]) -> NtStatus {
        self.m.write(BUF + 0x4000, data).unwrap();
        self.call(RawCall::new(
            Sysno::NtSetInformationFile,
            &[h.0, IOSB, BUF + 0x4000, data.len() as u64, class as u64],
        ))
    }

    fn rename(&mut self, h: Handle, root: Handle, name: &str, replace: bool) -> NtStatus {
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        // `ReplaceIfExists` is the low byte of `Flags`.
        let mut d = guest_mem::to_bytes(&FileRenameInformation {
            flags: replace as u32,
            root_directory: root.0,
            file_name_length: units.len() as u32,
            ..Default::default()
        });
        d.extend(units);
        self.set_file(h, ic::FILE_RENAME_INFORMATION, &d)
    }
}

/// A `T` whose decode limits allow rename buffers.
fn t(name: &str) -> T {
    T::new(name)
}

// ------------------------------------------------------------ information classes

#[test]
fn file_information_classes() {
    let mut t = t("classes");
    t.put("work/data.bin", &[7u8; 5000]);
    let h = t.open(r"\??\C:\work\data.bin", acc::GENERIC_READ);
    assert_eq!(t.query_file(h, ic::FILE_BASIC_INFORMATION, 40), NtStatus::SUCCESS);
    let write_time = t.buf::<FileBasicInformation>().last_write_time as u64;
    assert!(write_time > 133_000_000_000_000_000, "a FILETIME of this decade: {write_time}");
    assert_eq!(t.buf::<FileBasicInformation>().file_attributes, attribute::ARCHIVE);
    assert_eq!(t.query_file(h, ic::FILE_STANDARD_INFORMATION, 24), NtStatus::SUCCESS);
    let std = t.buf::<FileStandardInformation>();
    assert_eq!((std.allocation_size, std.end_of_file), (8192, 5000), "allocation in 4 KiB clusters");
    assert_eq!(t.query_file(h, ic::FILE_INTERNAL_INFORMATION, 8), NtStatus::SUCCESS);
    let id = t.buf::<u64>();
    assert!((0x1_0000..0x2_0000).contains(&id), "synthetic, not an inode: {id:#x}");
    let h2 = t.open(r"\??\C:\work\DATA.BIN", acc::GENERIC_READ);
    assert_eq!(t.query_file(h2, ic::FILE_INTERNAL_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.buf::<u64>(), id, "the same file has the same id");
    assert_eq!(t.query_file(h, ic::FILE_ACCESS_INFORMATION, 4), NtStatus::SUCCESS);
    assert_eq!(t.buf::<u32>(), acc::FILE_GENERIC_READ);
    assert_eq!(t.query_file(h, ic::FILE_MODE_INFORMATION, 4), NtStatus::SUCCESS);
    assert_eq!(t.buf::<u32>(), SYNC);
    assert_eq!(t.query_file(h, ic::FILE_NETWORK_OPEN_INFORMATION, 56), NtStatus::SUCCESS);
    let no = t.buf::<FileNetworkOpenInformation>();
    assert_eq!((no.last_write_time as u64, no.end_of_file, no.file_attributes), (write_time, 5000, attribute::ARCHIVE));
    assert_eq!(t.query_file(h, ic::FILE_ATTRIBUTE_TAG_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.query_file(h, ic::FILE_ID_INFORMATION, 24), NtStatus::SUCCESS);
    let fid = t.buf::<FileIdInformation>();
    // The id's low 64 bits.
    assert_eq!(
        (fid.volume_serial_number, u128::from_le_bytes(fid.file_id) as u64),
        (crate::files::VOLUME_SERIAL as u64, id)
    );
    // Names: below the volume, cut with BUFFER_OVERFLOW.
    assert_eq!(t.query_file(h, ic::FILE_NAME_INFORMATION, 200), NtStatus::SUCCESS);
    let want = r"\work\data.bin";
    assert_eq!(t.buf::<FileNameInformation>().file_name_length as usize, 2 * want.len());
    assert_eq!(
        t.m.read_vec(BUF + FileNameInformation::SIZE as u64, 2 * want.len()).unwrap(),
        want.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>()
    );
    assert_eq!(t.query_file(h, ic::FILE_NAME_INFORMATION, 10), NtStatus::BUFFER_OVERFLOW);
    assert_eq!(t.info(), 10, "IoStatus.Information: what was written");
    assert_eq!(t.buf::<FileNameInformation>().file_name_length as usize, 2 * want.len(), "the full length");
    assert_eq!(t.query_file(h, ic::FILE_NAME_INFORMATION, 3), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.query_file(h, ic::FILE_ALL_INFORMATION, 104), NtStatus::BUFFER_OVERFLOW);
    assert_eq!(t.query_file(h, ic::FILE_ALL_INFORMATION, 400), NtStatus::SUCCESS);
    let all = t.buf::<FileAllInformation>();
    assert_eq!({ all.standard_information }.end_of_file, 5000, "StandardInformation.EndOfFile");
    assert_eq!({ all.internal_information }, id, "InternalInformation");
    assert_eq!(t.query_file(h, ic::FILE_ALL_INFORMATION, 99), NtStatus::INFO_LENGTH_MISMATCH);
    // Directories.
    let d = t.dir(r"\??\C:\work", acc::FILE_LIST_DIRECTORY);
    assert_eq!(t.query_file(d, ic::FILE_BASIC_INFORMATION, 40), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileBasicInformation>().file_attributes, attribute::DIRECTORY);
    assert_eq!(t.query_file(d, ic::FILE_NAME_INFORMATION, 100), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileNameInformation>().file_name_length, 10, r"\work");
    // Malicious: misaligned, unmapped, wrong objects.
    let q = |h: Handle, buf, len, class: u32| {
        RawCall::new(Sysno::NtQueryInformationFile, &[h.0, IOSB, buf, len, class as u64])
    };
    assert_eq!(t.call(q(h, BUF + 4, 40, 4)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(q(h, BUF + 2, 4, 8)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(q(h, RO, 40, 4)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(q(h, BUF, 40, 4)), NtStatus::SUCCESS);
    t.close(h);
    assert_eq!(t.call(q(h, BUF, 40, 4)), NtStatus::INVALID_HANDLE, "stale handle");
}

#[test]
fn std_streams_and_devices_answer_their_classes() {
    let mut t = t("stdinfo");
    // Without host fds the std streams answer as pipes.
    assert_eq!(t.query_file(STD_OUTPUT, ic::FILE_STANDARD_INFORMATION, 24), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileStandardInformation>().number_of_links, 1, "one link");
    assert_eq!(t.query_file(STD_OUTPUT, ic::FILE_MODE_INFORMATION, 4), NtStatus::SUCCESS);
    assert_eq!(t.buf::<u32>(), SYNC);
    assert_eq!(t.query_file(STD_INPUT, ic::FILE_ACCESS_INFORMATION, 4), NtStatus::SUCCESS);
    assert_eq!(t.buf::<u32>(), acc::FILE_GENERIC_READ);
    assert_eq!(t.query_file(STD_ERROR, ic::FILE_NAME_INFORMATION, 100), NtStatus::INVALID_DEVICE_REQUEST);
    // A std stream on a regular host file reports it.
    t.put("work/redirected", b"0123456789");
    let f = std::fs::File::open(t._dirs.path("work/redirected")).unwrap();
    t.b.streams.files[1] = Some(f);
    assert_eq!(t.query_file(STD_OUTPUT, ic::FILE_STANDARD_INFORMATION, 24), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileStandardInformation>().end_of_file, 10, "its end of file");
    assert_eq!(t.query_volume(STD_OUTPUT, 4, 8), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileFsDeviceInformation>().device_type, dev::DISK);
    assert_eq!(t.query_volume(STD_ERROR, 4, 8), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileFsDeviceInformation>().device_type, dev::NAMED_PIPE);
    let f = std::fs::File::open("/dev/null").unwrap();
    t.b.streams.files[0] = Some(f);
    assert_eq!(t.query_volume(STD_INPUT, 4, 8), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileFsDeviceInformation>().device_type, dev::NULL);
}

#[test]
fn setting_times_size_and_read_only() {
    let mut t = t("setinfo");
    let (s, h) = t.create(0, r"\??\C:\work\f.txt", RW, disp::FILE_CREATE, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.write(h, b"hello world", None), NtStatus::SUCCESS);
    // End of file, then allocation (which only shrinks).
    assert_eq!(t.set_file(h, ic::FILE_END_OF_FILE_INFORMATION, &5u64.to_le_bytes()), NtStatus::SUCCESS);
    assert_eq!(std::fs::read(t._dirs.path("work/f.txt")).unwrap(), b"hello");
    assert_eq!(t.set_file(h, ic::FILE_ALLOCATION_INFORMATION, &100u64.to_le_bytes()), NtStatus::SUCCESS);
    assert_eq!(std::fs::metadata(t._dirs.path("work/f.txt")).unwrap().len(), 5);
    assert_eq!(t.set_file(h, ic::FILE_ALLOCATION_INFORMATION, &2u64.to_le_bytes()), NtStatus::SUCCESS);
    assert_eq!(std::fs::read(t._dirs.path("work/f.txt")).unwrap(), b"he");
    assert_eq!(t.set_file(h, ic::FILE_END_OF_FILE_INFORMATION, &(-1i64).to_le_bytes()), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.set_file(h, ic::FILE_END_OF_FILE_INFORMATION, &[0; 7]), NtStatus::INFO_LENGTH_MISMATCH);
    // Times: 2001-09-09 01:46:40 UTC as last write; 0 leaves a time alone.
    let ft = crate::files::filetime(1_000_000_000, 0);
    let mut basic = FileBasicInformation { last_write_time: ft as i64, ..Default::default() };
    assert_eq!(t.set_file(h, ic::FILE_BASIC_INFORMATION, &guest_mem::to_bytes(&basic)), NtStatus::SUCCESS);
    use std::os::unix::fs::MetadataExt;
    assert_eq!(std::fs::metadata(t._dirs.path("work/f.txt")).unwrap().mtime(), 1_000_000_000);
    // Read-only maps to the owner's write bit, and back.
    basic.last_write_time = 0;
    basic.file_attributes = attribute::READONLY;
    assert_eq!(t.set_file(h, ic::FILE_BASIC_INFORMATION, &guest_mem::to_bytes(&basic)), NtStatus::SUCCESS);
    assert_eq!(t.query_file(h, ic::FILE_BASIC_INFORMATION, 40), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileBasicInformation>().file_attributes, attribute::ARCHIVE | attribute::READONLY);
    basic.file_attributes = attribute::NORMAL;
    let basic = guest_mem::to_bytes(&basic);
    assert_eq!(t.set_file(h, ic::FILE_BASIC_INFORMATION, &basic), NtStatus::SUCCESS);
    assert_eq!(t.query_file(h, ic::FILE_BASIC_INFORMATION, 40), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileBasicInformation>().file_attributes, attribute::ARCHIVE);
    // Access is checked.
    let ro = t.open(r"\??\C:\work\f.txt", acc::GENERIC_READ);
    assert_eq!(t.set_file(ro, ic::FILE_END_OF_FILE_INFORMATION, &0u64.to_le_bytes()), NtStatus::ACCESS_DENIED);
    assert_eq!(t.set_file(ro, ic::FILE_BASIC_INFORMATION, &basic), NtStatus::ACCESS_DENIED);
    let d = t.dir(r"\??\C:\work", acc::FILE_LIST_DIRECTORY | acc::FILE_WRITE_DATA);
    assert_eq!(t.set_file(d, ic::FILE_END_OF_FILE_INFORMATION, &0u64.to_le_bytes()), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.set_file(STD_OUTPUT, ic::FILE_BASIC_INFORMATION, &basic), NtStatus::INVALID_DEVICE_REQUEST);
}

#[test]
fn a_new_file_can_be_created_read_only() {
    let mut t = t("createro");
    let (s, h) = t.create_with(0, r"\??\C:\work\ro.txt", RW, disp::FILE_CREATE, SYNC, attribute::READONLY);
    assert_eq!(s, NtStatus::SUCCESS);
    // The handle keeps its write access; the file is read-only from now on.
    assert_eq!(t.write(h, b"ro", None), NtStatus::SUCCESS);
    assert_eq!(t.query_file(h, ic::FILE_BASIC_INFORMATION, 40), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileBasicInformation>().file_attributes, attribute::ARCHIVE | attribute::READONLY);
    let (s, _) = t.create(0, r"\??\C:\work\ro.txt", RW, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::ACCESS_DENIED);
    // Opening an existing file leaves its attributes alone.
    t.put("work/rw.txt", b"rw");
    let (s, h) = t.create_with(0, r"\??\C:\work\rw.txt", RW, disp::FILE_OPEN_IF, SYNC, attribute::READONLY);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.query_file(h, ic::FILE_BASIC_INFORMATION, 40), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileBasicInformation>().file_attributes, attribute::ARCHIVE);
}

// ------------------------------------------------------------ delete and rename

#[test]
fn deleting_files_and_directories() {
    let mut t = t("delete");
    t.put("work/a.txt", b"a");
    // Delete on close, with the disposition class.
    let h = t.open(r"\??\C:\work\a.txt", acc::GENERIC_READ | acc::DELETE);
    assert_eq!(t.set_file(h, ic::FILE_DISPOSITION_INFORMATION, &[1]), NtStatus::SUCCESS);
    assert!(t.exists("work/a.txt"), "until the last handle closes");
    assert_eq!(t.query_file(h, ic::FILE_STANDARD_INFORMATION, 24), NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(BUF + 20, 1).unwrap(), [1], "DeletePending");
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert!(!t.exists("work/a.txt"));
    // Cleared again, nothing happens.
    t.put("work/b.txt", b"b");
    let h = t.open(r"\??\C:\work\b.txt", acc::DELETE);
    assert_eq!(t.set_file(h, ic::FILE_DISPOSITION_INFORMATION, &[1]), NtStatus::SUCCESS);
    assert_eq!(t.set_file(h, ic::FILE_DISPOSITION_INFORMATION, &[0]), NtStatus::SUCCESS);
    t.close(h);
    assert!(t.exists("work/b.txt"));
    // POSIX semantics: pending at once, the name goes when the setter
    // closes (D292 rule 8).
    let h = t.open(r"\??\C:\work\b.txt", acc::DELETE);
    assert_eq!(t.set_file(h, ic::FILE_DISPOSITION_INFORMATION_EX, &3u32.to_le_bytes()), NtStatus::SUCCESS);
    assert_eq!(t.create(0, r"\??\C:\work\b.txt", acc::GENERIC_READ, disp::FILE_OPEN, SYNC).0, NtStatus::DELETE_PENDING);
    assert!(t.exists("work/b.txt"));
    t.close(h);
    assert!(!t.exists("work/b.txt"));
    // FILE_DELETE_ON_CLOSE at create.
    let (s, h) = t.create(0, r"\??\C:\work\tmp", DELETE_RW, disp::FILE_CREATE, SYNC | opt::FILE_DELETE_ON_CLOSE);
    assert_eq!(s, NtStatus::SUCCESS);
    assert!(t.exists("work/tmp"));
    t.close(h);
    assert!(!t.exists("work/tmp"));
    // A directory must be empty; a read-only file is refused.
    std::fs::create_dir(t._dirs.path("work/d")).unwrap();
    t.put("work/d/x", b"x");
    let d = t.dir(r"\??\C:\work\d", acc::DELETE);
    assert_eq!(t.set_file(d, ic::FILE_DISPOSITION_INFORMATION, &[1]), NtStatus::DIRECTORY_NOT_EMPTY);
    std::fs::remove_file(t._dirs.path("work/d/x")).unwrap();
    assert_eq!(t.set_file(d, ic::FILE_DISPOSITION_INFORMATION, &[1]), NtStatus::SUCCESS);
    t.close(d);
    assert!(!t.exists("work/d"));
    t.put("work/ro", b"r");
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(t._dirs.path("work/ro"), std::fs::Permissions::from_mode(0o444)).unwrap();
    let h = t.open(r"\??\C:\work\ro", acc::DELETE);
    assert_eq!(t.set_file(h, ic::FILE_DISPOSITION_INFORMATION, &[1]), NtStatus::CANNOT_DELETE);
    assert_eq!(
        t.set_file(h, ic::FILE_DISPOSITION_INFORMATION_EX, &0x11u32.to_le_bytes()),
        NtStatus::SUCCESS,
        "ignore read-only"
    );
    t.close(h);
    assert!(!t.exists("work/ro"));
    // Application files are writable; a drive root cannot be deleted.
    assert_eq!(
        t.create(0, r"\??\C:\app\Prog.exe", acc::DELETE | acc::SYNCHRONIZE, disp::FILE_OPEN, SYNC).0,
        NtStatus::SUCCESS
    );
    let root = t.dir(r"\??\C:\", acc::DELETE);
    assert_eq!(t.set_file(root, ic::FILE_DISPOSITION_INFORMATION, &[1]), NtStatus::ACCESS_DENIED);
    // A file replaced after the mark is not deleted by the stale handle.
    t.put("work/c", b"old");
    let h = t.open(r"\??\C:\work\c", acc::DELETE);
    assert_eq!(t.set_file(h, ic::FILE_DISPOSITION_INFORMATION, &[1]), NtStatus::SUCCESS);
    std::fs::remove_file(t._dirs.path("work/c")).unwrap();
    t.put("work/c", b"new");
    t.close(h);
    assert_eq!(std::fs::read(t._dirs.path("work/c")).unwrap(), b"new");
}

#[test]
fn nt_delete_file() {
    let mut t = t("ntdelete");
    t.put("work/x", b"x");
    std::fs::create_dir_all(t._dirs.path("work/full/sub")).unwrap();
    let del = |t: &mut T, name: &str| {
        t.set_name(0, name);
        t.call(RawCall::new(Sysno::NtDeleteFile, &[OA]))
    };
    assert_eq!(del(&mut t, r"\??\C:\work\x"), NtStatus::SUCCESS);
    assert!(!t.exists("work/x"));
    assert_eq!(del(&mut t, r"\??\C:\work\x"), NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(del(&mut t, r"\??\C:\work\full"), NtStatus::DIRECTORY_NOT_EMPTY);
    assert_eq!(del(&mut t, r"\??\C:\work\full\sub"), NtStatus::SUCCESS);
    assert_eq!(del(&mut t, r"\??\C:\app\Prog.exe"), NtStatus::SUCCESS);
    assert_eq!(del(&mut t, r"\??\C:\work\..\x"), NtStatus::OBJECT_NAME_INVALID);
    assert_eq!(del(&mut t, r"\??\NUL"), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(RawCall::new(Sysno::NtDeleteFile, &[0])), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.call(RawCall::new(Sysno::NtDeleteFile, &[RO])), NtStatus::ACCESS_VIOLATION);
    assert!(!t.exists("app/Prog.exe"));
}

#[test]
fn renaming() {
    let mut t = t("rename");
    t.put("work/a.txt", b"A");
    t.put("work/b.txt", b"B");
    std::fs::create_dir(t._dirs.path("work/sub")).unwrap();
    let h = t.open(r"\??\C:\work\a.txt", acc::GENERIC_READ | acc::DELETE);
    // A bare name stays in the directory; an existing target needs
    // ReplaceIfExists.
    assert_eq!(t.rename(h, Handle::NULL, "b.txt", false), NtStatus::OBJECT_NAME_COLLISION);
    assert_eq!(t.rename(h, Handle::NULL, "c.txt", false), NtStatus::SUCCESS);
    assert!(!t.exists("work/a.txt") && t.exists("work/c.txt"));
    assert_eq!(t.query_file(h, ic::FILE_NAME_INFORMATION, 100), NtStatus::SUCCESS);
    assert_eq!(
        t.buf::<FileNameInformation>().file_name_length,
        2 * r"\work\c.txt".len() as u32,
        "the handle follows the rename"
    );
    assert_eq!(t.rename(h, Handle::NULL, "b.txt", true), NtStatus::SUCCESS);
    assert_eq!(std::fs::read(t._dirs.path("work/b.txt")).unwrap(), b"A");
    // Relative to a directory handle, and absolute.
    let d = t.dir(r"\??\C:\work\sub", acc::FILE_LIST_DIRECTORY);
    assert_eq!(t.rename(h, d, "in-sub", false), NtStatus::SUCCESS);
    assert!(t.exists("work/sub/in-sub"));
    assert_eq!(t.rename(h, Handle::NULL, r"\??\C:\work\back", false), NtStatus::SUCCESS);
    assert!(t.exists("work/back"));
    // Malicious: other roots, escapes, no DELETE, bad buffers.
    assert_eq!(t.rename(h, Handle::NULL, r"\??\C:\app\x", false), NtStatus::SUCCESS);
    assert_eq!(t.rename(h, Handle::NULL, r"\??\C:\work\back", false), NtStatus::SUCCESS);
    assert_eq!(t.rename(h, Handle::NULL, r"\??\D:\x", false), NtStatus::OBJECT_PATH_NOT_FOUND);
    assert_eq!(t.rename(h, Handle::NULL, r"..\escape", false), NtStatus::OBJECT_PATH_SYNTAX_BAD, "not absolute");
    assert_eq!(t.rename(h, Handle::NULL, "..", false), NtStatus::OBJECT_NAME_INVALID);
    assert_eq!(t.rename(h, Handle::NULL, "a:b", false), NtStatus::OBJECT_NAME_INVALID);
    assert_eq!(t.rename(h, Handle(0x7770), "x", false), NtStatus::INVALID_HANDLE);
    assert_eq!(t.rename(h, h, "x", false), NtStatus::NOT_A_DIRECTORY);
    let ro = t.open(r"\??\C:\work\back", acc::GENERIC_READ);
    assert_eq!(t.rename(ro, Handle::NULL, "y", false), NtStatus::ACCESS_DENIED);
    let mut d2 = vec![0u8; 20];
    d2[16..20].copy_from_slice(&9u32.to_le_bytes());
    d2.extend([b'x', 0, b'y', 0, b'z', 0, b'w', 0, b'v']);
    assert_eq!(t.set_file(h, ic::FILE_RENAME_INFORMATION, &d2), NtStatus::INVALID_PARAMETER, "odd length");
    d2[16..20].copy_from_slice(&40u32.to_le_bytes());
    assert_eq!(t.set_file(h, ic::FILE_RENAME_INFORMATION, &d2), NtStatus::INVALID_PARAMETER, "past the buffer");
    assert_eq!(t.set_file(h, ic::FILE_RENAME_INFORMATION, &[0; 19]), NtStatus::INFO_LENGTH_MISMATCH);
    assert!(t.exists("work/back"));
}

// ------------------------------------------------------------ directories

#[test]
fn directory_scans() {
    let mut t = t("scan");
    for n in ["b.txt", "A.txt", "c.dat", "Zeta", "alpha"] {
        t.put(&format!("work/{n}"), n.as_bytes());
    }
    std::fs::create_dir(t._dirs.path("work/Dir")).unwrap();
    // Host names no Windows program could open are left out.
    t.put("work/bad:name", b"");
    std::os::unix::fs::symlink("b.txt", t._dirs.path("work/link")).unwrap();
    let d = t.dir(r"\??\C:\work", acc::FILE_LIST_DIRECTORY);
    let class = ic::FILE_FULL_DIRECTORY_INFORMATION;
    assert_eq!(t.list(d, class, 0x8000, false, None, false), NtStatus::SUCCESS);
    assert_eq!(t.names(class), [".", "..", "A.txt", "alpha", "b.txt", "c.dat", "Dir", "link", "Zeta"], "NTFS order");
    assert_eq!(t.list(d, class, 0x8000, false, None, false), NtStatus::NO_MORE_FILES);
    // Restart with an expression; then one entry at a time.
    assert_eq!(t.list(d, class, 0x8000, false, Some("*.TXT"), true), NtStatus::SUCCESS);
    assert_eq!(t.names(class), ["A.txt", "b.txt"]);
    assert_eq!(t.list(d, ic::FILE_NAMES_INFORMATION, 0x8000, true, Some("<.dat"), true), NtStatus::SUCCESS);
    assert_eq!(t.names(ic::FILE_NAMES_INFORMATION), ["c.dat"]);
    assert_eq!(t.list(d, ic::FILE_NAMES_INFORMATION, 0x8000, true, None, false), NtStatus::NO_MORE_FILES);
    assert_eq!(t.list(d, class, 0x8000, false, Some("nothing*"), true), NtStatus::NO_SUCH_FILE);
    // Entry contents: sizes, attributes, ids.
    assert_eq!(t.list(d, ic::FILE_ID_BOTH_DIRECTORY_INFORMATION, 0x8000, true, Some("c.dat"), true), NtStatus::SUCCESS);
    let e = t.buf::<FileIdBothDirInformation>();
    assert_eq!(e.dir.end_of_file, 5);
    assert_eq!(e.dir.file_attributes, attribute::ARCHIVE);
    assert_eq!(e.short_name_length, 0, "no 8.3 names");
    assert!(e.file_id >= 0x1_0000);
    assert_eq!(t.list(d, ic::FILE_BOTH_DIRECTORY_INFORMATION, 0x8000, true, Some("Dir"), true), NtStatus::SUCCESS);
    assert_eq!({ t.buf::<FileBothDirInformation>().dir }.file_attributes, attribute::DIRECTORY);
    // A buffer that holds only part of the first name: BUFFER_OVERFLOW,
    // and the scan moves on. Smaller than the fixed part: a length error.
    assert_eq!(t.list(d, ic::FILE_DIRECTORY_INFORMATION, 66, false, Some("alpha"), true), NtStatus::BUFFER_OVERFLOW);
    assert_eq!(t.buf::<FileDirectoryInformation>().file_name_length, 10, "the full length");
    assert_eq!(t.list(d, ic::FILE_DIRECTORY_INFORMATION, 63, false, None, true), NtStatus::INFO_LENGTH_MISMATCH);
    // A buffer for two entries returns two, then the rest.
    assert_eq!(t.list(d, ic::FILE_NAMES_INFORMATION, 40, false, None, true), NtStatus::SUCCESS);
    assert_eq!(t.names(ic::FILE_NAMES_INFORMATION), [".", ".."]);
    // Malicious: not a directory, no list access, bad classes, buffers,
    // events, handles.
    let f = t.open(r"\??\C:\work\b.txt", acc::GENERIC_READ);
    assert_eq!(t.list(f, class, 0x8000, false, None, false), NtStatus::INVALID_PARAMETER);
    let noaccess = t.dir(r"\??\C:\work", acc::FILE_READ_ATTRIBUTES);
    assert_eq!(t.list(noaccess, class, 0x8000, false, None, false), NtStatus::ACCESS_DENIED);
    assert_eq!(t.list(d, ic::FILE_BASIC_INFORMATION, 0x8000, false, None, false), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(t.list(d, 0, 0x8000, false, None, false), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(t.list(STD_OUTPUT, class, 0x8000, false, None, false), NtStatus::INVALID_DEVICE_REQUEST);
    assert_eq!(t.list(Handle::CURRENT_PROCESS, class, 0x8000, false, None, false), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.list(Handle(0x4444), class, 0x8000, false, None, false), NtStatus::INVALID_HANDLE);
    let q = |buf: u64, event: u64| {
        RawCall::new(Sysno::NtQueryDirectoryFile, &[d.0, event, 0, 0, IOSB, buf, 0x100, class as u64, 0, 0, 1])
    };
    assert_eq!(t.call(q(0, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(q(BUF + 2, 0)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(q(BUF, 4)), NtStatus::NOT_SUPPORTED, "no events: synchronous only");
    assert_eq!(t.call(q(RO, 0)), NtStatus::ACCESS_VIOLATION, "an unwritable buffer");
    assert_eq!(t.call(q(u64::MAX - 0x3F, 0)), NtStatus::ACCESS_VIOLATION, "wrapping");
    // The Ex form: flags instead of booleans.
    let ex = |flags: u64| {
        RawCall::new(Sysno::NtQueryDirectoryFileEx, &[d.0, 0, 0, 0, IOSB, BUF, 0x8000, class as u64, flags, 0])
    };
    assert_eq!(t.call(ex(1 | 2)), NtStatus::SUCCESS);
    assert_eq!(t.names(class), ["."]);
    assert_eq!(t.call(ex(4)), NtStatus::NOT_SUPPORTED, "SL_INDEX_SPECIFIED");
}

/// A hidden `System32` file (D848) is left out of `System32`'s listing,
/// cannot be opened, and is reported absent; another directory's file of
/// the same name is listed.
#[test]
fn hidden_system32_files_are_not_listed() {
    let mut t = t("hidden");
    t.put("system32/nvapi64.dll", b"MZ");
    t.put("system32/atiadlxx.dll", b"MZ");
    t.put("work/nvapi64.dll", b"MZ");
    t.b.hide_system32_files(vec!["NVAPI64.dll".into()], || vec!["NVAPI64.dll".into()]);
    let class = ic::FILE_NAMES_INFORMATION;
    let d = t.dir(r"\??\C:\Windows\System32", acc::FILE_LIST_DIRECTORY);
    assert_eq!(t.list(d, class, 0x8000, false, None, false), NtStatus::SUCCESS);
    assert_eq!(t.names(class), [".", "..", "atiadlxx.dll", "ntdll.dll"]);
    assert_eq!(t.list(d, class, 0x8000, false, Some("nvapi*"), true), NtStatus::NO_SUCH_FILE);
    let (s, _) = t.create(0, r"\??\C:\Windows\System32\nvapi64.dll", RW, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::OBJECT_NAME_NOT_FOUND);
    let (s, _) = t.create(0, r"\??\C:\Windows\System32\nvapi64.dll", RW, disp::FILE_CREATE, SYNC);
    assert_eq!(s, NtStatus::ACCESS_DENIED);
    let w = t.dir(r"\??\C:\work", acc::FILE_LIST_DIRECTORY);
    assert_eq!(t.list(w, class, 0x8000, false, None, false), NtStatus::SUCCESS);
    assert_eq!(t.names(class), [".", "..", "nvapi64.dll"]);
}

/// D859: under the System32 overlay, the prefix's own System32 files the
/// overlay lacks are listed and open; the overlay's names win.
#[test]
fn the_prefix_system32_files_are_listed_under_the_overlay() {
    let mut t = t("prefix-system32");
    std::fs::create_dir_all(t._dirs.path("Windows/System32")).unwrap();
    t.put("system32/atiadlxx.dll", b"MZ");
    t.put("Windows/System32/mfc140u.dll", b"MZ");
    t.put("Windows/System32/NTDLL.DLL", b"the prefix's");
    let class = ic::FILE_NAMES_INFORMATION;
    let d = t.dir(r"\??\C:\Windows\System32", acc::FILE_LIST_DIRECTORY);
    assert_eq!(t.list(d, class, 0x8000, false, None, false), NtStatus::SUCCESS);
    assert_eq!(t.names(class), [".", "..", "atiadlxx.dll", "mfc140u.dll", "ntdll.dll"]);
    assert_eq!(t.list(d, class, 0x8000, false, Some("mfc*"), true), NtStatus::SUCCESS);
    assert_eq!(t.names(class), ["mfc140u.dll"]);
    let (s, _) = t.create(0, r"\??\C:\Windows\System32\MFC140U.dll", RW, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
}

#[test]
fn path_attribute_queries() {
    let mut t = t("attrs");
    t.put("work/f", b"12345");
    let q = |t: &mut T, nr, root: u64, name: &str, out: u64| {
        t.set_name(root, name);
        t.call(RawCall::new(nr, &[OA, out]))
    };
    assert_eq!(q(&mut t, Sysno::NtQueryAttributesFile, 0, r"\??\C:\work\F", BUF), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileBasicInformation>().file_attributes, attribute::ARCHIVE);
    assert_eq!(q(&mut t, Sysno::NtQueryFullAttributesFile, 0, r"\??\C:\work\f", BUF), NtStatus::SUCCESS);
    let no = t.buf::<FileNetworkOpenInformation>();
    assert_eq!((no.end_of_file, no.file_attributes), (5, attribute::ARCHIVE));
    assert_eq!(q(&mut t, Sysno::NtQueryAttributesFile, 0, r"\??\C:\work", BUF), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileBasicInformation>().file_attributes, attribute::DIRECTORY);
    let d = t.dir(r"\??\C:\work", acc::FILE_LIST_DIRECTORY);
    assert_eq!(q(&mut t, Sysno::NtQueryAttributesFile, d.0, "f", BUF), NtStatus::SUCCESS, "relative to a handle");
    assert_eq!(q(&mut t, Sysno::NtQueryAttributesFile, 0, r"\??\C:\work\nope", BUF), NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(q(&mut t, Sysno::NtQueryAttributesFile, 0, r"\??\C:\work\nope\x", BUF), NtStatus::OBJECT_PATH_NOT_FOUND);
    assert_eq!(q(&mut t, Sysno::NtQueryAttributesFile, 0, r"\??\C:\work\f\", BUF), NtStatus::OBJECT_NAME_INVALID);
    assert_eq!(q(&mut t, Sysno::NtQueryAttributesFile, 0, r"\??\C:\Windows", BUF), NtStatus::SUCCESS);
    assert_eq!(q(&mut t, Sysno::NtQueryAttributesFile, 0, r"\??\NUL", BUF), NtStatus::INVALID_DEVICE_REQUEST);
    assert_eq!(q(&mut t, Sysno::NtQueryAttributesFile, 0, r"\??\C:\work\f", 0), NtStatus::ACCESS_VIOLATION);
    assert_eq!(q(&mut t, Sysno::NtQueryAttributesFile, 0, r"\??\C:\work\f", BUF + 2), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(q(&mut t, Sysno::NtQueryAttributesFile, 0, r"\??\C:\work\f", RO), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(RawCall::new(Sysno::NtQueryAttributesFile, &[0, BUF])), NtStatus::INVALID_PARAMETER);
    std::os::unix::fs::symlink("f", t._dirs.path("work/link")).unwrap();
    assert_eq!(
        q(&mut t, Sysno::NtQueryAttributesFile, 0, r"\??\C:\work\link", BUF),
        NtStatus::SUCCESS,
        "symlinks follow their targets"
    );
}

// ------------------------------------------------------------ flush, volume

impl T {
    fn query_volume(&mut self, h: Handle, class: u32, len: u64) -> NtStatus {
        self.call(RawCall::new(Sysno::NtQueryVolumeInformationFile, &[h.0, IOSB, BUF, len, class as u64]))
    }
}

#[test]
fn flush_buffers() {
    let mut t = t("flush");
    let (_, w) = t.create(0, r"\??\C:\work\w", RW, disp::FILE_CREATE, SYNC);
    let flush = |t: &mut T, h: Handle, iosb| t.call(RawCall::new(Sysno::NtFlushBuffersFile, &[h.0, iosb]));
    assert_eq!(flush(&mut t, w, IOSB), NtStatus::SUCCESS);
    assert_eq!(flush(&mut t, STD_OUTPUT, IOSB), NtStatus::SUCCESS);
    let r = t.open(r"\??\C:\app\Prog.exe", acc::GENERIC_READ);
    assert_eq!(flush(&mut t, r, IOSB), NtStatus::ACCESS_DENIED);
    assert_eq!(flush(&mut t, STD_INPUT, IOSB), NtStatus::ACCESS_DENIED);
    assert_eq!(flush(&mut t, Handle::CURRENT_THREAD, IOSB), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(flush(&mut t, Handle(0x10000), IOSB), NtStatus::INVALID_HANDLE);
    assert_eq!(flush(&mut t, w, 0), NtStatus::ACCESS_VIOLATION);
    assert_eq!(flush(&mut t, w, IOSB + 4), NtStatus::DATATYPE_MISALIGNMENT);
}

#[test]
fn stream_information() {
    let mut t = t("streams");
    t.put("work/s.txt", b"hello");
    let f = t.open(r"\??\C:\work\s.txt", acc::GENERIC_READ);
    // A file has its unnamed data stream, and nothing else.
    t.m.write(BUF, &[0xAA; 64]).unwrap();
    assert_eq!(t.query_file(f, ic::FILE_STREAM_INFORMATION, 64), NtStatus::SUCCESS);
    assert_eq!(t.info(), 38, "24 bytes, then \"::$DATA\"");
    let st = t.buf::<FileStreamInformation>();
    assert_eq!(st.next_entry_offset, 0, "the last entry");
    assert_eq!(st.stream_name_length, 14);
    assert_eq!(st.stream_size, 5);
    assert_eq!(st.stream_allocation_size, 4096, "whole clusters");
    let name = t.m.read_vec(BUF + FileStreamInformation::SIZE as u64, 14).unwrap();
    assert_eq!(name, "::$DATA".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>());
    // An entry that does not fit is not written.
    assert_eq!(t.query_file(f, ic::FILE_STREAM_INFORMATION, 37), NtStatus::BUFFER_OVERFLOW);
    assert_eq!(t.info(), 0);
    assert_eq!(t.query_file(f, ic::FILE_STREAM_INFORMATION, 38), NtStatus::SUCCESS);
    assert_eq!(t.query_file(f, ic::FILE_STREAM_INFORMATION, 31), NtStatus::INFO_LENGTH_MISMATCH);
    // An empty file still has the stream; a directory has none.
    t.put("work/empty", b"");
    let e = t.open(r"\??\C:\work\empty", acc::GENERIC_READ);
    assert_eq!(t.query_file(e, ic::FILE_STREAM_INFORMATION, 64), NtStatus::SUCCESS);
    assert_eq!((t.info(), t.buf::<FileStreamInformation>().stream_size), (38, 0));
    let d = t.dir(r"\??\C:\work", acc::FILE_LIST_DIRECTORY);
    assert_eq!(t.query_file(d, ic::FILE_STREAM_INFORMATION, 64), NtStatus::SUCCESS);
    assert_eq!(t.info(), 0, "no stream");
    // Bad arguments.
    let q = |h: Handle, buf| RawCall::new(Sysno::NtQueryInformationFile, &[h.0, IOSB, buf, 64, 22]);
    assert_eq!(t.call(q(f, BUF + 4)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(q(f, BUF + 0x10000 - 8)), NtStatus::ACCESS_VIOLATION, "past the mapping");
    assert_eq!(t.call(q(Handle::CURRENT_PROCESS, BUF)), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(q(Handle(0x888), BUF)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.call(q(STD_OUTPUT, BUF)), NtStatus::INVALID_DEVICE_REQUEST, "a pipe has no streams");
}

#[test]
fn cancel_io_with_nothing_pending() {
    let mut t = t("cancel");
    let cancel = |t: &mut T, h: Handle, req, iosb| t.call(RawCall::new(Sysno::NtCancelIoFileEx, &[h.0, req, iosb]));
    let f = t.open(r"\??\C:\app\Prog.exe", acc::GENERIC_READ);
    t.m.write_u64(IOSB, 0x1234).unwrap();
    assert_eq!(cancel(&mut t, f, 0, IOSB), NtStatus::NOT_FOUND, "nothing is pending");
    assert_eq!(t.m.read_u64(IOSB).unwrap(), 0x1234, "a failure leaves the IO_STATUS_BLOCK alone");
    assert_eq!(cancel(&mut t, f, BUF, IOSB), NtStatus::NOT_FOUND, "not that request either");
    assert_eq!(cancel(&mut t, STD_INPUT, 0, IOSB), NtStatus::NOT_FOUND);
    let d = t.dir(r"\??\C:\work", acc::FILE_LIST_DIRECTORY);
    assert_eq!(cancel(&mut t, d, 0, IOSB), NtStatus::NOT_FOUND);
    let (s, n) = t.create(0, r"\??\NUL", acc::GENERIC_WRITE | acc::SYNCHRONIZE, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(cancel(&mut t, n, 0, IOSB), NtStatus::NOT_FOUND);
    // No access right is needed.
    let z = t.open(r"\??\C:\app\Prog.exe", acc::SYNCHRONIZE);
    assert_eq!(cancel(&mut t, z, 0, IOSB), NtStatus::NOT_FOUND);
    // Not a file: other objects, pseudo-handles, bad and stale handles.
    let c = RawCall::new(Sysno::NtCreateEvent, &[OUT, 0x1F_0003, 0, 0, 0]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    let ev = Handle(t.m.read_u64(OUT).unwrap());
    assert_eq!(cancel(&mut t, ev, 0, IOSB), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(cancel(&mut t, Handle::CURRENT_PROCESS, 0, IOSB), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(cancel(&mut t, Handle::CURRENT_THREAD, 0, IOSB), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(cancel(&mut t, Handle::NULL, 0, IOSB), NtStatus::INVALID_HANDLE);
    assert_eq!(cancel(&mut t, Handle(0x10000), 0, IOSB), NtStatus::INVALID_HANDLE);
    assert_eq!(t.close(f), NtStatus::SUCCESS);
    assert_eq!(cancel(&mut t, f, 0, IOSB), NtStatus::INVALID_HANDLE, "stale");
    // The IO_STATUS_BLOCK must be writable and aligned.
    assert_eq!(cancel(&mut t, z, 0, 0), NtStatus::ACCESS_VIOLATION);
    assert_eq!(cancel(&mut t, z, 0, IOSB + 4), NtStatus::DATATYPE_MISALIGNMENT);
}

#[test]
fn volume_information() {
    let mut t = t("volume");
    let f = t.open(r"\??\C:\app\Prog.exe", acc::GENERIC_READ);
    assert_eq!(t.query_volume(f, 4, 8), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileFsDeviceInformation>().device_type, dev::DISK);
    assert_eq!(t.query_volume(f, 1, 64), NtStatus::SUCCESS);
    assert_eq!({ t.buf::<FileFsVolumeInformation>().volume_serial_number }, crate::files::VOLUME_SERIAL);
    assert_eq!(t.query_volume(f, 3, 24), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileFsSizeInformation>().total_allocation_units as u64 * 4096, crate::files::VOLUME_BYTES);
    assert_eq!(t.query_volume(f, 7, 32), NtStatus::SUCCESS);
    let full = t.buf::<FileFsFullSizeInformation>();
    assert_eq!(full.caller_available_allocation_units as u64 * 4096, crate::files::VOLUME_FREE_BYTES);
    assert_eq!(t.query_volume(f, 5, 64), NtStatus::SUCCESS);
    let a = t.buf::<FileFsAttributeInformation>();
    assert_eq!(a.maximum_component_name_length, 255);
    assert_eq!(a.file_system_name_length, 8, "NTFS");
    assert_eq!(t.query_volume(f, 5, 14), NtStatus::BUFFER_OVERFLOW, "the name cut");
    assert_eq!(t.query_volume(f, 5, 11), NtStatus::INFO_LENGTH_MISMATCH);
    let (_, nul) = t.create(0, r"\??\NUL", RW, disp::FILE_OPEN, SYNC);
    assert_eq!(t.query_volume(nul, 4, 8), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileFsDeviceInformation>().device_type, dev::NULL);
    assert_eq!(t.query_volume(nul, 1, 64), NtStatus::INVALID_DEVICE_REQUEST);
    assert_eq!(t.query_volume(STD_OUTPUT, 4, 8), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileFsDeviceInformation>().device_type, dev::NAMED_PIPE);
    assert_eq!(t.query_volume(f, 2, 64), NtStatus::NOT_IMPLEMENTED, "FileFsLabelInformation");
    assert_eq!(t.query_volume(f, 0, 64), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(t.query_volume(f, 99, 64), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(t.query_volume(f, 4, 7), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.query_volume(Handle::CURRENT_PROCESS, 4, 8), NtStatus::OBJECT_TYPE_MISMATCH);
    let c = RawCall::new(Sysno::NtQueryVolumeInformationFile, &[f.0, IOSB, BUF + 4, 24, 3]);
    assert_eq!(t.call(c), NtStatus::DATATYPE_MISALIGNMENT);
    let c = RawCall::new(Sysno::NtQueryVolumeInformationFile, &[f.0, IOSB, RO, 24, 3]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
}

// ------------------------------------------------------------ handles as objects

impl T {
    fn dup(&mut self, src: Handle, access: u32, attrs: u32, options: u32) -> (NtStatus, Handle) {
        self.m.write_u64(OUT, 0).unwrap();
        let c = RawCall::new(
            Sysno::NtDuplicateObject,
            &[u64::MAX, src.0, u64::MAX, OUT, access as u64, attrs as u64, options as u64],
        );
        let s = self.call(c);
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }
}

#[test]
fn duplicated_handles_share_the_file() {
    let mut t = t("dup");
    t.put("work/f", b"abcdef");
    let h = t.open(r"\??\C:\work\f", acc::GENERIC_READ);
    let (s, d) = t.dup(h, 0, 0, dupo::SAME_ACCESS);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_ne!(d, h);
    assert_eq!(t.read(h, 2, None).1, b"ab");
    assert_eq!(t.read(d, 2, None).1, b"cd", "one file pointer");
    // Less access is fine, more is refused.
    let (s, narrow) = t.dup(h, acc::FILE_READ_ATTRIBUTES, 0, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.read(narrow, 1, None).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.dup(h, acc::GENERIC_WRITE, 0, 0).0, NtStatus::ACCESS_DENIED, "no escalation");
    assert_eq!(t.dup(h, acc::GENERIC_ALL, 0, 0).0, NtStatus::ACCESS_DENIED);
    // Close source: closed even when the duplicate fails.
    let (s, moved) = t.dup(d, 0, 0, dupo::SAME_ACCESS | dupo::CLOSE_SOURCE);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.close(d), NtStatus::INVALID_HANDLE);
    assert_eq!(t.dup(moved, acc::GENERIC_WRITE, 0, dupo::CLOSE_SOURCE).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.close(moved), NtStatus::INVALID_HANDLE);
    // Inheritance is recorded.
    let (_, inh) = t.dup(h, 0, nt_types::file::OBJ_INHERIT, dupo::SAME_ACCESS);
    assert!(t.b.handles().get(inh).unwrap().inherit);
    // Std streams duplicate too.
    let (s, out) = t.dup(STD_OUTPUT, 0, 0, dupo::SAME_ACCESS);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.write(out, b"via dup", None), NtStatus::SUCCESS);
    assert_eq!(&*t.out.0.lock().unwrap(), b"via dup");
}

#[test]
fn duplicating_pseudo_handles_and_bad_arguments() {
    let mut t = t("duppseudo");
    let (s, p) = t.dup(Handle::CURRENT_PROCESS, 0, 0, dupo::SAME_ACCESS);
    assert_eq!(s, NtStatus::SUCCESS);
    assert!(matches!(t.b.handles().get(p).unwrap().object, Object::Process));
    let (s, th) = t.dup(Handle::CURRENT_THREAD, 0, 0, dupo::SAME_ACCESS);
    assert_eq!(s, NtStatus::SUCCESS);
    assert!(matches!(t.b.handles().get(th).unwrap().object, Object::Thread(_)));
    // A real process handle works where -1 does.
    let q = RawCall::new(Sysno::NtQueryInformationProcess, &[p.0, 0, BUF, 48, 0]);
    assert_eq!(t.call(q), NtStatus::SUCCESS);
    let q = RawCall::new(Sysno::NtQueryInformationProcess, &[th.0, 0, BUF, 48, 0]);
    assert_eq!(t.call(q), NtStatus::OBJECT_TYPE_MISMATCH);
    // Process arguments must be the current process.
    let c = |sp: u64, tp: u64, out: u64| RawCall::new(Sysno::NtDuplicateObject, &[sp, STD_OUTPUT.0, tp, out, 0, 0, 2]);
    assert_eq!(t.call(c(STD_INPUT.0, u64::MAX, OUT)), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(c(u64::MAX, u64::MAX - 1, OUT)), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(c(0x8888, u64::MAX, OUT)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.call(c(p.0, p.0, OUT)), NtStatus::SUCCESS);
    // Target pointer: NULL only with close-source, aligned, writable; an
    // undeliverable handle is closed again.
    assert_eq!(t.call(c(u64::MAX, u64::MAX, 0)), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.call(c(u64::MAX, u64::MAX, OUT + 4)), NtStatus::DATATYPE_MISALIGNMENT);
    let before = t.b.handles().len();
    assert_eq!(t.call(c(u64::MAX, u64::MAX, RO)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.b.handles().len(), before, "the orphan was closed");
    assert_eq!(t.dup(Handle(0x9990), 0, 0, 2).0, NtStatus::INVALID_HANDLE);
    let mut c2 = RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, 4, u64::MAX, OUT, 0, 0, 2]);
    c2.argc = 6;
    assert_eq!(t.call(c2), NtStatus::INVALID_PARAMETER);
    // TerminateProcess through a duplicated handle ends the process.
    let c = RawCall::new(Sysno::NtTerminateProcess, &[p.0, 3]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    assert_eq!(t.b.exit_status(), Some(3));
}

#[test]
fn object_information_and_handle_flags() {
    let mut t = t("objinfo");
    let h = t.open(r"\??\C:\work", acc::FILE_LIST_DIRECTORY);
    let q = |h: Handle, class: u64, buf: u64, len: u64, rl: u64| {
        RawCall::new(Sysno::NtQueryObject, &[h.0, class, buf, len, rl])
    };
    assert_eq!(t.call(q(h, 0, BUF, 56, OUT)), NtStatus::SUCCESS);
    let obi = t.buf::<ObjectBasicInformation>();
    assert_eq!(obi.granted_access, acc::FILE_LIST_DIRECTORY | acc::SYNCHRONIZE, "GrantedAccess");
    assert_eq!(t.call(q(h, 0, BUF, 55, OUT)), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.call(q(h, 1, BUF, 0x200, OUT)), NtStatus::SUCCESS);
    let us = t.buf::<UnicodeString>();
    let len = us.length as usize;
    let name = t.m.read_vec(us.buffer.addr(), len).unwrap();
    let name =
        String::from_utf16(&name.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap();
    assert_eq!(name, r"\Device\HarddiskVolume1\work");
    assert_eq!(t.call(q(h, 1, BUF, 8, OUT)), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.m.read_u32(OUT).unwrap() as usize, 16 + len + 2, "ReturnLength says what is needed");
    assert_eq!(t.call(q(h, 2, BUF, 0x200, 0)), NtStatus::SUCCESS);
    assert_eq!(t.call(q(Handle::CURRENT_PROCESS, 2, BUF, 0x200, 0)), NtStatus::SUCCESS);
    assert_eq!(t.call(q(h, 4, BUF, 2, 0)), NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(BUF, 2).unwrap(), [0, 0]);
    assert_eq!(t.call(q(h, 3, BUF, 0x200, 0)), NtStatus::NOT_IMPLEMENTED, "ObjectTypesInformation");
    assert_eq!(t.call(q(h, 99, BUF, 0x200, 0)), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(t.call(q(Handle(0x5550), 0, BUF, 56, 0)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.call(q(h, 1, BUF + 4, 0x200, 0)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(q(h, 1, RO, 0x200, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(q(h, 0, BUF, 56, OUT + 2)), NtStatus::DATATYPE_MISALIGNMENT);
    // Protect from close, then release.
    let set = |t: &mut T, h: Handle, class: u64, flags: &[u8]| {
        t.m.write(BUF + 0x100, flags).unwrap();
        t.call(RawCall::new(Sysno::NtSetInformationObject, &[h.0, class, BUF + 0x100, flags.len() as u64]))
    };
    assert_eq!(set(&mut t, h, 4, &[1, 1]), NtStatus::SUCCESS);
    assert_eq!(t.close(h), NtStatus::HANDLE_NOT_CLOSABLE);
    assert_eq!(t.call(q(h, 4, BUF, 2, 0)), NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(BUF, 2).unwrap(), [1, 1]);
    assert_eq!(set(&mut t, h, 4, &[0, 0]), NtStatus::SUCCESS);
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert_eq!(set(&mut t, STD_OUTPUT, 4, &[0]), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(set(&mut t, STD_OUTPUT, 0, &[0, 0]), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(set(&mut t, Handle::CURRENT_PROCESS, 4, &[0, 0]), NtStatus::INVALID_HANDLE);
    assert_eq!(set(&mut t, h, 4, &[0, 0]), NtStatus::INVALID_HANDLE, "closed");
    let c = RawCall::new(Sysno::NtSetInformationObject, &[STD_OUTPUT.0, 4, 0, 2]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    let c = RawCall::new(Sysno::NtSetInformationObject, &[STD_OUTPUT.0, 4, BUF, 1 << 20]);
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER, "huge length");
}

// ------------------------------------------------------------ locks

impl T {
    /// The range `off`, `len` written at `OUT`: the addresses of its
    /// `ByteOffset` and `Length`.
    fn range(&self, off: u64, len: u64) -> (u64, u64) {
        let r = GuestPtr::<LockRange>::new(OUT);
        self.m.write_pod(r, &LockRange { offset: off as i64, length: len as i64 }).unwrap();
        (field!(r, LockRange.offset).addr(), field!(r, LockRange.length).addr())
    }

    fn lock(&mut self, h: Handle, off: u64, len: u64, fail_now: bool, exclusive: bool) -> NtStatus {
        let (o, l) = self.range(off, len);
        let c = RawCall::new(Sysno::NtLockFile, &[h.0, 0, 0, 0, IOSB, o, l, 0, fail_now as u64, exclusive as u64]);
        self.call(c)
    }

    /// A waiting exclusive `NtLockFile`, dispatched without blocking.
    fn lock_dispatch(&mut self, h: Handle, off: u64, len: u64) -> Handled {
        let (o, l) = self.range(off, len);
        let c = RawCall::new(Sysno::NtLockFile, &[h.0, 0, 0, 0, IOSB, o, l, 0, 0, 1]);
        let req = nt_abi::decode(&c, &self.m, &Limits { max_io_len: 0x1_0000, max_info_len: 64 }).unwrap();
        self.b.dispatch(&CTX, req)
    }

    fn unlock(&mut self, h: Handle, off: u64, len: u64) -> NtStatus {
        let (o, l) = self.range(off, len);
        self.call(RawCall::new(Sysno::NtUnlockFile, &[h.0, IOSB, o, l, 0]))
    }
}

#[test]
fn byte_range_locks() {
    let mut t = t("locks");
    t.put("work/db", b"");
    let a = t.open(r"\??\C:\work\db", acc::GENERIC_READ | acc::GENERIC_WRITE);
    let b = t.open(r"\??\C:\work\db", acc::GENERIC_READ | acc::GENERIC_WRITE);
    assert_eq!(t.lock(a, 100, 10, true, true), NtStatus::SUCCESS);
    assert_eq!(t.lock(b, 105, 10, true, false), NtStatus::LOCK_NOT_GRANTED, "overlaps an exclusive lock");
    assert_eq!(t.lock(a, 105, 1, true, true), NtStatus::LOCK_NOT_GRANTED, "even through the same handle");
    assert_eq!(t.lock(b, 110, 10, true, true), NtStatus::SUCCESS, "adjacent");
    assert_eq!(t.lock(b, 0, 1, false, true), NtStatus::SUCCESS);
    // A lock that has to wait waits for a release, at most WAIT_POLL, then
    // the call is dispatched again (D289): not granted while b holds it.
    let Handled::Block(wait) = t.lock_dispatch(a, 0, 1) else { panic!("every lock attempt runs blocked") };
    let started = std::time::Instant::now();
    let Unblocked::Retry(retry) = wait.run() else { panic!("still in the way: try again") };
    assert!(started.elapsed() >= crate::locks::WAIT_POLL / 2, "it waited");
    assert_eq!(t.unlock(b, 0, 1), NtStatus::SUCCESS);
    let Handled::Block(op) = t.b.dispatch(&CTX, retry) else { panic!("the retry runs blocked") };
    let Unblocked::Reply(reply) = op.run() else { panic!("granted once b let go") };
    assert_eq!(nt_abi::complete(&reply, &t.m).status, NtStatus::SUCCESS);
    assert_eq!(t.lock(b, 0, 1, true, true), NtStatus::LOCK_NOT_GRANTED, "a now holds it");
    assert_eq!(t.unlock(a, 0, 1), NtStatus::SUCCESS);
    // Shared locks overlap each other.
    assert_eq!(t.lock(a, 200, 10, true, false), NtStatus::SUCCESS);
    assert_eq!(t.lock(b, 205, 10, true, false), NtStatus::SUCCESS);
    assert_eq!(t.lock(b, 205, 1, true, true), NtStatus::LOCK_NOT_GRANTED);
    // Unlock exactly what was locked.
    assert_eq!(t.unlock(a, 100, 9), NtStatus::RANGE_NOT_LOCKED);
    assert_eq!(t.unlock(b, 100, 10), NtStatus::RANGE_NOT_LOCKED, "another handle's lock");
    assert_eq!(t.unlock(a, 100, 10), NtStatus::SUCCESS);
    assert_eq!(t.lock(b, 100, 10, true, true), NtStatus::SUCCESS);
    // Closing the last handle releases the locks.
    let (_, b2) = t.dup(b, 0, 0, dupo::SAME_ACCESS);
    t.close(b);
    assert_eq!(t.lock(a, 100, 10, true, true), NtStatus::LOCK_NOT_GRANTED, "the duplicate still holds them");
    t.close(b2);
    assert_eq!(t.lock(a, 100, 10, true, true), NtStatus::SUCCESS);
    // Malicious: overflowing range, missing pointers, events, objects.
    assert_eq!(t.lock(a, u64::MAX - 1, 5, true, true), NtStatus::INVALID_LOCK_RANGE);
    let c = RawCall::new(Sysno::NtLockFile, &[a.0, 0, 0, 0, IOSB, 0, OUT + 8, 0, 1, 1]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    let c = RawCall::new(Sysno::NtLockFile, &[a.0, 8, 0, 0, IOSB, OUT, OUT + 8, 0, 1, 1]);
    assert_eq!(t.call(c), NtStatus::NOT_SUPPORTED);
    let c = RawCall::new(Sysno::NtUnlockFile, &[a.0, IOSB, RO, OUT + 8, 0]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    let d = t.dir(r"\??\C:\work", acc::FILE_LIST_DIRECTORY);
    assert_eq!(t.lock(d, 0, 1, true, true), NtStatus::INVALID_PARAMETER, "a directory (observed, D288)");
    assert_eq!(t.lock(STD_OUTPUT, 0, 1, true, true), NtStatus::INVALID_DEVICE_REQUEST);
    assert_eq!(t.lock(Handle::CURRENT_THREAD, 0, 1, true, true), NtStatus::OBJECT_TYPE_MISMATCH);
    let attrs_only = t.open(r"\??\C:\work\db", acc::FILE_READ_ATTRIBUTES);
    assert_eq!(t.lock(attrs_only, 0, 1, true, true), NtStatus::ACCESS_DENIED);
}

/// The rules native run r1 settled (D288).
#[test]
fn byte_range_lock_rules_observed_natively() {
    let mut t = t("lockrules");
    t.put("work/db", b"0123456789");
    let a = t.open(r"\??\C:\work\db", acc::GENERIC_READ | acc::GENERIC_WRITE);
    let b = t.open(r"\??\C:\work\db", acc::GENERIC_READ | acc::GENERIC_WRITE);
    // A shared lock over the owner's own exclusive one is granted; another
    // owner's is not (rule 2).
    assert_eq!(t.lock(a, 10, 10, true, true), NtStatus::SUCCESS);
    assert_eq!(t.lock(a, 15, 1, true, false), NtStatus::SUCCESS, "shared over its own exclusive");
    assert_eq!(t.lock(b, 15, 1, true, false), NtStatus::LOCK_NOT_GRANTED);
    assert_eq!(t.lock(a, 12, 1, true, true), NtStatus::LOCK_NOT_GRANTED, "exclusive over its own");
    assert_eq!(t.unlock(a, 15, 1), NtStatus::SUCCESS);
    // Zero length (rule 6): strictly inside an exclusive range is refused,
    // the owner's own too unless shared; at its edges it is granted.
    assert_eq!(t.lock(b, 15, 0, true, true), NtStatus::LOCK_NOT_GRANTED);
    assert_eq!(t.lock(b, 15, 0, true, false), NtStatus::LOCK_NOT_GRANTED);
    assert_eq!(t.lock(a, 15, 0, true, true), NtStatus::LOCK_NOT_GRANTED, "inside its own exclusive range");
    assert_eq!(t.lock(b, 10, 0, true, true), NtStatus::SUCCESS, "at the start");
    assert_eq!(t.lock(b, 20, 0, true, true), NtStatus::SUCCESS, "at the end");
    assert_eq!(t.unlock(a, 10, 10), NtStatus::SUCCESS);
    // Any number of zero-length locks at one offset, each unlocked once.
    assert_eq!(t.lock(a, 70, 0, true, true), NtStatus::SUCCESS);
    assert_eq!(t.lock(a, 70, 0, true, true), NtStatus::SUCCESS);
    assert_eq!(t.lock(b, 70, 0, true, true), NtStatus::SUCCESS);
    assert_eq!(t.lock(b, 65, 10, true, true), NtStatus::LOCK_NOT_GRANTED, "a range over zero-length locks");
    assert_eq!(t.write(b, b"x", Some(70)), NtStatus::SUCCESS, "zero-length locks stop no write");
    assert_eq!(t.unlock(a, 70, 0), NtStatus::SUCCESS);
    assert_eq!(t.unlock(a, 70, 0), NtStatus::SUCCESS);
    assert_eq!(t.unlock(a, 70, 0), NtStatus::RANGE_NOT_LOCKED);
    // Ranges up to 2^64 (rule 5).
    assert_eq!(t.lock(a, u64::MAX - 15, 16, true, true), NtStatus::SUCCESS, "ends at 2^64");
    assert_eq!(t.lock(a, 2, u64::MAX, true, true), NtStatus::INVALID_LOCK_RANGE, "past 2^64");
    assert_eq!(t.unlock(a, 2, u64::MAX), NtStatus::INVALID_LOCK_RANGE, "an unlock past 2^64 too (D291)");
    assert_eq!(t.lock(b, 0, u64::MAX, true, true), NtStatus::LOCK_NOT_GRANTED, "the whole-file idiom meets it");
    assert_eq!(t.lock(b, 1 << 63, 1, true, true), NtStatus::SUCCESS, "distinct ranges above 2^63");
    assert_eq!(t.lock(a, (1 << 63) + 1, 1, true, true), NtStatus::SUCCESS);
    assert_eq!(t.unlock(a, u64::MAX - 15, 16), NtStatus::SUCCESS);
    // Access (rule 12): append-only and attributes-only handles cannot lock.
    let append = t.open(r"\??\C:\work\db", acc::FILE_APPEND_DATA | acc::SYNCHRONIZE);
    assert_eq!(t.lock(append, 0, 1, true, true), NtStatus::ACCESS_DENIED);
    let ro = t.open(r"\??\C:\work\db", acc::GENERIC_READ);
    assert_eq!(t.lock(ro, 300, 1, true, true), NtStatus::SUCCESS, "a read-only handle locks exclusively");
    // Bad and stale handles.
    assert_eq!(t.lock(Handle(0x9990), 0, 1, true, true), NtStatus::INVALID_HANDLE);
    assert_eq!(t.unlock(Handle(0x9990), 0, 1), NtStatus::INVALID_HANDLE);
    assert_eq!(t.unlock(Handle::CURRENT_PROCESS, 0, 1), NtStatus::OBJECT_TYPE_MISMATCH);
    // An attempt whose handle's last close came first takes nothing (D289).
    let c = t.open(r"\??\C:\work\db", acc::GENERIC_READ | acc::GENERIC_WRITE);
    let Handled::Block(op) = t.lock_dispatch(c, 500, 1) else { panic!("every lock attempt runs blocked") };
    t.close(c);
    let Unblocked::Reply(reply) = op.run() else { panic!("ended") };
    assert_eq!(nt_abi::complete(&reply, &t.m).status, NtStatus::CANCELLED);
    assert_eq!(t.lock(b, 500, 1, true, true), NtStatus::SUCCESS, "nothing left behind");
    let held = t.b.locks.len();
    t.close(a);
    t.close(b);
    t.close(ro);
    assert!(t.b.locks.len() < held && t.b.locks.is_empty(), "every lock went with its last handle");
}

#[test]
fn reads_and_writes_respect_locks() {
    let mut t = t("lockio");
    t.put("work/db", b"0123456789");
    let a = t.open(r"\??\C:\work\db", acc::GENERIC_READ | acc::GENERIC_WRITE);
    let b = t.open(r"\??\C:\work\db", acc::GENERIC_READ | acc::GENERIC_WRITE);
    assert_eq!(t.lock(a, 2, 4, true, true), NtStatus::SUCCESS);
    assert_eq!(t.read(b, 2, Some(0)).0, NtStatus::SUCCESS, "before the range");
    assert_eq!(t.read(b, 2, Some(1)).0, NtStatus::FILE_LOCK_CONFLICT, "overlaps the start");
    assert_eq!(t.write(b, b"x", Some(5)), NtStatus::FILE_LOCK_CONFLICT);
    assert_eq!(t.read(b, 4, Some(6)).0, NtStatus::SUCCESS, "after the range");
    assert_eq!(t.read(a, 4, Some(2)).0, NtStatus::SUCCESS, "the owner");
    assert_eq!(t.write(a, b"ab", Some(2)), NtStatus::SUCCESS);
    // A shared lock stops every write, the owner's too, and no read.
    assert_eq!(t.lock(b, 8, 2, true, false), NtStatus::SUCCESS);
    assert_eq!(t.write(b, b"x", Some(9)), NtStatus::FILE_LOCK_CONFLICT);
    assert_eq!(t.write(a, b"x", Some(8)), NtStatus::FILE_LOCK_CONFLICT);
    assert_eq!(t.read(a, 2, Some(8)).0, NtStatus::SUCCESS);
    // A huge request at the end of the offsets does not overflow.
    assert_eq!(t.read(b, 16, Some(i64::MAX - 4)).0, NtStatus::END_OF_FILE);
    assert_eq!(t.unlock(a, 2, 4), NtStatus::SUCCESS);
    assert_eq!(t.read(b, 2, Some(1)).0, NtStatus::SUCCESS);
}

// ------------------------------------------------------------ the rest

#[test]
fn every_nt_layer_call_checks_its_argument_count() {
    let mut t = t("argc");
    for desc in nt_types::SYSCALLS.iter().filter(|s| s.class == nt_types::Class::Broker) {
        for argc in [desc.argc.wrapping_sub(1), desc.argc + 1, 16] {
            if argc == desc.argc || argc > 16 {
                continue;
            }
            let c = RawCall { nr: desc.nr as u32, argc, args: [0; 16] };
            assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER, "{} with argc {argc}", desc.name);
        }
    }
}

/// Another handle of the process has the cookie only with the right to write
/// its memory, which phnt names; Windows refuses the limited query right alone
/// (native run 52106714478, D1416).
#[test]
fn the_process_cookie_takes_the_right_to_write() {
    const PROCESS_VM_WRITE: u32 = 0x20;
    let mut t = t("cookie-right");
    t.b.set_cookie(7);
    let own = t.b.process_id();
    let limited = pr::QUERY_LIMITED_INFORMATION;
    for (access, status) in [
        (limited, NtStatus::ACCESS_DENIED),
        (limited | pr::QUERY_INFORMATION, NtStatus::ACCESS_DENIED),
        (PROCESS_VM_WRITE, NtStatus::SUCCESS),
        (pr::ALL_ACCESS, NtStatus::SUCCESS),
    ] {
        let (st, h) = t.open_process(own, access);
        assert_eq!(st, NtStatus::SUCCESS);
        let q = RawCall::new(Sysno::NtQueryInformationProcess, &[h.0, 36, BUF, 4, 0]);
        assert_eq!(t.call(q), status, "{access:#x}");
    }
    assert_eq!(t.buf::<u32>(), 7);
}

#[test]
fn process_cookie_and_processor_information() {
    let mut t = t("cookie");
    t.b.set_cookie(0x1234_5678);
    let q = RawCall::new(Sysno::NtQueryInformationProcess, &[u64::MAX, 36, BUF, 4, 0]);
    assert_eq!(t.call(q), NtStatus::SUCCESS);
    assert_eq!(t.buf::<u32>(), 0x1234_5678);
    let q = RawCall::new(Sysno::NtQueryInformationProcess, &[u64::MAX, 36, BUF, 8, 0]);
    assert_eq!(t.call(q), NtStatus::INFO_LENGTH_MISMATCH);
    let q = RawCall::new(Sysno::NtQueryInformationProcess, &[u64::MAX, 36, BUF + 1, 4, 0]);
    assert_eq!(t.call(q), NtStatus::DATATYPE_MISALIGNMENT);
    let q = RawCall::new(Sysno::NtQuerySystemInformation, &[1, BUF, 12, OUT]);
    assert_eq!(t.call(q), NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(BUF, 4).unwrap(), [9, 0, 6, 0], "AMD64, level 6");
    let q = RawCall::new(Sysno::NtQuerySystemInformation, &[1, BUF, 11, OUT]);
    assert_eq!(t.call(q), NtStatus::INFO_LENGTH_MISMATCH);
}

/// Publish a synchronous transfer's outcome (D312) to the test memory.
fn publish_transfer(t: &mut T, done: crate::files::Transfer) -> NtStatus {
    let mut recorder = crate::pending::Recorder::default();
    let status = t.b.complete_transfer(&CTX, done, &mut recorder).expect("the thread is served");
    nt_abi::complete(&NtReply::Out { status, outputs: recorder.outputs }, &t.m).status
}

#[test]
fn resolved_io_survives_handle_reuse_and_last_close_releases_locks() {
    let mut t = t("io-close-reuse");
    t.put("work/original", b"original");
    t.put("work/replacement", b"replacement");
    let h = t.open(r"\??\C:\work\original", acc::GENERIC_READ);
    assert_eq!(t.lock(h, 0, 8, true, true), NtStatus::SUCCESS);
    let req = NtRequest::ReadFile {
        file: h,
        notify: nt_abi::IoNotify::NONE,
        io_status: GuestPtr::new(IOSB),
        buffer: GuestPtr::new(BUF),
        length: 8,
        byte_offset: None,
        key: None,
    };
    let Handled::Block(op) = t.b.dispatch(&CTX, req) else { panic!("read must be deferred") };
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert!(t.b.locks.is_empty(), "count handles, not the pending I/O Arc");
    let replacement = t.open(r"\??\C:\work\replacement", acc::GENERIC_READ);
    assert_eq!(replacement, h, "reuse the numeric handle");
    // A synchronous read is a direct transfer (D312).
    let Unblocked::Transfer(done) = op.run() else { panic!("a synchronous read ends with its transfer") };
    assert_eq!(publish_transfer(&mut t, done), NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(BUF, 8).unwrap(), b"original");
    assert_eq!(t.read(replacement, 11, None).1, b"replacement");
}

#[test]
fn concurrent_shared_position_and_independent_append_handles_preserve_every_write() {
    use std::sync::Barrier;
    for append in [false, true] {
        let mut t = t(if append { "io-append" } else { "io-position" });
        t.put("work/f", b"");
        let first = t.open(r"\??\C:\work\f", acc::GENERIC_WRITE);
        let mut operations = Vec::new();
        let barrier = Arc::new(Barrier::new(16));
        for i in 0..16u8 {
            let handle = if append {
                t.open(r"\??\C:\work\f", acc::FILE_APPEND_DATA)
            } else {
                let (status, h) = t.dup(first, 0, 0, dupo::SAME_ACCESS);
                assert_eq!(status, NtStatus::SUCCESS);
                h
            };
            let req = NtRequest::WriteFile {
                file: handle,
                notify: nt_abi::IoNotify::NONE,
                io_status: GuestPtr::new(IOSB),
                data: vec![i; 256],
                buffer: GuestPtr::new(BUF),
                length: 256,
                byte_offset: None,
                key: None,
            };
            let Handled::Block(op) = t.b.dispatch(&CTX, req) else { panic!("write must be deferred") };
            let barrier = barrier.clone();
            operations.push(std::thread::spawn(move || {
                barrier.wait();
                op.run()
            }));
        }
        for op in operations {
            let Unblocked::Transfer(done) = op.join().unwrap() else { panic!("a synchronous write is a transfer") };
            assert_eq!(publish_transfer(&mut t, done), NtStatus::SUCCESS);
        }
        assert!(t.b.requests().is_empty(), "a direct transfer records no request (D312)");
        let data = std::fs::read(t._dirs.path("work/f")).unwrap();
        assert_eq!(data.len(), 16 * 256);
        let mut values: Vec<_> = data
            .as_chunks::<256>()
            .0
            .iter()
            .map(|chunk| {
                assert!(chunk.iter().all(|&value| value == chunk[0]));
                chunk[0]
            })
            .collect();
        values.sort();
        assert_eq!(values, (0..16u8).collect::<Vec<_>>());
    }
}

#[test]
fn sharing_is_symmetric_survives_duplicates_and_precedes_truncation() {
    let mut t = t("sharing");
    t.put("work/shared", b"retained");
    let open = |t: &mut T, access: u32, share: u32, disposition: u32| {
        t.set_name(0, r"\??\C:\work\shared");
        let status = t.call(RawCall::new(
            Sysno::NtCreateFile,
            &[
                OUT,
                (access | acc::SYNCHRONIZE) as u64,
                OA,
                IOSB,
                0,
                0,
                share as u64,
                disposition as u64,
                SYNC as u64,
                0,
                0,
            ],
        ));
        (status, Handle(t.m.read_u64(OUT).unwrap()))
    };
    let (status, first) = open(&mut t, acc::GENERIC_READ, 1, disp::FILE_OPEN);
    assert_eq!(status, NtStatus::SUCCESS);
    t.set_name(0, r"\??\C:\work\shared");
    assert_eq!(t.call(RawCall::new(Sysno::NtDeleteFile, &[OA])), NtStatus::SHARING_VIOLATION);
    t.put("work/replacement", b"source");
    let source = t.open(r"\??\C:\work\replacement", acc::DELETE);
    // A target another open holds is not replaced (D292 rule 12).
    assert_eq!(t.rename(source, Handle::NULL, r"\??\C:\work\shared", true), NtStatus::ACCESS_DENIED);
    t.close(source);
    assert_eq!(std::fs::read(t._dirs.path("work/replacement")).unwrap(), b"source");
    assert_eq!(open(&mut t, acc::GENERIC_WRITE, 7, disp::FILE_OVERWRITE).0, NtStatus::SHARING_VIOLATION);
    assert_eq!(std::fs::read(t._dirs.path("work/shared")).unwrap(), b"retained");
    assert_eq!(
        open(&mut t, acc::GENERIC_READ, 0, disp::FILE_OPEN).0,
        NtStatus::SHARING_VIOLATION,
        "new share must allow earlier readers"
    );
    let (status, attrs) = open(&mut t, acc::FILE_READ_ATTRIBUTES, 0, disp::FILE_OPEN);
    assert_eq!(status, NtStatus::SUCCESS, "attribute-only open is exempt");
    t.close(attrs);
    let (status, duplicate) = t.dup(first, acc::FILE_READ_ATTRIBUTES, 0, 0);
    assert_eq!(status, NtStatus::SUCCESS);
    t.close(first);
    assert_eq!(
        open(&mut t, acc::DELETE, 7, disp::FILE_OPEN).0,
        NtStatus::SHARING_VIOLATION,
        "narrowed duplicate retains original sharing"
    );
    t.close(duplicate);
    let (status, writer) = open(&mut t, acc::GENERIC_WRITE, 7, disp::FILE_OVERWRITE);
    assert_eq!(status, NtStatus::SUCCESS);
    t.close(writer);
    assert_eq!(std::fs::read(t._dirs.path("work/shared")).unwrap(), b"");
}
