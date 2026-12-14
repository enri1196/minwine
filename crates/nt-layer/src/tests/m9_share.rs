//! Share modes, delete pending and rename through the prefix's share
//! catalog (M9 Task 15 step 4; D292, D293, D294, D295). Two NT layers on
//! one private prefix stand for two processes: each joins the catalog with
//! its own liveness description, as separate processes do. Every call goes
//! through the real decoder and copy-out over mock memory.

use nt_types::file::{disposition_ex as dx, info_class as ic, share as sh};

use super::*;

const ALL: u32 = sh::READ | sh::WRITE | sh::DELETE;

/// A process on the private prefix `<base>`, whose drive C: is `<base>/c`:
/// the prefix's share catalog is the test's own.
fn process(base: &std::path::Path, dirs: Dirs) -> T {
    let drive_c = base.join("c");
    std::fs::create_dir_all(drive_c.join("work")).unwrap();
    std::fs::create_dir_all(base.join(".pipes")).unwrap();
    let vfs = Vfs::new(&Roots { drive_c: &drive_c, system32: Some(&base.join("system32")), work: None }).unwrap();
    assert!(vfs.set_pipe_root(&base.join(".pipes")));
    std::fs::create_dir_all(base.join(".sections")).unwrap();
    assert!(vfs.set_sections_dir(&base.join(".sections")));
    let (out, err) = (Capture::default(), Capture::default());
    let streams = Streams::new(Box::new(std::io::empty()), Box::new(out.clone()), Box::new(err.clone()));
    let b = NtLayer::new(streams, vfs, SYSTEM);
    let m = VecMemory::new();
    m.map(BUF, 0x1_0000).map(IOSB, 16).map(OUT, 16).map(OA, 0x100).map(NAME, 0x1000);
    T { b, m, out, err, _dirs: dirs }
}

/// Two processes on one fresh private prefix.
fn pair(name: &str) -> (T, T) {
    let dirs = Dirs::new(&format!("share-{name}"));
    let base = dirs.base.clone();
    // The second one's own directory is a scratch one inside: only the
    // first removes the prefix.
    let scratch = Dirs { base: base.join("scratch") };
    std::fs::create_dir_all(&scratch.base).unwrap();
    (process(&base, dirs), process(&base, scratch))
}

fn host(t: &T, rel: &str) -> std::path::PathBuf {
    t._dirs.base.join("c").join(rel)
}

