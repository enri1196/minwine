//! M11 P07 (D1304): the DOS device names programs define, mounted folders and
//! junctions, and volume labels. Calls go through the real decoder over mock
//! memory.

use nt_types::abi::{FileAttributeTagInformation, FileFsVolumeInformation};
use nt_types::file::{fsctl, reparse as rp};
use nt_types::volume::op;

use super::*;

const A: u64 = BUF + 0x1000;
const B: u64 = BUF + 0x3000;
const LIST: u64 = BUF + 0x5000;
const LEN: u64 = BUF + 0x9000;
const UNMAPPED: u64 = 0xDEAD_0000;
const Z_VOLUME: &str = r"\??\Volume{884abbfd-a64b-4ae3-b52d-fd82bf20c6e5}\";

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

impl T {
    /// [`T::new`] with a registry of its own: the other tests' is that of the
    /// folder their folders are in.
    fn alone(name: &str) -> T {
        let mut t = T::new(name);
        t.b.registry = crate::registry::Registry::new(Some(t._dirs.path("prefix")));
        t
    }

    /// A `UNICODE_STRING` at `at`, its text 16 bytes after.
    fn text(&self, at: u64, s: &str) -> u64 {
        let u: Vec<u8> = units(s).iter().flat_map(|c| c.to_le_bytes()).collect();
        let text = GuestPtr::<UnicodeString>::new(at).add(1).addr();
        let n = u.len() as u16;
        self.m.write(text, &u).unwrap();
        let string = UnicodeString { length: n, maximum_length: n, buffer: BuffPtr::new(text) };
        self.m.write_pod(GuestPtr::new(at), &string).unwrap();
        at
    }

    fn devices(&mut self, op: u32, name: &str, target: Option<&str>) -> NtStatus {
        let name = self.text(A, name);
        let target = target.map_or(0, |t| self.text(B, t));
        self.call(RawCall::new(Sysno::MinwineDosDevices, &[op.into(), name, target, LIST, 0x1000, LEN]))
    }

    /// The list the last call gave.
    fn names_given(&self) -> Vec<String> {
        let n = self.m.read_u32(LEN).unwrap() as usize;
        let u: Vec<u16> =
            self.m.read_vec(LIST, n).unwrap().as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        assert!(u.ends_with(&[0, 0]));
        u.split(|&c| c == 0).take_while(|s| !s.is_empty()).map(|s| String::from_utf16(s).unwrap()).collect()
    }

    fn mount(&mut self, folder: &str, substitute: &str) -> NtStatus {
        let buffer = crate::reparse::build(&crate::reparse::Symlink {
            mount_point: true,
            substitute: units(substitute),
            print: Vec::new(),
            relative: false,
        });
        self.on_folder(folder, fsctl::SET_REPARSE_POINT, &buffer)
    }

    fn on_folder(&mut self, folder: &str, code: u32, buffer: &[u8]) -> NtStatus {
        let access = acc::FILE_WRITE_ATTRIBUTES | acc::SYNCHRONIZE;
        let options = SYNC | opt::FILE_OPEN_REPARSE_POINT;
        let (s, h) = self.create(0, folder, access, disp::FILE_OPEN, options);
        assert_eq!(s, NtStatus::SUCCESS, "{folder}");
        let s = self.reparse_ctl(h, code, buffer, 0);
        self.close(h);
        s
    }

    fn folder(&mut self, name: &str) {
        let (s, h) = self.create(0, name, RW, disp::FILE_CREATE, SYNC | opt::FILE_DIRECTORY_FILE);
        assert_eq!(s, NtStatus::SUCCESS, "{name}");
        self.close(h);
    }

    fn opens(&mut self, name: &str) -> NtStatus {
        let (s, h) = self.create(0, name, acc::GENERIC_READ | acc::SYNCHRONIZE, disp::FILE_OPEN, SYNC);
        if s == NtStatus::SUCCESS {
            self.close(h);
        }
        s
    }

