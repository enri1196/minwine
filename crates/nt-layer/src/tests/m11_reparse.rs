//! M11 (D833): `ReOpenFile`'s relative open of a file through its own
//! handle, and symlink reparse points (`FSCTL_SET_REPARSE_POINT`,
//! `FSCTL_GET_REPARSE_POINT`, `FILE_OPEN_REPARSE_POINT`, attributes,
//! listings, deletes). Calls go through the real decoder over mock memory.

use nt_types::abi::FileBasicInformation;
use nt_types::file::{attribute as attr, fsctl, reparse as rp};

use super::*;
use crate::handles::{Access, Object};

const IN: u64 = BUF + 0xA000;
const OUTB: u64 = BUF + 0xB000;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// A symlink `REPARSE_DATA_BUFFER`.
fn symlink(substitute: &str, print: &str, flags: u32) -> Vec<u8> {
    let mut v = crate::reparse::build(&crate::reparse::Symlink {
        mount_point: false,
        substitute: w(substitute),
        print: w(print),
        relative: false,
    });
    v[16..20].copy_from_slice(&flags.to_le_bytes());
    v
}

impl T {
    /// `NtCreateFile` relative to `root` with no name (`ReOpenFile`).
    fn reopen(&mut self, root: u64, access: u32, share: u32, options: u32) -> (NtStatus, Handle) {
        let oa = ObjectAttributes::new(0, nt_types::file::OBJ_CASE_INSENSITIVE);
        self.m.write_pod(GuestPtr::new(OA), &ObjectAttributes { root_directory: root, ..oa }).unwrap();
        self.m.write_u64(OUT, 0).unwrap();
        let s = self.call(RawCall::new(
            Sysno::NtCreateFile,
            &[OUT, access as u64, OA, IOSB, 0, 0, share as u64, disp::FILE_OPEN as u64, options as u64, 0, 0],
        ));
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    /// A handle to `name` that reads its attributes.
    pub(super) fn attributes_handle(&mut self, name: &str, options: u32) -> Handle {
        let (s, h) = self.create(0, name, acc::FILE_READ_ATTRIBUTES | acc::SYNCHRONIZE, disp::FILE_OPEN, options);
        assert_eq!(s, NtStatus::SUCCESS, "{name}");
        h
    }

    /// `NtFsControlFile` with `input` at `IN` and `out_len` bytes at `OUTB`.
    pub(super) fn reparse_ctl(&mut self, h: Handle, code: u32, input: &[u8], out_len: u64) -> NtStatus {
        self.m.write(IN, input).unwrap();
        let input_ptr = if input.is_empty() { 0 } else { IN };
        let out = if out_len == 0 { 0 } else { OUTB };
        let call = RawCall::new(
            Sysno::NtFsControlFile,
            &[h.0, 0, 0, 0, IOSB, code as u64, input_ptr, input.len() as u64, out, out_len],
        );
        // The decoder's own limits: a reparse buffer is longer than the
        // tests' 64-byte information limit.
        let req = match nt_abi::decode(&call, &self.m, &Limits::default()) {
            Ok(r) => r,
            Err(s) => return s,
        };
        let reply = self.b.handle(&CTX, req);
        nt_abi::complete(&reply, &self.m).status
    }

    /// `NtQueryAttributesFile`: the status and the attributes.
    fn path_attributes(&mut self, name: &str) -> (NtStatus, u32) {
        self.set_name(0, name);
        let s = self.call(RawCall::new(Sysno::NtQueryAttributesFile, &[OA, BUF]));
        (s, self.buf::<FileBasicInformation>().file_attributes)
    }

    /// A new symlink reparse point at `name` (a directory with `dir`).
    fn make_link(&mut self, name: &str, dir: bool, buffer: &[u8]) -> NtStatus {
        let kind = if dir { opt::FILE_DIRECTORY_FILE } else { opt::FILE_NON_DIRECTORY_FILE };
        let access = acc::DELETE | acc::FILE_WRITE_ATTRIBUTES | acc::SYNCHRONIZE;
        let (s, h) = self.create(0, name, access, disp::FILE_CREATE, SYNC | opt::FILE_OPEN_REPARSE_POINT | kind);
        assert_eq!(s, NtStatus::SUCCESS, "{name}");
        let r = self.reparse_ctl(h, fsctl::SET_REPARSE_POINT, buffer, 0);
        self.close(h);
        r
    }

    /// Open `name` itself and delete it (a POSIX-less delete disposition).
    fn delete_link(&mut self, name: &str, dir: bool) -> NtStatus {
        let kind = if dir { opt::FILE_DIRECTORY_FILE } else { opt::FILE_NON_DIRECTORY_FILE };
        let access = acc::DELETE | acc::SYNCHRONIZE;
        let (s, h) = self.create(0, name, access, disp::FILE_OPEN, SYNC | opt::FILE_OPEN_REPARSE_POINT | kind);
        if s != NtStatus::SUCCESS {
            return s;
        }
        let info = field!(buf(), Buf.info);
        self.m.write(info.addr(), &[1]).unwrap();
        let r = self.call(RawCall::new(Sysno::NtSetInformationFile, &[h.0, IOSB, info.addr(), 1, 13]));
        self.close(h);
        r
    }
}

#[test]
fn a_file_reopens_through_its_own_handle_and_keeps_the_sharing_rules() {
    let mut t = T::new("m11-reopen");
    let (s, h) = t.create(0, r"\??\C:\work\r.txt", RW, disp::FILE_CREATE, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.write(h, b"0123456789", None), NtStatus::SUCCESS);
    let share = 3;
    // A new open: its own position, the original's untouched.
    let (s, r) = t.reopen(h.0, acc::GENERIC_READ | acc::SYNCHRONIZE, share, SYNC | opt::FILE_NON_DIRECTORY_FILE);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_ne!(r, h);
    assert_eq!(t.read(r, 2, None), (NtStatus::SUCCESS, b"01".to_vec()));
    assert_eq!(t.write(r, b"x", None), NtStatus::ACCESS_DENIED, "a read-only reopen");
    t.close(r);
    // The original shares read and write only (run 48995863837: 32).
    let read = acc::GENERIC_READ | acc::SYNCHRONIZE;
    assert_eq!(t.reopen(h.0, read, 0, SYNC).0, NtStatus::SHARING_VIOLATION, "share none");
    assert_eq!(t.reopen(h.0, read, 1, SYNC).0, NtStatus::SHARING_VIOLATION, "share read only");
    let (s, r) = t.reopen(h.0, acc::SYNCHRONIZE, share, SYNC);
    assert_eq!(s, NtStatus::SUCCESS, "access 0");
    t.close(r);
    // Renamed by someone else: the name no longer leads to it (6).
    std::fs::rename(t._dirs.path("work/r.txt"), t._dirs.path("work/r2.txt")).unwrap();
    assert_eq!(t.reopen(h.0, read, share, SYNC).0, NtStatus::INVALID_HANDLE, "renamed");
    // Another file under its name is not it either.
    std::fs::write(t._dirs.path("work/r.txt"), b"other").unwrap();
    assert_eq!(t.reopen(h.0, read, share, SYNC).0, NtStatus::INVALID_HANDLE, "replaced");
    t.close(h);
}

#[test]
fn reopening_what_is_not_a_file_fails_as_windows_does() {
    let mut t = T::new("m11-reopen-bad");
    let read = acc::GENERIC_READ | acc::SYNCHRONIZE;
    // A directory (5 with or without backup semantics).
    let (s, d) = t.create(0, r"\??\C:\work", read, disp::FILE_OPEN, SYNC | opt::FILE_DIRECTORY_FILE);
    assert_eq!(s, NtStatus::SUCCESS);
    let non_dir = SYNC | opt::FILE_NON_DIRECTORY_FILE;
    assert_eq!(t.reopen(d.0, read, 3, non_dir).0, NtStatus::FILE_IS_A_DIRECTORY);
    assert_eq!(t.reopen(d.0, read, 3, non_dir | opt::FILE_OPEN_FOR_BACKUP_INTENT).0, NtStatus::FILE_IS_A_DIRECTORY);
    // No handle (161), a pseudo handle, another object type (6).
    assert_eq!(t.reopen(0, read, 3, non_dir).0, NtStatus::OBJECT_PATH_SYNTAX_BAD);
    assert_eq!(t.reopen(u64::MAX, read, 3, non_dir).0, NtStatus::OBJECT_TYPE_MISMATCH);
    let p = t.b.handles.insert(Object::Process, Access(0)).unwrap();
    assert_eq!(t.reopen(p.0, read, 3, non_dir).0, NtStatus::OBJECT_TYPE_MISMATCH);
    // Forged and stale handles.
    assert_eq!(t.reopen(0x1234, read, 3, non_dir).0, NtStatus::INVALID_HANDLE);
    let (_, f) = t.create(0, r"\??\C:\work\s.txt", RW, disp::FILE_CREATE, SYNC);
    t.close(f);
    assert_eq!(t.reopen(f.0, read, 3, non_dir).0, NtStatus::INVALID_HANDLE, "stale");
    // An anonymous pipe's read end: its one instance is taken (231).
    let (r, _w) = t.anon(super::m9_pipes::Create::default());
    assert_eq!(t.reopen(r.0, read, 3, non_dir).0, NtStatus::PIPE_NOT_AVAILABLE);
}

#[test]
fn symlinks_are_reparse_points_read_back_listed_followed_and_deleted() {
    let mut t = T::new("m11-symlink");
    let (s, h) = t.create(0, r"\??\C:\work\t.txt", RW, disp::FILE_CREATE, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    t.write(h, b"target", None);
    t.close(h);
    let (s, d) = t.create(0, r"\??\C:\work\tdir", RW, disp::FILE_CREATE, SYNC | opt::FILE_DIRECTORY_FILE);
    assert_eq!(s, NtStatus::SUCCESS);
    t.close(d);

    // Absolute file link: 0x420, followed by an ordinary open.
    let abs = symlink(r"\??\C:\work\t.txt", r"C:\work\t.txt", 0);
    assert_eq!(t.make_link(r"\??\C:\work\l1", false, &abs), NtStatus::SUCCESS);
    let text = std::fs::read_link(t._dirs.path("work/l1")).unwrap();
    assert!(text.to_string_lossy().starts_with("/./././"), "{text:?}");
    assert_eq!(t.path_attributes(r"\??\C:\work\l1"), (NtStatus::SUCCESS, attr::REPARSE_POINT | attr::ARCHIVE));
    let through = t.open(r"\??\C:\work\l1", acc::GENERIC_READ);
    assert_eq!(t.read(through, 6, None), (NtStatus::SUCCESS, b"target".to_vec()));
    t.close(through);
    // Read back through FILE_OPEN_REPARSE_POINT: the print name first.
    let (s, l) = t.create(0, r"\??\C:\work\l1", acc::SYNCHRONIZE, disp::FILE_OPEN, SYNC | opt::FILE_OPEN_REPARSE_POINT);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.reparse_ctl(l, fsctl::GET_REPARSE_POINT, &[], 1024), NtStatus::SUCCESS);
    assert_eq!(t.info() as usize, abs.len());
    assert_eq!(t.m.read_vec(OUTB, abs.len()).unwrap(), abs);
    assert_eq!(t.reparse_ctl(l, fsctl::GET_REPARSE_POINT, &[], 4), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(t.reparse_ctl(l, fsctl::GET_REPARSE_POINT, &[], 16), NtStatus::BUFFER_OVERFLOW);
    assert_eq!(t.info(), 16);
    // Its information classes are the link's.
    assert_eq!(t.query_file(l, 35, 8), NtStatus::SUCCESS, "FileAttributeTagInformation");
    assert_eq!(t.m.read_vec(BUF, 8).unwrap(), [0x20, 4, 0, 0, 0x0C, 0, 0, 0xA0]);
    t.close(l);
    // An ordinary file is not one.
    let plain = t.open(r"\??\C:\work\t.txt", acc::GENERIC_READ);
    assert_eq!(t.reparse_ctl(plain, fsctl::GET_REPARSE_POINT, &[], 1024), NtStatus::NOT_A_REPARSE_POINT);
    t.close(plain);

    // Relative directory link: 0x410, flags 1, the name kept as given.
    let rel = symlink("tdir", "tdir", rp::SYMLINK_FLAG_RELATIVE);
    assert_eq!(t.make_link(r"\??\C:\work\l3", true, &rel), NtStatus::SUCCESS);
    assert_eq!(t.path_attributes(r"\??\C:\work\l3"), (NtStatus::SUCCESS, attr::REPARSE_POINT | attr::DIRECTORY));
    // Listed as themselves, an ordinary host symlink as its target.
    std::os::unix::fs::symlink("t.txt", t._dirs.path("work/plain")).unwrap();
    let dir = std::fs::File::open(t._dirs.path("work")).unwrap();
    let list = Vfs::list(&dir).unwrap();
    let attrs = |n: &str| list.iter().find(|e| e.name == n).map(|e| crate::files::attributes(&e.meta, e.sparse));
    assert_eq!(attrs("l1"), Some(attr::REPARSE_POINT | attr::ARCHIVE));
    assert_eq!(attrs("l3"), Some(attr::REPARSE_POINT | attr::DIRECTORY));
    assert_eq!(attrs("plain"), Some(attr::ARCHIVE));
    assert!(list.iter().find(|e| e.name == "l1").unwrap().meta.is_empty(), "size 0");

    // A directory link to a file: opened through, not a directory (267).
    let file_as_dir = symlink("t.txt", "t.txt", rp::SYMLINK_FLAG_RELATIVE);
    assert_eq!(t.make_link(r"\??\C:\work\l4b", true, &file_as_dir), NtStatus::SUCCESS);
    let backup = SYNC | opt::FILE_OPEN_FOR_BACKUP_INTENT;
    let (s, _) = t.create(0, r"\??\C:\work\l4b", acc::GENERIC_READ, disp::FILE_OPEN, backup);
    assert_eq!(s, NtStatus::NOT_A_DIRECTORY);
    assert_eq!(t.delete_link(r"\??\C:\work\l4b", true), NtStatus::SUCCESS);

    // Existing names collide, whatever the open asks.
    let access = acc::DELETE | acc::FILE_WRITE_ATTRIBUTES | acc::SYNCHRONIZE;
    let opts = SYNC | opt::FILE_OPEN_REPARSE_POINT;
    assert_eq!(t.create(0, r"\??\C:\work\l1", access, disp::FILE_CREATE, opts).0, NtStatus::OBJECT_NAME_COLLISION);
    assert_eq!(t.create(0, r"\??\C:\work\l1", access, disp::FILE_CREATE, SYNC).0, NtStatus::OBJECT_NAME_COLLISION);

    // DeleteFile on a directory link is refused (5); the links go, their
    // targets stay.
    assert_eq!(t.delete_link(r"\??\C:\work\l3", false), NtStatus::FILE_IS_A_DIRECTORY);
    assert_eq!(t.delete_link(r"\??\C:\work\l1", false), NtStatus::SUCCESS);
    assert_eq!(t.delete_link(r"\??\C:\work\l3", true), NtStatus::SUCCESS);
    assert!(std::fs::symlink_metadata(t._dirs.path("work/l1")).is_err());
    assert!(std::fs::symlink_metadata(t._dirs.path("work/l3")).is_err());
    assert_eq!(std::fs::read(t._dirs.path("work/t.txt")).unwrap(), b"target");
    assert!(t._dirs.path("work/tdir").is_dir());
}

/// Only a link's own name says so: every link the host follows leads away,
/// a loop included, as does System32, which is kept elsewhere (D1282).
#[test]
fn a_name_that_leads_elsewhere_is_told_from_the_file_s_own() {
    let mut t = T::new("m11-own-name");
    let (s, d) = t.create(0, r"\??\C:\work\d", RW, disp::FILE_CREATE, SYNC | opt::FILE_DIRECTORY_FILE);
    assert_eq!(s, NtStatus::SUCCESS);
    t.close(d);
    let (s, h) = t.create(0, r"\??\C:\work\d\f", RW, disp::FILE_CREATE, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    t.close(h);
    let link = |to: &str, name: &str| std::os::unix::fs::symlink(to, t._dirs.path(name)).unwrap();
    link("..", "work/d/loop");
    link("f", "work/d/file");
    link("d", "work/away");
    assert_eq!(
        t.make_link(r"\??\C:\work\marked", true, &symlink("d", "d", rp::SYMLINK_FLAG_RELATIVE)),
        NtStatus::SUCCESS
    );
    let backup = SYNC | opt::FILE_OPEN_FOR_BACKUP_INTENT;
    let mut own = |name: &str, dir: &str, options: u32| {
        let d = t.attributes_handle(dir, backup);
        let h = t.attributes_handle(name, options);
        assert_eq!(t.reparse_ctl(h, fsctl::MINWINE_OWN_NAME, &d.0.to_le_bytes(), 3), NtStatus::BUFFER_TOO_SMALL);
        assert_eq!(t.reparse_ctl(h, fsctl::MINWINE_OWN_NAME, &d.0.to_le_bytes(), 4), NtStatus::SUCCESS, "{name}");
        assert_eq!(t.info(), 4);
        let v = t.m.read_u32(OUTB).unwrap();
        t.close(h);
        t.close(d);
        v
    };
    let (work, d) = (r"\??\C:\work", r"\??\C:\work\d");
    // A file reached through a link stands in what the link leads to.
    for (name, dir) in
        [(d, work), (r"\??\C:\work\D\F", d), (r"\??\C:\work\away\f", d), (r"\??\C:\work\d\f", r"\??\C:\work\away")]
    {
        assert_eq!(own(name, dir, backup), 1, "{name}");
    }
    for (name, dir) in [
        (r"\??\C:\work\d\loop", d),
        (r"\??\C:\work\d\file", d),
        (r"\??\C:\work\away", work),
        (r"\??\C:\work\marked", work),
        // Another directory, and a root, which stands in none.
        (r"\??\C:\work\d\f", work),
        (r"\??\C:\", r"\??\C:\"),
        (r"\??\C:\Windows\System32", r"\??\C:\Windows"),
    ] {
        assert_eq!(own(name, dir, backup), 0, "{name}");
    }
    assert_eq!(own(r"\??\C:\work\marked", work, backup | opt::FILE_OPEN_REPARSE_POINT), 1, "opened itself");
}

#[test]
fn a_directory_replaced_by_a_link_does_not_lend_it_its_files() {
    let mut t = T::new("m11-own-name-race");
    for (dir, file) in [("in", "f"), ("outside", "f")] {
        std::fs::create_dir(t._dirs.path(&format!("work/{dir}"))).unwrap();
        std::fs::write(t._dirs.path(&format!("work/{dir}/{file}")), dir).unwrap();
    }
    let backup = SYNC | opt::FILE_OPEN_FOR_BACKUP_INTENT;
    let dir = t.attributes_handle(r"\??\C:\work\in", backup);
    let first = t.attributes_handle(r"\??\C:\work\in\f", SYNC);
    std::fs::rename(t._dirs.path("work/in"), t._dirs.path("work/moved")).unwrap();
    std::os::unix::fs::symlink("outside", t._dirs.path("work/in")).unwrap();
    let second = t.attributes_handle(r"\??\C:\work\in\f", SYNC);
    for (h, own) in [(first, 1), (second, 0)] {
        assert_eq!(t.reparse_ctl(h, fsctl::MINWINE_OWN_NAME, &dir.0.to_le_bytes(), 4), NtStatus::SUCCESS);
        assert_eq!(t.m.read_u32(OUTB).unwrap(), own);
    }
}

#[test]
fn a_bad_question_about_a_name_gets_a_status() {
    let mut t = T::new("m11-own-name-bad");
    let backup = SYNC | opt::FILE_OPEN_FOR_BACKUP_INTENT;
    let (s, h) = t.create(0, r"\??\C:\work\f", RW, disp::FILE_CREATE, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    let dir = t.attributes_handle(r"\??\C:\work", backup);
    let stale = t.attributes_handle(r"\??\C:\work", backup);
    assert_eq!(t.call(RawCall::new(Sysno::NtCreateEvent, &[OUT, 0x1F_0003, 0, 0, 0])), NtStatus::SUCCESS);
    let event = Handle(t.m.read_u64(OUT).unwrap());
    let nul = t.attributes_handle(r"\??\NUL", SYNC);
    t.close(stale);
    let mut ask = |h: Handle, dir: Handle| t.reparse_ctl(h, fsctl::MINWINE_OWN_NAME, &dir.0.to_le_bytes(), 4);
    assert_eq!(ask(h, dir), NtStatus::SUCCESS);
    for (bad, status) in [
        (Handle(0x7FFC), NtStatus::INVALID_HANDLE),
        (stale, NtStatus::INVALID_HANDLE),
        (Handle::NULL, NtStatus::INVALID_HANDLE),
        (event, NtStatus::OBJECT_TYPE_MISMATCH),
    ] {
        assert_eq!(ask(bad, dir), status, "the file {bad:?}");
        assert_eq!(ask(h, bad), status, "the directory {bad:?}");
    }
    // Not a file, not a directory.
    assert_eq!(ask(nul, dir), NtStatus::NOT_IMPLEMENTED);
    assert_eq!(ask(h, h), NtStatus::NOT_A_DIRECTORY);
    assert_eq!(ask(h, nul), NtStatus::INVALID_DEVICE_REQUEST);
    // No directory, half a handle.
    for input in [&[][..], &dir.0.to_le_bytes()[..4]] {
        assert_eq!(t.reparse_ctl(h, fsctl::MINWINE_OWN_NAME, input, 4), NtStatus::INVALID_PARAMETER);
    }
    // A NULL output, one past the mapping, an input past it.
    t.m.write(IN, &dir.0.to_le_bytes()).unwrap();
    for (input, out) in [(IN, 0), (IN, 0x7000_0000), (0x7000_0000, OUTB)] {
        let code = u64::from(fsctl::MINWINE_OWN_NAME);
        let call = RawCall::new(Sysno::NtFsControlFile, &[h.0, 0, 0, 0, IOSB, code, input, 8, out, 4]);
        assert_eq!(t.call(call), NtStatus::ACCESS_VIOLATION, "{input:x} {out:x}");
    }
}

#[test]
fn a_name_that_may_not_reparse_stops_at_a_reparse_point() {
    let mut t = T::new("m11-dont-reparse");
    std::fs::create_dir(t._dirs.path("work/tdir")).unwrap();
    std::fs::write(t._dirs.path("work/tdir/f.txt"), b"f").unwrap();
    let dir = symlink("tdir", "tdir", rp::SYMLINK_FLAG_RELATIVE);
    assert_eq!(t.make_link(r"\??\C:\work\ld", true, &dir), NtStatus::SUCCESS);
    let file = symlink(r"tdir\f.txt", r"tdir\f.txt", rp::SYMLINK_FLAG_RELATIVE);
    assert_eq!(t.make_link(r"\??\C:\work\lf", false, &file), NtStatus::SUCCESS);
    std::os::unix::fs::symlink("tdir", t._dirs.path("work/plain")).unwrap();
    let mut open = |name: &str, disposition: u32, options: u32| {
        t.set_name(0, name);
        let at = field!(GuestPtr::<ObjectAttributes>::new(OA), ObjectAttributes.attributes);
        let flags = nt_types::file::OBJ_CASE_INSENSITIVE | nt_types::file::OBJ_DONT_REPARSE;
        t.m.write_pod(at, &flags).unwrap();
        let access = (acc::GENERIC_READ | acc::SYNCHRONIZE) as u64;
        t.call(RawCall::new(
            Sysno::NtCreateFile,
            &[OUT, access, OA, IOSB, 0, 0, 7, disposition as u64, (SYNC | options) as u64, 0, 0],
        ))
    };
    let met = NtStatus::REPARSE_POINT_ENCOUNTERED;
    assert_eq!(open(r"\??\C:\work\tdir\f.txt", disp::FILE_OPEN, 0), NtStatus::SUCCESS);
    assert_eq!(open(r"\??\C:\work\LD\f.txt", disp::FILE_OPEN, 0), met);
    assert_eq!(open(r"\??\C:\work\ld\new", disp::FILE_CREATE, 0), met);
    assert_eq!(open(r"\??\C:\work\lf", disp::FILE_OPEN, 0), met);
    assert_eq!(open(r"\??\C:\work\lf", disp::FILE_OPEN, opt::FILE_OPEN_REPARSE_POINT), NtStatus::SUCCESS);
    // A host symlink is no reparse point; a missing name is only that.
    assert_eq!(open(r"\??\C:\work\plain\f.txt", disp::FILE_OPEN, 0), NtStatus::SUCCESS);
    assert_eq!(open(r"\??\C:\work\none", disp::FILE_OPEN, 0), NtStatus::OBJECT_NAME_NOT_FOUND);
}

#[test]
fn bad_reparse_requests_get_the_windows_statuses() {
    let mut t = T::new("m11-symlink-bad");
    let rel = symlink("t.txt", "t.txt", rp::SYMLINK_FLAG_RELATIVE);
    // An empty target (4392), short or inconsistent buffers, reserved and
    // foreign tags.
    let empty = symlink("", "", 0);
    assert_eq!(t.make_link(r"\??\C:\work\e1", false, &empty), NtStatus::IO_REPARSE_DATA_INVALID);
    assert_eq!(t.make_link(r"\??\C:\work\e2", false, &rel[..6]), NtStatus::IO_REPARSE_DATA_INVALID);
    assert_eq!(t.make_link(r"\??\C:\work\e3", false, &rel[..rel.len() - 2]), NtStatus::IO_REPARSE_DATA_INVALID);
    let mut zero = rel.clone();
    zero[0..4].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(t.make_link(r"\??\C:\work\e4", false, &zero), NtStatus::IO_REPARSE_TAG_INVALID);
    let mut mount = rel.clone();
    mount[0..4].copy_from_slice(&0xA000_0003u32.to_le_bytes());
    assert_eq!(t.make_link(r"\??\C:\work\e5", false, &mount), NtStatus::NOT_A_DIRECTORY, "D1304");
    mount[0..4].copy_from_slice(&0x8000_0017u32.to_le_bytes());
    assert_eq!(t.make_link(r"\??\C:\work\e8", false, &mount), NtStatus::NOT_SUPPORTED);
    // The file stays an ordinary empty file after a refusal.
    assert_eq!(t.path_attributes(r"\??\C:\work\e1"), (NtStatus::SUCCESS, attr::ARCHIVE));
    // No write right.
    let (s, h) = t.create(0, r"\??\C:\work\e6", RW, disp::FILE_CREATE, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    t.close(h);
    let (_, h) = t.create(0, r"\??\C:\work\e6", acc::GENERIC_READ | acc::SYNCHRONIZE, disp::FILE_OPEN, SYNC);
    assert_eq!(t.reparse_ctl(h, fsctl::SET_REPARSE_POINT, &rel, 0), NtStatus::ACCESS_DENIED);
    t.close(h);
    // A file with data, a directory with entries.
    let (_, h) = t.create(0, r"\??\C:\work\e6", RW, disp::FILE_OPEN, SYNC);
    t.write(h, b"data", None);
    assert_eq!(t.reparse_ctl(h, fsctl::SET_REPARSE_POINT, &rel, 0), NtStatus::NOT_SUPPORTED);
    t.close(h);
    let (_, d) = t.create(0, r"\??\C:\work", RW, disp::FILE_OPEN, SYNC | opt::FILE_DIRECTORY_FILE);
    assert_eq!(t.reparse_ctl(d, fsctl::SET_REPARSE_POINT, &rel, 0), NtStatus::DIRECTORY_NOT_EMPTY);
    t.close(d);
    // An absolute target outside the drives (minwine's limit).
    let unc = symlink(r"\??\UNC\server\share", r"\\server\share", 0);
    assert_eq!(t.make_link(r"\??\C:\work\e7", false, &unc), NtStatus::NOT_SUPPORTED);
}