/// `NtCreateFile` of `C:\<rel>` with this access, share, disposition and
/// options (synchronous).
fn open(t: &mut T, rel: &str, access: u32, share: u32, disposition: u32, options: u32) -> (NtStatus, Handle) {
    t.set_name(0, &format!(r"\??\C:\{}", rel.replace('/', r"\")));
    t.m.write_u64(OUT, 0).unwrap();
    let s = t.call(RawCall::new(
        Sysno::NtCreateFile,
        &[
            OUT,
            (access | acc::SYNCHRONIZE) as u64,
            OA,
            IOSB,
            0,
            0x80,
            share as u64,
            disposition as u64,
            (options | SYNC) as u64,
            0,
            0,
        ],
    ));
    (s, Handle(t.m.read_u64(OUT).unwrap()))
}

fn held(t: &mut T, rel: &str, access: u32, share: u32) -> Handle {
    let (s, h) = open(t, rel, access, share, disp::FILE_OPEN, 0);
    assert_eq!(s, NtStatus::SUCCESS, "{rel}");
    h
}

fn set(t: &mut T, h: Handle, class: u32, data: &[u8]) -> NtStatus {
    t.m.write(BUF + 0x4000, data).unwrap();
    t.call(RawCall::new(Sysno::NtSetInformationFile, &[h.0, IOSB, BUF + 0x4000, data.len() as u64, class as u64]))
}

fn disposition(t: &mut T, h: Handle, flags: u32) -> NtStatus {
    set(t, h, ic::FILE_DISPOSITION_INFORMATION_EX, &flags.to_le_bytes())
}

/// `FileRenameInformationEx` to `C:\<rel>` with `flags`.
fn rename(t: &mut T, h: Handle, rel: &str, flags: u32) -> NtStatus {
    let units: Vec<u8> =
        format!(r"\??\C:\{}", rel.replace('/', r"\")).encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut d = vec![0u8; 20];
    d[0..4].copy_from_slice(&flags.to_le_bytes());
    d[16..20].copy_from_slice(&(units.len() as u32).to_le_bytes());
    d.extend(units);
    set(t, h, ic::FILE_RENAME_INFORMATION_EX, &d)
}

fn query_attributes(t: &mut T, rel: &str) -> NtStatus {
    t.set_name(0, &format!(r"\??\C:\{}", rel.replace('/', r"\")));
    t.call(RawCall::new(Sysno::NtQueryAttributesFile, &[OA, BUF]))
}

fn delete(t: &mut T, rel: &str) -> NtStatus {
    t.set_name(0, &format!(r"\??\C:\{}", rel.replace('/', r"\")));
    t.call(RawCall::new(Sysno::NtDeleteFile, &[OA]))
}

/// `FileStandardInformation.DeletePending` of `h`.
fn delete_pending(t: &mut T, h: Handle) -> bool {
    assert_eq!(t.query_file(h, ic::FILE_STANDARD_INFORMATION, 24), NtStatus::SUCCESS);
    t.m.read_vec(BUF + 20, 1).unwrap()[0] != 0
}

fn records(t: &mut T) -> (usize, usize) {
    t.b.share_census().unwrap()
}

#[test]
fn share_modes_hold_between_processes_as_within_one() {
    let (mut a, mut b) = pair("modes");
    std::fs::write(host(&a, "work/f"), b"data").unwrap();
    let w = held(&mut a, "work/f", RW, sh::READ);
    // D292 rule 1, the other process and the same one alike.
    for t in [&mut b, &mut a] {
        let (s, h) = open(t, "work/f", acc::GENERIC_READ, ALL, disp::FILE_OPEN, 0);
        assert_eq!(s, NtStatus::SUCCESS, "reading shares with a holder that shares read");
        t.close(h);
        assert_eq!(
            open(t, "work/f", acc::GENERIC_WRITE, ALL, disp::FILE_OPEN, 0).0,
            NtStatus::SHARING_VIOLATION,
            "the holder does not share write"
        );
        assert_eq!(
            open(t, "work/f", acc::GENERIC_READ, sh::READ, disp::FILE_OPEN, 0).0,
            NtStatus::SHARING_VIOLATION,
            "the new open does not share the holder's write"
        );
        assert_eq!(
            open(t, "work/f", acc::DELETE, ALL, disp::FILE_OPEN, 0).0,
            NtStatus::SHARING_VIOLATION,
            "delete needs FILE_SHARE_DELETE"
        );
        // Rule 2: attribute-only opens take no part.
        let (s, h) = open(t, "work/f", acc::FILE_READ_ATTRIBUTES, 0, disp::FILE_OPEN, 0);
        assert_eq!(s, NtStatus::SUCCESS);
        t.close(h);
    }
    // Rollback: a refused overwrite leaves the contents.
    assert_eq!(open(&mut b, "work/f", acc::GENERIC_WRITE, ALL, disp::FILE_OVERWRITE, 0).0, NtStatus::SHARING_VIOLATION);
    assert_eq!(std::fs::read(host(&a, "work/f")).unwrap(), b"data");
    assert_eq!(records(&mut b), (0, 1), "a refused open leaves no record");
    // Rule 3: a narrowed duplicate keeps the original open's access.
    let (s, dup) = {
        let c = RawCall::new(
            Sysno::NtDuplicateObject,
            &[Handle::CURRENT_PROCESS.0, w.0, Handle::CURRENT_PROCESS.0, OUT, acc::FILE_READ_ATTRIBUTES as u64, 0, 0],
        );
        let s = a.call(c);
        (s, Handle(a.m.read_u64(OUT).unwrap()))
    };
    assert_eq!(s, NtStatus::SUCCESS);
    a.close(w);
    assert_eq!(open(&mut b, "work/f", acc::GENERIC_WRITE, ALL, disp::FILE_OPEN, 0).0, NtStatus::SHARING_VIOLATION);
    // Close: the last handle takes the record.
    a.close(dup);
    let (s, h) = open(&mut b, "work/f", acc::GENERIC_WRITE, 0, disp::FILE_OVERWRITE, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(records(&mut a), (0, 1));
    b.close(h);
    assert_eq!(records(&mut a), (0, 0));
}

#[test]
fn aliases_are_one_file() {
    let (mut a, mut b) = pair("alias");
    std::fs::write(host(&a, "work/f"), b"x").unwrap();
    std::fs::hard_link(host(&a, "work/f"), host(&a, "work/hard")).unwrap();
    std::os::unix::fs::symlink(host(&a, "work/f"), host(&a, "work/soft")).unwrap();
    let h = held(&mut a, "work/f", RW, 0);
    for alias in ["work/hard", "work/soft"] {
        assert_eq!(open(&mut b, alias, acc::GENERIC_READ, ALL, disp::FILE_OPEN, 0).0, NtStatus::SHARING_VIOLATION);
    }
    let z = format!(r"\??\Z:{}", host(&a, "work/f").to_str().unwrap().replace('/', r"\"));
    b.set_name(0, &z);
    let s = b.call(RawCall::new(
        Sysno::NtCreateFile,
        &[OUT, (RW) as u64, OA, IOSB, 0, 0x80, ALL as u64, disp::FILE_OPEN as u64, SYNC as u64, 0, 0],
    ));
    assert_eq!(s, NtStatus::SHARING_VIOLATION, "through Z:");
    a.close(h);
}

#[test]
fn delete_on_close_waits_for_the_last_open_in_any_process() {
    let (mut a, mut b) = pair("doc");
    let (s, d) = open(&mut a, "work/tmp", RW | acc::DELETE, ALL, disp::FILE_CREATE, opt::FILE_DELETE_ON_CLOSE);
    assert_eq!(s, NtStatus::SUCCESS);
    // Rule 6: it needs the others' FILE_SHARE_DELETE, both ways.
    assert_eq!(
        open(&mut b, "work/tmp", acc::GENERIC_READ, sh::READ | sh::WRITE, disp::FILE_OPEN, 0).0,
        NtStatus::SHARING_VIOLATION
    );
    let r = held(&mut b, "work/tmp", acc::GENERIC_READ, ALL);
    assert!(!delete_pending(&mut b, r), "nothing is pending while it is open");
    a.close(d);
    // Pending until b closes: new opens and name lookups fail (rule 5).
    assert!(host(&a, "work/tmp").exists());
    assert!(delete_pending(&mut b, r));
    assert_eq!(open(&mut a, "work/tmp", acc::GENERIC_READ, ALL, disp::FILE_OPEN, 0).0, NtStatus::DELETE_PENDING);
    assert_eq!(
        open(&mut b, "work/tmp", acc::FILE_READ_ATTRIBUTES, ALL, disp::FILE_OPEN_IF, 0).0,
        NtStatus::DELETE_PENDING
    );
    assert_eq!(open(&mut a, "work/tmp", RW, ALL, disp::FILE_CREATE, 0).0, NtStatus::DELETE_PENDING, "CREATE_NEW too");
    assert_eq!(query_attributes(&mut a, "work/tmp"), NtStatus::DELETE_PENDING);
    assert_eq!(b.read(r, 1, Some(0)).0, NtStatus::END_OF_FILE, "an open handle keeps working");
    b.close(r);
    assert!(!host(&a, "work/tmp").exists(), "the last close deletes");
    assert_eq!(query_attributes(&mut a, "work/tmp"), NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(open(&mut a, "work/tmp", RW, 0, disp::FILE_CREATE, 0).0, NtStatus::SUCCESS, "the name is free");
    // A file that cannot be deleted is refused before anything is recorded.
    std::fs::create_dir_all(host(&a, "work/dir/x")).unwrap();
    assert_eq!(
        open(
            &mut b,
            "work/dir",
            acc::DELETE,
            ALL,
            disp::FILE_OPEN,
            opt::FILE_DELETE_ON_CLOSE | opt::FILE_DIRECTORY_FILE
        )
        .0,
        NtStatus::DIRECTORY_NOT_EMPTY
    );
    // Without DELETE access it is an invalid parameter (unchanged).
    assert_eq!(
        open(&mut b, "work/tmp2", RW, ALL, disp::FILE_CREATE, opt::FILE_DELETE_ON_CLOSE).0,
        NtStatus::INVALID_PARAMETER
    );
    assert_eq!(records(&mut b).0, 0);
}

#[test]
fn the_classic_disposition_is_the_files() {
    let (mut a, mut b) = pair("disp");
    std::fs::write(host(&a, "work/f"), b"x").unwrap();
    let ha = held(&mut a, "work/f", acc::DELETE | acc::GENERIC_READ, ALL);
    let hb = held(&mut b, "work/f", acc::DELETE, ALL);
    // Wrong access, bad and stale handles, the wrong object type.
    let ro = held(&mut a, "work/f", acc::GENERIC_READ, ALL);
    assert_eq!(disposition(&mut a, ro, dx::DELETE), NtStatus::ACCESS_DENIED);
    a.close(ro);
    assert_eq!(disposition(&mut a, ro, dx::DELETE), NtStatus::INVALID_HANDLE, "stale");
    assert_eq!(disposition(&mut a, Handle(0x7770), dx::DELETE), NtStatus::INVALID_HANDLE);
    let ev = {
        let s = a.call(RawCall::new(Sysno::NtCreateEvent, &[OUT, 0x1F_0003, 0, 0, 0]));
        assert_eq!(s, NtStatus::SUCCESS);
        Handle(a.m.read_u64(OUT).unwrap())
    };
    assert_eq!(disposition(&mut a, ev, dx::DELETE), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(set(&mut a, ha, ic::FILE_DISPOSITION_INFORMATION_EX, &[1, 0]), NtStatus::INFO_LENGTH_MISMATCH);
    // Rule 7: set, pending at once; any open with DELETE resets it.
    assert_eq!(disposition(&mut a, ha, dx::DELETE), NtStatus::SUCCESS);
    assert_eq!(open(&mut b, "work/f", acc::GENERIC_READ, ALL, disp::FILE_OPEN, 0).0, NtStatus::DELETE_PENDING);
    assert!(delete_pending(&mut b, hb));
    assert_eq!(disposition(&mut b, hb, 0), NtStatus::SUCCESS, "reset from the other process");
    let h = held(&mut b, "work/f", acc::GENERIC_READ, ALL);
    b.close(h);
    // Set again; the setter's close leaves it pending.
    assert_eq!(set(&mut a, ha, ic::FILE_DISPOSITION_INFORMATION, &[1]), NtStatus::SUCCESS);
    a.close(ha);
    assert!(host(&a, "work/f").exists());
    assert_eq!(open(&mut a, "work/f", acc::GENERIC_READ, ALL, disp::FILE_OPEN, 0).0, NtStatus::DELETE_PENDING);
    b.close(hb);
    assert!(!host(&a, "work/f").exists(), "gone with the last open");
    // NtDeleteFile (rule 10): refused by a holder without FILE_SHARE_DELETE,
    // pending with one.
    std::fs::write(host(&a, "work/g"), b"x").unwrap();
    let h = held(&mut b, "work/g", acc::GENERIC_READ, sh::READ | sh::WRITE);
    assert_eq!(delete(&mut a, "work/g"), NtStatus::SHARING_VIOLATION);
    b.close(h);
    let h = held(&mut b, "work/g", acc::GENERIC_READ, ALL);
    assert_eq!(delete(&mut a, "work/g"), NtStatus::SUCCESS);
    assert_eq!(query_attributes(&mut a, "work/g"), NtStatus::DELETE_PENDING);
    assert_eq!(delete(&mut a, "work/g"), NtStatus::DELETE_PENDING);
    b.close(h);
    assert!(!host(&a, "work/g").exists());
    assert_eq!(records(&mut a), (0, 0));
}

#[test]
fn a_posix_delete_frees_the_name_at_the_setters_close() {
    let (mut a, mut b) = pair("posix");
    std::fs::write(host(&a, "work/f"), b"data").unwrap();
    let ha = held(&mut a, "work/f", acc::DELETE, ALL);
    let hb = held(&mut b, "work/f", acc::GENERIC_READ, ALL);
    assert_eq!(disposition(&mut a, ha, dx::DELETE | dx::POSIX_SEMANTICS), NtStatus::SUCCESS);
    // Rule 8: pending from the call, CREATE_NEW included.
    assert_eq!(open(&mut b, "work/f", RW, ALL, disp::FILE_CREATE, 0).0, NtStatus::DELETE_PENDING);
    a.close(ha);
    assert!(!host(&a, "work/f").exists(), "the name went with the setter");
    assert_eq!(b.read(hb, 4, Some(0)), (NtStatus::SUCCESS, b"data".to_vec()), "the other open keeps the file");
    let (s, n) = open(&mut b, "work/f", RW, ALL, disp::FILE_CREATE, 0);
    assert_eq!(s, NtStatus::SUCCESS, "the name is free while the old file is open");
    b.close(n);
    b.close(hb);
    assert_eq!(records(&mut a), (0, 0));
}

#[test]
fn a_rename_does_not_replace_a_file_another_process_holds() {
    let (mut a, mut b) = pair("rename");
    std::fs::write(host(&a, "work/src"), b"src").unwrap();
    std::fs::write(host(&a, "work/dst"), b"dst").unwrap();
    let t = held(&mut b, "work/dst", acc::FILE_READ_ATTRIBUTES, 0);
    let s = held(&mut a, "work/src", acc::DELETE, ALL);
    // Rule 12: even an attribute-only open.
    assert_eq!(rename(&mut a, s, "work/dst", 1), NtStatus::ACCESS_DENIED);
    assert_eq!(std::fs::read(host(&a, "work/dst")).unwrap(), b"dst", "nothing replaced");
    // Rule 13: a POSIX rename replaces it; the holder keeps its file.
    assert_eq!(rename(&mut a, s, "work/dst", 3), NtStatus::SUCCESS);
    assert_eq!(std::fs::read(host(&a, "work/dst")).unwrap(), b"src");
    b.close(t);
    // Rule 11: the source needs the holders' FILE_SHARE_DELETE (at its open).
    std::fs::write(host(&a, "work/other"), b"o").unwrap();
    let r = held(&mut b, "work/other", acc::GENERIC_READ, sh::READ | sh::WRITE);
    assert_eq!(open(&mut a, "work/other", acc::DELETE, ALL, disp::FILE_OPEN, 0).0, NtStatus::SHARING_VIOLATION);
    b.close(r);
    // Renaming over itself (a hard link) is not refused by its own record.
    std::fs::hard_link(host(&a, "work/dst"), host(&a, "work/dst2")).unwrap();
    assert_eq!(rename(&mut a, s, "work/dst2", 1), NtStatus::SUCCESS);
    // A pending delete's recorded name follows a rename (D295).
    assert_eq!(disposition(&mut a, s, dx::DELETE), NtStatus::SUCCESS);
    assert_eq!(disposition(&mut a, s, 0), NtStatus::SUCCESS);
    assert_eq!(rename(&mut a, s, "work/moved", 0), NtStatus::SUCCESS);
    assert_eq!(disposition(&mut a, s, dx::DELETE), NtStatus::SUCCESS);
    a.close(s);
    assert!(!host(&a, "work/moved").exists());
    // Malicious: a huge name length, no DELETE access.
    let h = held(&mut a, "work/other", acc::GENERIC_READ, ALL);
    let mut d = vec![0u8; 24];
    d[16..20].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
    assert_eq!(set(&mut a, h, ic::FILE_RENAME_INFORMATION_EX, &d), NtStatus::ACCESS_DENIED, "no DELETE first");
    a.close(h);
    let h = held(&mut a, "work/other", acc::DELETE, ALL);
    assert_eq!(set(&mut a, h, ic::FILE_RENAME_INFORMATION_EX, &d), NtStatus::INVALID_PARAMETER, "huge length");
    a.close(h);
    assert_eq!(records(&mut a), (0, 0));
}

#[test]
fn process_exit_closes_every_record() {
    let (mut a, mut b) = pair("exit");
    let (s, _d) = open(&mut b, "work/tmp", RW | acc::DELETE, ALL, disp::FILE_CREATE, opt::FILE_DELETE_ON_CLOSE);
    assert_eq!(s, NtStatus::SUCCESS);
    std::fs::write(host(&a, "work/f"), b"x").unwrap();
    let _h = held(&mut b, "work/f", RW, 0);
    assert_eq!(open(&mut a, "work/f", acc::GENERIC_READ, ALL, disp::FILE_OPEN, 0).0, NtStatus::SHARING_VIOLATION);
    let r = b.b.handle(&CTX, NtRequest::TerminateProcess { process: Handle::CURRENT_PROCESS, exit_status: 0 });
    assert_eq!(r, NtReply::ExitProcess { exit_status: 0 });
    // Its handles closed at exit (D295): the delete-on-close file is gone,
    // the held file is free.
    assert!(!host(&a, "work/tmp").exists());
    let h = held(&mut a, "work/f", RW, 0);
    a.close(h);
    assert_eq!(records(&mut a), (0, 0));
}

#[test]
fn an_unusable_catalog_fails_every_open_of_the_drives() {
    let dirs = Dirs::new("share-unusable");
    let base = dirs.base.clone();
    // A directory where the catalog file goes: it cannot be made.
    std::fs::create_dir_all(base.join("share-catalog")).unwrap();
    let mut t = process(&base, dirs);
    std::fs::write(host(&t, "work/f"), b"x").unwrap();
    assert_eq!(open(&mut t, "work/f", acc::GENERIC_READ, ALL, disp::FILE_OPEN, 0).0, NtStatus::DEVICE_NOT_READY);
    assert_eq!(open(&mut t, "work/new", RW, ALL, disp::FILE_CREATE, 0).0, NtStatus::DEVICE_NOT_READY);
    assert!(!host(&t, "work/new").exists(), "refused before the host open");
    assert_eq!(delete(&mut t, "work/f"), NtStatus::DEVICE_NOT_READY);
    assert!(host(&t, "work/f").exists());
    // Not files of the prefix: unaffected (D294 point 4).
    t.set_name(0, r"\??\NUL");
    let s = t.call(RawCall::new(
        Sysno::NtCreateFile,
        &[OUT, RW as u64, OA, IOSB, 0, 0, ALL as u64, disp::FILE_OPEN as u64, SYNC as u64, 0, 0],
    ));
    assert_eq!(s, NtStatus::SUCCESS, "the null device");
    assert_eq!(query_attributes(&mut t, "work/f"), NtStatus::SUCCESS, "a path query has nothing to check");
    // A catalog of another layout is unusable too.
    std::fs::remove_dir(t._dirs.base.join("share-catalog")).unwrap();
    let mut other = b"MWSHARE1".to_vec();
    other.extend(2u32.to_le_bytes());
    other.resize(4096, 0);
    std::fs::write(t._dirs.base.join("share-catalog"), &other).unwrap();
    assert_eq!(open(&mut t, "work/f", acc::GENERIC_READ, ALL, disp::FILE_OPEN, 0).0, NtStatus::DEVICE_NOT_READY);
    // A usable one again: the next open joins it.
    std::fs::remove_file(t._dirs.base.join("share-catalog")).unwrap();
    let (s, h) = open(&mut t, "work/f", acc::GENERIC_READ, ALL, disp::FILE_OPEN, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    t.close(h);
    assert_eq!(std::fs::metadata(t._dirs.base.join("share-catalog")).unwrap().len(), crate::share::LEN as u64);
}

#[test]
fn pending_delete_names_are_bounded() {
    let (mut a, _b) = pair("names");
    // A host path longer than a name slot holds (D294 point 1, D295).
    let mut rel = String::from("work");
    while host(&a, &rel).to_str().unwrap().len() < 1100 {
        rel.push_str(&format!("/{}", "d".repeat(200)));
    }
    std::fs::create_dir_all(host(&a, &rel)).unwrap();
    let win = rel.replace('/', r"\");
    let long = format!(r"{win}\f");
    let (s, _) = open(&mut a, &long, RW | acc::DELETE, ALL, disp::FILE_CREATE, opt::FILE_DELETE_ON_CLOSE);
    assert_eq!(s, NtStatus::INSUFFICIENT_RESOURCES);
    let h = held(&mut a, &long, acc::DELETE, ALL);
    assert_eq!(disposition(&mut a, h, dx::DELETE), NtStatus::INSUFFICIENT_RESOURCES);
    a.close(h);
    assert!(host(&a, &format!("{rel}/f")).exists(), "nothing pending, nothing deleted");
    // Every name slot taken: the next delete-on-close open fails.
    let mut held_files = Vec::new();
    for i in 0..crate::share::NAMES {
        let (s, h) =
            open(&mut a, &format!("work/n{i}"), RW | acc::DELETE, ALL, disp::FILE_CREATE, opt::FILE_DELETE_ON_CLOSE);
        assert_eq!(s, NtStatus::SUCCESS, "slot {i}");
        held_files.push(h);
    }
    let (s, _) = open(&mut a, "work/one-more", RW | acc::DELETE, ALL, disp::FILE_CREATE, opt::FILE_DELETE_ON_CLOSE);
    assert_eq!(s, NtStatus::INSUFFICIENT_RESOURCES, "a full table fails the open (D294 point 3)");
    for h in held_files {
        a.close(h);
    }
    assert!(!host(&a, "work/n0").exists());
    assert_eq!(records(&mut a), (0, 0));
}

/// `NtQueryAttributesFile`'s host lookup runs without the NT-layer lock; the
/// delete-pending check follows under the lock again (D292, D295), so a
/// delete marked between the two is seen. A missing name ends at the lookup.
#[test]
fn a_path_query_checks_delete_pending_after_its_host_lookup() {
    let (mut a, _b) = pair("stat-split");
    std::fs::write(host(&a, "work/f"), b"x").unwrap();
    let lookup = |t: &mut T, rel: &str| {
        t.set_name(0, &format!(r"\??\C:\{}", rel.replace('/', r"\")));
        let call = RawCall::new(Sysno::NtQueryAttributesFile, &[OA, BUF]);
        let req = nt_abi::decode(&call, &t.m, &Limits::default()).unwrap();
        match t.b.dispatch(&CTX, req) {
            Handled::Block(op @ Blocking::Stat(_)) => op.run(),
            other => panic!("{other:?}"),
        }
    };
    match lookup(&mut a, "work/absent") {
        Unblocked::Reply(r) => assert_eq!(r, NtReply::Status(NtStatus::OBJECT_NAME_NOT_FOUND)),
        other => panic!("{other:?}"),
    }
    // Found by the lookup, then marked for delete before the check.
    let Unblocked::Finish(f) = lookup(&mut a, "work/f") else { panic!("no finish") };
    let h = held(&mut a, "work/f", acc::DELETE, ALL);
    assert_eq!(disposition(&mut a, h, dx::DELETE), NtStatus::SUCCESS);
    assert_eq!(a.b.finish(&CTX, f), NtReply::Status(NtStatus::DELETE_PENDING));
    // Reset: the check passes and the attributes go to the buffer.
    assert_eq!(disposition(&mut a, h, 0), NtStatus::SUCCESS);
    let Unblocked::Finish(f) = lookup(&mut a, "work/f") else { panic!("no finish") };
    assert!(matches!(a.b.finish(&CTX, f), NtReply::Out { status: NtStatus::SUCCESS, .. }));
    // Marked and closed: the name is gone before the lookup.
    assert_eq!(disposition(&mut a, h, dx::DELETE), NtStatus::SUCCESS);
    a.close(h);
    assert_eq!(query_attributes(&mut a, "work/f"), NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(records(&mut a), (0, 0));
}

/// D872: a delete event of the process between a path query's host lookup
/// and its catalog check makes the check look the name up again, under the
/// lock; without one the query ends as before.
#[test]
fn a_delete_event_during_a_path_query_repeats_its_lookup() {
    let (mut a, _b) = pair("stat-again");
    let lookup = |t: &mut T, rel: &str| {
        t.set_name(0, &format!(r"\??\C:\{}", rel.replace('/', r"\")));
        let call = RawCall::new(Sysno::NtQueryAttributesFile, &[OA, BUF]);
        let req = nt_abi::decode(&call, &t.m, &Limits::default()).unwrap();
        match t.b.dispatch(&CTX, req) {
            Handled::Block(op @ Blocking::Stat(_)) => match op.run() {
                Unblocked::Finish(f) => f,
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    };
    let success = |r: NtReply| matches!(r, NtReply::Out { status: NtStatus::SUCCESS, .. });

    // Looked up before the process had a catalog; marked and closed
    // before the check: the name is gone, not found.
    std::fs::write(host(&a, "work/f"), b"x").unwrap();
    let f = lookup(&mut a, "work/f");
    let h = held(&mut a, "work/f", acc::DELETE, ALL);
    assert_eq!(disposition(&mut a, h, dx::DELETE), NtStatus::SUCCESS);
    a.close(h);
    assert_eq!(a.b.finish(&CTX, f), NtReply::Status(NtStatus::OBJECT_NAME_NOT_FOUND));
    assert!(!host(&a, "work/f").exists());

    // Marked before the lookup, closed between the lookup and the check.
    std::fs::write(host(&a, "work/f"), b"x").unwrap();
    let h = held(&mut a, "work/f", acc::DELETE, ALL);
    assert_eq!(disposition(&mut a, h, dx::DELETE), NtStatus::SUCCESS);
    let f = lookup(&mut a, "work/f");
    a.close(h);
    assert_eq!(a.b.finish(&CTX, f), NtReply::Status(NtStatus::OBJECT_NAME_NOT_FOUND));

    // Marked between the lookup and the check: still there, pending.
    std::fs::write(host(&a, "work/f"), b"x").unwrap();
    let h = held(&mut a, "work/f", acc::DELETE, ALL);
    let f = lookup(&mut a, "work/f");
    assert_eq!(disposition(&mut a, h, dx::DELETE), NtStatus::SUCCESS);
    assert_eq!(a.b.finish(&CTX, f), NtReply::Status(NtStatus::DELETE_PENDING));
    assert_eq!(disposition(&mut a, h, 0), NtStatus::SUCCESS);

    // Renamed and then marked between the lookup and the check: the old
    // name is not found, not pending.
    let f = lookup(&mut a, "work/f");
    assert_eq!(rename(&mut a, h, "work/g", 0), NtStatus::SUCCESS);
    assert_eq!(disposition(&mut a, h, dx::DELETE), NtStatus::SUCCESS);
    assert_eq!(a.b.finish(&CTX, f), NtReply::Status(NtStatus::OBJECT_NAME_NOT_FOUND));
    assert_eq!(query_attributes(&mut a, "work/g"), NtStatus::DELETE_PENDING);
    assert_eq!(disposition(&mut a, h, 0), NtStatus::SUCCESS);

    // A rename alone is no delete event: the answer is the lookup's, which
    // was right when it was made.
    let f = lookup(&mut a, "work/g");
    assert_eq!(rename(&mut a, h, "work/f", 0), NtStatus::SUCCESS);
    assert!(success(a.b.finish(&CTX, f)));
    a.close(h);

    // No delete event: the lookup's own result, not looked up again (the
    // host name removed behind the catalog's back is not seen).
    let f = lookup(&mut a, "work/f");
    std::fs::remove_file(host(&a, "work/f")).unwrap();
    assert!(success(a.b.finish(&CTX, f)));
    assert_eq!(records(&mut a), (0, 0));
}

/// `FileLinkInformation` to the NT path `path` (`ReplaceIfExists` as the
/// union's low byte).
fn link_nt(t: &mut T, h: Handle, path: &str, replace: bool) -> NtStatus {
    let units: Vec<u8> = path.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut d = vec![0u8; 20];
    d[0] = replace as u8;
    d[16..20].copy_from_slice(&(units.len() as u32).to_le_bytes());
    d.extend(units);
    set(t, h, ic::FILE_LINK_INFORMATION, &d)
}

fn link(t: &mut T, h: Handle, rel: &str, replace: bool) -> NtStatus {
    link_nt(t, h, &format!(r"\??\C:\{}", rel.replace('/', r"\")), replace)
}

/// D839: a hard link is a further name of one host file.
#[test]
fn a_link_is_a_further_name_and_replaces_only_when_asked() {
    use std::os::unix::fs::MetadataExt;
    let (mut a, mut b) = pair("link");
    std::fs::write(host(&a, "work/src"), b"src").unwrap();
    std::fs::write(host(&a, "work/taken"), b"taken").unwrap();
    std::fs::create_dir(host(&a, "work/dir")).unwrap();
    // No right on the file is needed for a further name.
    let s = held(&mut a, "work/src", acc::FILE_READ_ATTRIBUTES, ALL);
    assert_eq!(link(&mut a, s, "work/new", false), NtStatus::SUCCESS);
    assert_eq!(
        std::fs::metadata(host(&a, "work/new")).unwrap().ino(),
        std::fs::metadata(host(&a, "work/src")).unwrap().ino()
    );
    assert_eq!(std::fs::metadata(host(&a, "work/src")).unwrap().nlink(), 2);
    // A name with no separator stays in the file's directory.
    assert_eq!(link_nt(&mut a, s, "near", false), NtStatus::SUCCESS);
    assert_eq!(std::fs::read(host(&a, "work/near")).unwrap(), b"src");
    // An existing name: a collision, case-insensitively too, unless replaced.
    assert_eq!(link(&mut a, s, "work/taken", false), NtStatus::OBJECT_NAME_COLLISION);
    assert_eq!(link(&mut a, s, "work/TAKEN", false), NtStatus::OBJECT_NAME_COLLISION);
    assert_eq!(std::fs::read(host(&a, "work/taken")).unwrap(), b"taken");
    // Rule 12: a target another process holds is not replaced.
    let t = held(&mut b, "work/taken", acc::FILE_READ_ATTRIBUTES, ALL);
    assert_eq!(link(&mut a, s, "work/taken", true), NtStatus::ACCESS_DENIED);
    b.close(t);
    assert_eq!(link(&mut a, s, "work/TAKEN", true), NtStatus::SUCCESS);
    assert_eq!(std::fs::read(host(&a, "work/taken")).unwrap(), b"src", "the existing spelling is replaced");
    assert!(!host(&a, "work/TAKEN").exists());
    // Its own name again, replaced: nothing changes.
    assert_eq!(link(&mut a, s, "work/src", true), NtStatus::SUCCESS);
    assert_eq!(std::fs::metadata(host(&a, "work/src")).unwrap().nlink(), 4);
    // A directory target is not replaced; a missing directory is a path.
    assert_eq!(link(&mut a, s, "work/dir", false), NtStatus::OBJECT_NAME_COLLISION);
    assert_eq!(link(&mut a, s, "work/dir", true), NtStatus::ACCESS_DENIED);
    assert!(host(&a, "work/dir").is_dir());
    assert_eq!(link(&mut a, s, "work/missing/x", false), NtStatus::OBJECT_PATH_NOT_FOUND);
    // Another drive (a short name: the test's information limit).
    assert_eq!(link_nt(&mut a, s, r"\??\Z:\tmp\x", false), NtStatus::NOT_SAME_DEVICE);
    // Bad arguments: an odd, empty or huge name length; a short buffer.
    let mut d = vec![0u8; 20];
    d[16..20].copy_from_slice(&3u32.to_le_bytes());
    d.extend([b'a', 0, b'b', 0]);
    assert_eq!(set(&mut a, s, ic::FILE_LINK_INFORMATION, &d), NtStatus::INVALID_PARAMETER, "odd length");
    d[16..20].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(set(&mut a, s, ic::FILE_LINK_INFORMATION, &d), NtStatus::INVALID_PARAMETER, "empty name");
    d[16..20].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
    assert_eq!(set(&mut a, s, ic::FILE_LINK_INFORMATION, &d), NtStatus::INVALID_PARAMETER, "huge length");
    assert_eq!(set(&mut a, s, ic::FILE_LINK_INFORMATION, &[0u8; 8]), NtStatus::INFO_LENGTH_MISMATCH);
    a.close(s);
    // A directory has no hard links.
    let dh = held(&mut a, "work/dir", acc::FILE_READ_ATTRIBUTES, ALL);
    assert_eq!(link(&mut a, dh, "work/dir2", false), NtStatus::FILE_IS_A_DIRECTORY);
    a.close(dh);
    // A stale handle, and a handle that is not a file.
    assert_eq!(link(&mut a, s, "work/stale", false), NtStatus::INVALID_HANDLE);
    assert_eq!(link(&mut a, Handle::CURRENT_PROCESS, "work/proc", false), NtStatus::OBJECT_TYPE_MISMATCH);
    assert!(!host(&a, "work/stale").exists() && !host(&a, "work/proc").exists());
    assert_eq!(records(&mut a), (0, 0));
}