    fn set_label(&mut self, h: Handle, label: &str, class: u64) -> NtStatus {
        let text: Vec<u8> = units(label).iter().flat_map(|c| c.to_le_bytes()).collect();
        self.m.write_u32(A, text.len() as u32).unwrap();
        self.m.write(A + 4, &text).unwrap();
        self.call(RawCall::new(Sysno::NtSetVolumeInformationFile, &[h.0, IOSB, A, 4 + text.len() as u64, class]))
    }
}

#[test]
fn a_defined_name_leads_to_its_newest_mapping() {
    let mut t = T::alone("m11-p07-define");
    std::fs::create_dir(t._dirs.path("work/one")).unwrap();
    std::fs::write(t._dirs.path("work/one/f.txt"), b"1").unwrap();
    std::fs::write(t._dirs.path("work/f.txt"), b"0").unwrap();
    assert_eq!(t.opens(r"\??\D:\f.txt"), NtStatus::OBJECT_PATH_NOT_FOUND);
    assert_eq!(t.devices(op::DEFINE, "D:", Some(r"\??\C:\work")), NtStatus::SUCCESS);
    assert_eq!(t.opens(r"\??\d:\F.TXT"), NtStatus::SUCCESS);
    assert_eq!(t.opens(r"\DosDevices\D:"), NtStatus::SUCCESS, "the folder itself");
    assert_eq!(t.opens(r"\??\D:\one\f.txt"), NtStatus::SUCCESS);
    assert_eq!(t.devices(op::DEFINE, "d:", Some(r"\Device\HarddiskVolume1\work\one\")), NtStatus::SUCCESS);
    assert_eq!(t.opens(r"\??\D:\one\f.txt"), NtStatus::OBJECT_PATH_NOT_FOUND);
    assert_eq!(t.opens(r"\??\D:\f.txt"), NtStatus::SUCCESS, "one separator, not two");
    assert_eq!(t.devices(op::QUERY, "D:", None), NtStatus::SUCCESS);
    assert_eq!(t.names_given(), [r"\Device\HarddiskVolume1\work\one\", r"\??\C:\work"]);
    // Through another defined name, and any name, not letters only.
    assert_eq!(t.devices(op::DEFINE, "COM7", Some(r"\??\D:\f.txt")), NtStatus::SUCCESS);
    assert_eq!(t.opens(r"\??\COM7"), NtStatus::SUCCESS);
    assert_eq!(t.devices(op::NAMES, "", None), NtStatus::SUCCESS);
    assert_eq!(t.names_given(), ["D:", "COM7"]);
    // A rename's new name, and what queries attributes.
    let h = t.open(r"\??\D:\f.txt", acc::DELETE);
    t.close(h);
    t.set_name(0, r"\??\D:\f.txt");
    assert_eq!(t.call(RawCall::new(Sysno::NtQueryAttributesFile, &[OA, BUF])), NtStatus::SUCCESS);

    // The newest that begins with the target goes; with none, the newest.
    assert_eq!(t.devices(op::REMOVE, "D:", Some(r"\??\c:\W")), NtStatus::SUCCESS);
    assert_eq!(t.devices(op::REMOVE, "D:", Some(r"\??\C:")), NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(t.devices(op::REMOVE_EXACT, "D:", Some(r"\Device")), NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(
        t.devices(op::REMOVE_EXACT, "D:", Some(r"\device\harddiskvolume1\work\one\")),
        NtStatus::SUCCESS,
        "in any case"
    );
    assert_eq!(t.devices(op::QUERY, "D:", None), NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(t.devices(op::REMOVE, "D:", None), NtStatus::SUCCESS, "nothing to remove (run 52106714478)");
    assert_eq!(t.devices(op::REMOVE, "D:", Some(r"\??\")), NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(t.devices(op::REMOVE, "COM7", None), NtStatus::SUCCESS);
    assert_eq!(t.opens(r"\??\COM7"), NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(t.devices(op::NAMES, "", None), NtStatus::SUCCESS);
    assert_eq!(t.names_given(), [""; 0]);
}

#[test]
fn names_that_lead_in_a_circle_end() {
    let mut t = T::alone("m11-p07-circle");
    assert_eq!(t.devices(op::DEFINE, "P:", Some(r"\??\Q:")), NtStatus::SUCCESS);
    assert_eq!(t.devices(op::DEFINE, "Q:", Some(r"\??\P:\deeper")), NtStatus::SUCCESS);
    assert_eq!(t.opens(r"\??\P:\x"), NtStatus::OBJECT_PATH_NOT_FOUND);
    assert_eq!(t.devices(op::DEFINE, "R:", Some(r"\??\R:")), NtStatus::SUCCESS);
    assert_eq!(t.opens(r"\??\R:\x"), NtStatus::OBJECT_PATH_NOT_FOUND);
    // As many as may be followed, and one more.
    for i in 0..32 {
        let next = if i == 31 { r"\??\C:\work".into() } else { format!(r"\??\n{}", i + 1) };
        assert_eq!(t.devices(op::DEFINE, &format!("n{i}"), Some(&next)), NtStatus::SUCCESS);
    }
    assert_eq!(t.opens(r"\??\n0\"), NtStatus::SUCCESS);
    assert_eq!(t.devices(op::DEFINE, "more", Some(r"\??\n0")), NtStatus::SUCCESS);
    assert_eq!(t.opens(r"\??\more\"), NtStatus::OBJECT_PATH_NOT_FOUND);
    assert_eq!(t.opens(r"\??\GLOBALROOT\??\n0\"), NtStatus::SUCCESS, "from the root of the names");
    // The name of a pipe that is not there.
    assert_eq!(t.devices(op::DEFINE, "pp", Some(r"\Device\NamedPipe\m11-p07-none")), NtStatus::SUCCESS);
    assert_eq!(t.opens(r"\??\pp"), NtStatus::OBJECT_NAME_NOT_FOUND);
}

#[test]
fn dos_device_malicious_arguments() {
    let mut t = T::alone("m11-p07-bad");
    for own in ["C:", "z:", "NUL", "pipe", "MAILSLOT", "GLOBALROOT", "Volume{884abbfd-a64b-4ae3-b52d-fd82bf20c6e5}"] {
        assert_eq!(t.devices(op::DEFINE, own, Some(r"\??\C:\work")), NtStatus::ACCESS_DENIED, "{own}");
        assert_eq!(t.devices(op::REMOVE, own, None), NtStatus::ACCESS_DENIED, "{own}");
    }
    let device = r"\Device\HarddiskVolume1";
    for (op, target, status) in [
        (op::REMOVE, r"\Device\Null", NtStatus::OBJECT_NAME_NOT_FOUND),
        (op::REMOVE_EXACT, r"\Device", NtStatus::OBJECT_NAME_NOT_FOUND),
        (op::REMOVE, r"\device", NtStatus::ACCESS_DENIED),
        (op::REMOVE_EXACT, device, NtStatus::ACCESS_DENIED),
    ] {
        assert_eq!(t.devices(op, "C:", Some(target)), status, "{target}");
    }
    for bad in ["", r"D:\", "a/b", "a\0b", &"x".repeat(256)] {
        assert_eq!(t.devices(op::DEFINE, bad, Some(r"\??\C:")), NtStatus::OBJECT_NAME_INVALID, "{bad:?}");
    }
    assert_eq!(t.devices(op::DEFINE, "D:", None), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.devices(op::DEFINE, "D:", Some("a\0b")), NtStatus::OBJECT_NAME_INVALID);
    assert_eq!(t.devices(6, "D:", None), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.devices(u32::MAX, "D:", None), NtStatus::INVALID_PARAMETER);
    // The mappings of a name have an end.
    let long = format!(r"\??\{}", "y".repeat(3000));
    let made = (0..20).take_while(|_| t.devices(op::DEFINE, "D:", Some(&long)) == NtStatus::SUCCESS).count();
    assert_eq!(made, 10);
    assert_eq!(t.devices(op::DEFINE, "D:", Some(&long)), NtStatus::INSUFFICIENT_RESOURCES);
    // So do all names together, but a mapping is always taken out.
    let made = (0..1024).take_while(|i| t.devices(op::DEFINE, &format!("m{i}"), Some(&long)) == NtStatus::SUCCESS);
    let made = made.count();
    assert!((600..700).contains(&made), "{made}");
    assert_eq!(t.devices(op::DEFINE, "m0", Some(&long)), NtStatus::INSUFFICIENT_RESOURCES);
    assert_eq!(t.devices(op::REMOVE, "D:", None), NtStatus::SUCCESS);
    assert_eq!(t.devices(op::DEFINE, "m0", Some(&long)), NtStatus::SUCCESS);
    // No room, no string, no buffer.
    let name = t.text(A, "D:");
    let nr = Sysno::MinwineDosDevices;
    assert_eq!(t.call(RawCall::new(nr, &[op::QUERY.into(), name, 0, LIST, 8, LEN])), NtStatus::BUFFER_TOO_SMALL);
    assert!(t.m.read_u32(LEN).unwrap() > 50_000);
    assert_eq!(t.call(RawCall::new(nr, &[op::QUERY.into(), UNMAPPED, 0, LIST, 8, LEN])), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(RawCall::new(nr, &[op::NAMES.into(), 0, 0, UNMAPPED, 0x10000, 0])), NtStatus::ACCESS_VIOLATION);
}

#[test]
fn volumes_by_their_guid_and_names_from_the_root() {
    let mut t = T::alone("m11-p07-guid");
    std::fs::write(t._dirs.path("work/f"), b"x").unwrap();
    const C: &str = r"\??\volume{F337767F-14f3-4bb2-b222-e24168967b5d}";
    for name in [
        C.to_string(),
        format!(r"{C}\"),
        format!(r"{C}\work\f"),
        r"\??\GLOBALROOT\Device\HarddiskVolume1\work\f".into(),
        r"\??\GlobalRoot\??\C:\work\f".into(),
        Z_VOLUME.into(),
    ] {
        assert_eq!(t.opens(&name), NtStatus::SUCCESS, "{name}");
    }
    assert_eq!(t.opens(&format!(r"{C}\none")), NtStatus::OBJECT_NAME_NOT_FOUND);
    let other = r"\??\Volume{00000000-0000-0000-0000-000000000000}\";
    assert_eq!(t.opens(other), NtStatus::OBJECT_PATH_NOT_FOUND);
    assert_eq!(t.opens(r"\??\GLOBALROOT"), NtStatus::OBJECT_PATH_NOT_FOUND);
    let deep = format!(r"\??{}\x", r"\GLOBALROOT\??".repeat(2000));
    assert_eq!(vfs::normalize_absolute(&deep), Err(NtStatus::OBJECT_PATH_NOT_FOUND));
}

#[test]
fn a_volume_is_mounted_in_a_folder_and_taken_out() {
    let mut t = T::alone("m11-p07-mount");
    let folder = r"\??\C:\work\mnt";
    t.folder(folder);
    assert_eq!(t.mount(folder, Z_VOLUME), NtStatus::SUCCESS);
    // The host's root is there.
    assert_eq!(t.opens(&format!(r"{folder}\tmp")), NtStatus::SUCCESS);
    assert_eq!(t.devices(op::MOUNTS, "", None), NtStatus::SUCCESS);
    assert_eq!(t.names_given(), [r"C:\work\mnt\", "Z"]);
    let link = SYNC | opt::FILE_OPEN_REPARSE_POINT;
    let (s, h) = t.create(0, folder, acc::FILE_READ_ATTRIBUTES | acc::SYNCHRONIZE, disp::FILE_OPEN, link);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.query_file(h, 35, 8), NtStatus::SUCCESS, "FileAttributeTagInformation");
    assert_eq!(t.buf::<FileAttributeTagInformation>().reparse_tag, rp::TAG_MOUNT_POINT);
    assert_eq!(t.reparse_ctl(h, fsctl::GET_REPARSE_POINT, &[], 1024), NtStatus::SUCCESS);
    let got = crate::reparse::parse(&t.m.read_vec(BUF + 0xB000, t.info() as usize).unwrap()).unwrap();
    assert!(got.mount_point && got.print.is_empty());
    assert_eq!(String::from_utf16(&got.substitute).unwrap(), Z_VOLUME);
    let header = rp::TAG_MOUNT_POINT.to_le_bytes().into_iter().chain([0; 4]).collect::<Vec<u8>>();
    assert_eq!(t.reparse_ctl(h, fsctl::DELETE_REPARSE_POINT, &header, 0), NtStatus::ACCESS_DENIED);
    t.close(h);
}

#[test]
fn no_volume_is_mounted_among_the_hosts_files() {
    let mut t = T::alone("m11-p07-host");
    let outside = Dirs::new("m11-p07-outside");
    let host = outside.path("app");
    std::fs::create_dir(host.join("dir")).unwrap();
    let z = host.join("dir").to_str().unwrap().replace('/', r"\");
    assert_eq!(t.mount(&format!(r"\??\Z:{z}"), Z_VOLUME), NtStatus::NOT_SUPPORTED);
    // Not through a mounted Z: either, nor through a host symlink in C:.
    t.folder(r"\??\C:\work\mnt");
    assert_eq!(t.mount(r"\??\C:\work\mnt", Z_VOLUME), NtStatus::SUCCESS);
    assert_eq!(t.mount(&format!(r"\??\C:\work\mnt{z}"), Z_VOLUME), NtStatus::NOT_SUPPORTED);
    std::os::unix::fs::symlink(&host, t._dirs.path("work/link")).unwrap();
    assert_eq!(t.mount(r"\??\C:\work\link\dir", Z_VOLUME), NtStatus::NOT_SUPPORTED);
    assert!(std::fs::symlink_metadata(host.join("dir")).unwrap().is_dir(), "the host's folder is as it was");
    assert_eq!(t.devices(op::MOUNTS, "", None), NtStatus::SUCCESS);
    assert_eq!(t.names_given(), [r"C:\work\mnt\", "Z"]);
}

#[test]
fn a_full_list_of_mounted_folders_drops_those_that_are_gone() {
    let mut t = T::alone("m11-p07-full");
    let work = t._dirs.path("work");
    let name = |i: usize| format!(r"\??\C:\work\m{i}");
    for i in 0..1024 {
        std::fs::create_dir(work.join(format!("m{i}"))).unwrap();
        assert_eq!(t.mount(&name(i), Z_VOLUME), NtStatus::SUCCESS, "{i}");
    }
    t.folder(&name(1024));
    assert_eq!(t.mount(&name(1024), Z_VOLUME), NtStatus::INSUFFICIENT_RESOURCES, "all of them are there");
    // One goes by its name alone, one is moved: neither takes room, and the
    // moved one, which is not in the list, is still unmounted.
    std::fs::remove_file(work.join("m0")).unwrap();
    std::fs::rename(work.join("m1"), work.join("moved")).unwrap();
    assert_eq!(t.mount(&name(1024), Z_VOLUME), NtStatus::SUCCESS);
    t.folder(&name(0));
    assert_eq!(t.mount(&name(0), Z_VOLUME), NtStatus::SUCCESS);
    let header = rp::TAG_MOUNT_POINT.to_le_bytes().into_iter().chain([0; 4]).collect::<Vec<u8>>();
    assert_eq!(t.on_folder(r"\??\C:\work\moved", fsctl::DELETE_REPARSE_POINT, &header), NtStatus::SUCCESS);
}

#[test]
fn reparse_points_are_deleted_by_their_tag() {
    let mut t = T::alone("m11-p07-unmount");
    let folder = r"\??\C:\work\j";
    t.folder(folder);
    t.folder(r"\??\C:\work\target");
    std::fs::write(t._dirs.path("work/target/f"), b"x").unwrap();
    let header = |tag: u32| tag.to_le_bytes().into_iter().chain([0; 4]).collect::<Vec<u8>>();
    let (mount, symlink) = (header(rp::TAG_MOUNT_POINT), header(rp::TAG_SYMLINK));
    let delete = fsctl::DELETE_REPARSE_POINT;
    assert_eq!(t.on_folder(folder, delete, &mount), NtStatus::NOT_A_REPARSE_POINT);
    // A junction: it is no mounted folder.
    assert_eq!(t.mount(folder, r"\??\C:\work\target"), NtStatus::SUCCESS);
    assert_eq!(t.opens(&format!(r"{folder}\f")), NtStatus::SUCCESS);
    assert_eq!(t.devices(op::MOUNTS, "", None), NtStatus::SUCCESS);
    assert_eq!(t.names_given(), [""; 0]);
    let relative = crate::reparse::build(&crate::reparse::Symlink {
        mount_point: false,
        substitute: units("target"),
        print: units("target"),
        relative: true,
    });
    assert_eq!(t.on_folder(folder, fsctl::SET_REPARSE_POINT, &relative), NtStatus::IO_REPARSE_TAG_MISMATCH);
    assert_eq!(t.on_folder(folder, delete, &symlink), NtStatus::IO_REPARSE_TAG_MISMATCH);
    assert_eq!(t.on_folder(folder, delete, &mount[..7]), NtStatus::IO_REPARSE_DATA_INVALID);
    assert_eq!(t.on_folder(folder, delete, &[]), NtStatus::IO_REPARSE_DATA_INVALID);
    assert_eq!(t.on_folder(folder, delete, &header(1)), NtStatus::IO_REPARSE_TAG_INVALID);
    let mut long = mount.clone();
    long[4] = 1;
    assert_eq!(t.on_folder(folder, delete, &long), NtStatus::IO_REPARSE_DATA_INVALID);
    assert_eq!(t.on_folder(folder, delete, &mount), NtStatus::SUCCESS);
    let there = std::fs::symlink_metadata(t._dirs.path("work/j")).unwrap();
    assert!(there.is_dir(), "the folder stays");
    // Not empty, not a folder, nowhere.
    std::fs::write(t._dirs.path("work/j/f"), b"x").unwrap();
    assert_eq!(t.mount(folder, Z_VOLUME), NtStatus::DIRECTORY_NOT_EMPTY);
    assert_eq!(t.mount(r"\??\C:\work\target\f", Z_VOLUME), NtStatus::NOT_A_DIRECTORY);
    std::fs::remove_file(t._dirs.path("work/j/f")).unwrap();
    assert_eq!(t.mount(folder, r"\??\Q:\x"), NtStatus::NOT_SUPPORTED);
    // Mounted, then removed by its name alone: it is not listed.
    assert_eq!(t.mount(folder, Z_VOLUME), NtStatus::SUCCESS);
    std::fs::remove_file(t._dirs.path("work/j")).unwrap();
    assert_eq!(t.devices(op::MOUNTS, "", None), NtStatus::SUCCESS);
    assert_eq!(t.names_given(), [""; 0]);
}

#[test]
fn a_volume_keeps_its_label() {
    let mut t = T::alone("m11-p07-label");
    let rights = acc::GENERIC_READ | acc::GENERIC_WRITE | acc::SYNCHRONIZE;
    let (s, h) = t.create(0, r"\??\C:\", rights, disp::FILE_OPEN, SYNC | opt::FILE_DIRECTORY_FILE);
    assert_eq!(s, NtStatus::SUCCESS);
    let query = |t: &mut T, len: u64| {
        let s = t.call(RawCall::new(Sysno::NtQueryVolumeInformationFile, &[h.0, IOSB, BUF, len, 1]));
        let n = t.buf::<FileFsVolumeInformation>().volume_label_length as usize;
        let have = (t.info() as usize).saturating_sub(18).min(n);
        let text: Vec<u16> =
            t.m.read_vec(BUF + 18, have).unwrap().as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        (s, n, String::from_utf16(&text).unwrap())
    };
    assert_eq!(query(&mut t, 64), (NtStatus::SUCCESS, 0, String::new()));
    assert_eq!(t.set_label(h, "Games \u{e8}", 2), NtStatus::SUCCESS);
    assert_eq!(query(&mut t, 64), (NtStatus::SUCCESS, 14, "Games \u{e8}".into()));
    assert_eq!(query(&mut t, 26), (NtStatus::BUFFER_OVERFLOW, 14, "Game".into()));
    assert_eq!(t.set_label(h, &"x".repeat(33), 2), NtStatus::INVALID_VOLUME_LABEL);
    assert_eq!(t.set_label(h, "a\0b", 2), NtStatus::INVALID_VOLUME_LABEL);
    assert_eq!(t.set_label(h, &"x".repeat(32), 2), NtStatus::SUCCESS);
    // Another volume has its own.
    let (_, z) = t.create(0, r"\??\Z:\", acc::GENERIC_READ | acc::SYNCHRONIZE, disp::FILE_OPEN, SYNC);
    assert_eq!(t.set_label(z, "no", 2), NtStatus::ACCESS_DENIED, "a handle that only reads");
    assert_eq!(t.set_label(h, "", 2), NtStatus::SUCCESS);
    assert_eq!(query(&mut t, 64), (NtStatus::SUCCESS, 0, String::new()));

    for (class, status) in
        [(1, NtStatus::INVALID_INFO_CLASS), (99, NtStatus::INVALID_INFO_CLASS), (6, NtStatus::NOT_IMPLEMENTED)]
    {
        assert_eq!(t.set_label(h, "a", class), status, "{class}");
    }
    let nr = Sysno::NtSetVolumeInformationFile;
    t.m.write_u32(A, 8).unwrap();
    assert_eq!(t.call(RawCall::new(nr, &[h.0, IOSB, A, 3, 2])), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.call(RawCall::new(nr, &[h.0, IOSB, A, 8, 2])), NtStatus::INVALID_PARAMETER, "a name past the end");
    assert_eq!(t.call(RawCall::new(nr, &[h.0, IOSB, UNMAPPED, 8, 2])), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(RawCall::new(nr, &[h.0, IOSB, A, 0xFFFF_FFFF, 2])), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.set_label(Handle(0x7770), "a", 2), NtStatus::INVALID_HANDLE);
    assert_eq!(t.set_label(Handle(u64::MAX), "a", 2), NtStatus::OBJECT_TYPE_MISMATCH);
    let (s, pipe) = t.create(0, r"\Device\NamedPipe\", rights, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.set_label(pipe, "a", 2), NtStatus::INVALID_DEVICE_REQUEST);
}

#[test]
fn a_files_names_are_found() {
    let mut t = T::alone("m11-p07-links");
    let work = t._dirs.path("work");
    std::fs::create_dir_all(work.join("deep/er")).unwrap();
    std::fs::write(work.join("One"), b"x").unwrap();
    std::fs::write(work.join("other"), b"x").unwrap();
    std::fs::hard_link(work.join("One"), work.join("deep/er/two")).unwrap();
    std::fs::hard_link(work.join("One"), work.join("three")).unwrap();
    // A host symlink is no way to look: this one goes round.
    std::os::unix::fs::symlink(&work, work.join("deep/round")).unwrap();
    let ask = |t: &mut T, name: &str, len: u64| {
        let h = t.open(name, acc::FILE_READ_ATTRIBUTES);
        let s = t.reparse_ctl(h, fsctl::MINWINE_LINK_NAMES, &[], len);
        t.close(h);
        let got = t.m.read_vec(BUF + 0xB000, t.info() as usize).unwrap();
        let u: Vec<u16> = got.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
        (s, String::from_utf16(&u).unwrap())
    };
    let (s, names) = ask(&mut t, r"\??\C:\work\DEEP\er\two", 1024);
    assert_eq!(s, NtStatus::SUCCESS);
    let mut names: Vec<&str> = names.split_terminator('\0').collect();
    assert_eq!(names[0], r"\work\deep\er\two", "the one it is open by, as it is on the disk");
    names.sort_unstable();
    assert_eq!(names, [r"\work\One", r"\work\deep\er\two", r"\work\three"]);
    assert_eq!(ask(&mut t, r"\??\C:\work\other", 1024), (NtStatus::SUCCESS, "\\work\\other\0".into()));
    assert_eq!(ask(&mut t, r"\??\C:\work\other", 8), (NtStatus::BUFFER_OVERFLOW, r"\wor".into()));
    assert_eq!(ask(&mut t, r"\??\C:\work\deep", 1024), (NtStatus::SUCCESS, "\\work\\deep\0".into()));
    let (_, pipe) = t.create(0, r"\Device\NamedPipe\", acc::GENERIC_READ | acc::SYNCHRONIZE, disp::FILE_OPEN, SYNC);
    assert_ne!(t.reparse_ctl(pipe, fsctl::MINWINE_LINK_NAMES, &[], 1024), NtStatus::SUCCESS);
}
