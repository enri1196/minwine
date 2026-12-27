//! M9 Task 16 (D297): `NtNotifyChangeDirectoryFile(Ex)` through the
//! decoder over `VecMemory`: argument and handle errors, the records of
//! real host changes, the subtree and its races, overflow, the zero-length
//! request, cancel, close and the watch's lifetime.

use std::sync::Weak;
use std::time::{Duration, Instant};

use nt_types::abi::{FileNotifyExtendedInformation, FileNotifyInformation, Plain};
use nt_types::file::notify as n;
use nt_types::sync::event;

use super::m9_pipes::{Fake, Mem};
use super::*;
use crate::dirnotify::Watch;
use crate::pending::AsyncJob;
use crate::pipes::PollOp;

const LIST: u32 = acc::FILE_LIST_DIRECTORY | acc::SYNCHRONIZE;
const NAMES: u32 = n::CHANGE_FILE_NAME | n::CHANGE_DIR_NAME;
const ROUTINE: u64 = 0x7000_1000;

impl T {
    /// A test with the fake executor and the directory `C:\<rel>` open
    /// asynchronously (no synchronous option) for listing.
    fn with_dir(name: &str, rel: &str) -> (T, Arc<Fake>, Handle) {
        let mut t = T::new(name);
        let fake = Arc::new(Fake::default());
        t.b.set_executor(fake.clone());
        std::fs::create_dir_all(t._dirs.path(rel)).unwrap();
        let h = t.open_dir(rel, LIST, 0);
        (t, fake, h)
    }

    fn open_dir(&mut self, rel: &str, access: u32, options: u32) -> Handle {
        let name = format!(r"\??\C:\{}", rel.replace('/', "\\"));
        let (s, h) = self.create(0, &name, access, disp::FILE_OPEN, options | opt::FILE_DIRECTORY_FILE);
        assert_eq!(s, NtStatus::SUCCESS, "{name}");
        h
    }

    #[allow(clippy::too_many_arguments)]
    fn notify_with(&mut self, h: Handle, e: Handle, apc: u64, buf: u64, len: u64, filter: u32, tree: bool) -> NtStatus {
        self.call(RawCall::new(
            Sysno::NtNotifyChangeDirectoryFile,
            &[h.0, e.0, apc, 0x55, IOSB, buf, len, filter as u64, tree as u64],
        ))
    }

    fn notify(&mut self, h: Handle, len: u64, filter: u32, tree: bool) -> NtStatus {
        self.notify_with(h, Handle::NULL, 0, BUF, len, filter, tree)
    }

    fn event_handle(&mut self) -> Handle {
        let call =
            RawCall::new(Sysno::NtCreateEvent, &[OUT, event::ALL_ACCESS as u64, 0, event::NOTIFICATION as u64, 1]);
        assert_eq!(self.call(call), NtStatus::SUCCESS);
        Handle(self.m.read_u64(OUT).unwrap())
    }

    fn watch(&self, h: Handle) -> Option<Arc<Watch>> {
        let Ok(Object::File(f)) = self.b.handles().get(h).map(|e| e.object.clone()) else { panic!("a file") };
        f.watch.lock().unwrap().clone()
    }

    fn event_set(&self, h: Handle) -> bool {
        use crate::sync::SyncBackend;
        let Ok(Object::Sync(s)) = self.b.handles().get(h).map(|e| e.object.clone()) else { panic!("an event") };
        self.b.engine().read_event(&s.obj).unwrap().1
    }

    fn block(&self) -> (NtStatus, u64) {
        (NtStatus(self.m.read_u32(IOSB).unwrap()), self.m.read_pod(information(IOSB)).unwrap())
    }

    /// Wait (at most 5 s) until the pending job has an outcome, the way the
    /// reactor does on readiness, then publish it.
    fn settle(&mut self, job: AsyncJob) -> pending::Report {
        let pending::Operation::Notify { length } = job.job.operation else { panic!("a notify job") };
        let start = Instant::now();
        let (result, staging) = loop {
            if let Some(o) = crate::pipes::poll_ready(&job.file, PollOp::Notify(length)) {
                break o;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "no outcome");
            std::thread::sleep(Duration::from_millis(2));
        };
        let c = pending::Completion { id: job.job.id, result, staging };
        self.b.complete_request(c, &mut Mem(&self.m)).unwrap()
    }
}

fn take_job(fake: &Fake) -> AsyncJob {
    fake.jobs.lock().unwrap().remove(0)
}

/// The records at `at` (`len` bytes): each 4-byte aligned, the last with
/// `NextEntryOffset` 0 and ending at `len`.
fn records(m: &VecMemory, at: u64, len: usize) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    let mut off = 0usize;
    if len == 0 {
        return out;
    }
    loop {
        assert_eq!(off % 4, 0, "records are 4-byte aligned");
        let r = m.read_pod(GuestPtr::<FileNotifyInformation>::new(at + off as u64)).unwrap();
        let (next, name_len) = (r.next_entry_offset as usize, r.file_name_length as usize);
        const NAME: usize = FileNotifyInformation::SIZE;
        let raw = m.read_vec(at + (off + NAME) as u64, name_len).unwrap();
        let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
        out.push((r.action, String::from_utf16(&units).unwrap()));
        if next == 0 {
            assert_eq!(off + NAME + name_len, len, "the last record ends the data");
            return out;
        }
        assert!(next >= NAME + name_len);
        off += next;
    }
}

fn r(action: u32, name: &str) -> (u32, String) {
    (action, name.to_string())
}

const ADDED: u32 = n::ACTION_ADDED;
const REMOVED: u32 = n::ACTION_REMOVED;
const MODIFIED: u32 = n::ACTION_MODIFIED;
const OLD: u32 = n::ACTION_RENAMED_OLD_NAME;
const NEW: u32 = n::ACTION_RENAMED_NEW_NAME;

/// The host queues a rename's two halves one after the other; a look between
/// them once made a removal and an addition of it.
#[test]
fn a_rename_is_a_pair_whenever_the_watch_is_looked_at() {
    const TIMES: usize = 3000;
    let t = T::new("dn-halves");
    let dir = t._dirs.path("work/halves");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a"), b"").unwrap();
    let watch = Watch::new(&std::fs::File::open(&dir).unwrap(), NAMES, false, 1 << 20).unwrap();
    let mover = std::thread::spawn(move || {
        for i in 0..TIMES {
            let (from, to) = if i % 2 == 0 { ("a", "b") } else { ("b", "a") };
            std::fs::rename(dir.join(from), dir.join(to)).unwrap();
            // The reader sleeps again, so the next half wakes it.
            std::thread::sleep(Duration::from_micros(50));
        }
    });
    let mut actions = std::collections::BTreeMap::<u32, usize>::new();
    let start = Instant::now();
    while actions.values().sum::<usize>() < 2 * TIMES && start.elapsed() < Duration::from_secs(20) {
        sys::notify::wait_readable(&watch, Some(Duration::from_secs(1))).unwrap();
        let Some((_, data)) = watch.take(1 << 20) else { continue };
        let mut at = 0;
        loop {
            let word = |o: usize| u32::from_le_bytes(data[at + o..at + o + 4].try_into().unwrap());
            *actions.entry(word(4)).or_default() += 1;
            if word(0) == 0 {
                break;
            }
            at += word(0) as usize;
        }
    }
    mover.join().unwrap();
    assert_eq!(actions, [(OLD, TIMES), (NEW, TIMES)].into());
}

#[test]
fn an_asynchronous_request_pends_then_reports_external_changes_with_its_event_and_apc() {
    let (mut t, fake, h) = T::with_dir("dn-async", "work/w");
    let e = t.event_handle();
    t.m.write(IOSB, &[0xEE; 16]).unwrap();
    assert_eq!(t.notify_with(h, e, ROUTINE, BUF, 4096, NAMES, false), NtStatus::PENDING);
    assert!(!t.event_set(e), "reset at submission");
    assert_eq!(t.m.read_vec(IOSB, 16).unwrap(), vec![0xEE; 16], "no IOSB at STATUS_PENDING");
    // Another process's change (the host's here): a new file.
    std::fs::write(t._dirs.path("work/w/a.txt"), b"data").unwrap();
    let report = t.settle(take_job(&fake));
    assert_eq!((report.status, report.event, report.apc), (NtStatus::SUCCESS, true, Some(Ok(()))));
    let (status, info) = t.block();
    assert_eq!(status, NtStatus::SUCCESS);
    assert_eq!(records(&t.m, BUF, info as usize), [r(ADDED, "a.txt")]);
    assert!(t.event_set(e));
    assert_eq!(t.b.next_user_apc(&CTX).map(|a| (a.routine, a.argument1)), Some((ROUTINE, IOSB)));
    // Changes between calls are kept and complete the next call before it
    // returns: a create, a rename (one pair), a directory, two deletes.
    let w = t._dirs.path("work/w");
    std::fs::write(w.join("b"), b"").unwrap();
    std::fs::rename(w.join("b"), w.join("c")).unwrap();
    std::fs::create_dir(w.join("d")).unwrap();
    std::fs::remove_file(w.join("c")).unwrap();
    std::fs::remove_dir(w.join("d")).unwrap();
    assert_eq!(t.notify(h, 4096, NAMES, false), NtStatus::SUCCESS);
    assert!(fake.jobs.lock().unwrap().is_empty(), "no request reached the executor");
    let (status, info) = t.block();
    assert_eq!(status, NtStatus::SUCCESS);
    assert_eq!(
        records(&t.m, BUF, info as usize),
        [r(ADDED, "b"), r(OLD, "b"), r(NEW, "c"), r(ADDED, "d"), r(REMOVED, "c"), r(REMOVED, "d")]
    );
    assert!(t.b.requests().is_empty());
}

#[test]
fn a_synchronous_request_waits_on_the_calling_thread_and_a_close_cleans_it_up() {
    let mut t = T::new("dn-sync");
    std::fs::create_dir_all(t._dirs.path("work/s")).unwrap();
    let h = t.open_dir("work/s", LIST, SYNC);
    let req = |len| NtRequest::NotifyChangeDirectoryFile {
        file: h,
        notify: nt_abi::IoNotify::NONE,
        io_status: GuestPtr::new(IOSB),
        buffer: GuestPtr::new(BUF),
        length: len,
        filter: NAMES,
        watch_tree: false,
        class: n::CLASS_INFORMATION,
    };
    let Handled::Block(op) = t.b.dispatch(&CTX, req(4096)) else { panic!("it waits outside the lock") };
    let waiter = std::thread::spawn(move || op.run());
    std::thread::sleep(Duration::from_millis(30));
    std::fs::create_dir(t._dirs.path("work/s/x")).unwrap();
    let Unblocked::Io(done) = waiter.join().unwrap() else { panic!() };
    assert_eq!(t.b.complete_io(&CTX, done, &mut Mem(&t.m)), Some(NtStatus::SUCCESS));
    let (_, info) = t.block();
    assert_eq!(records(&t.m, BUF, info as usize), [r(ADDED, "x")]);
    // A request waiting on another thread when the last handle closes ends
    // with STATUS_NOTIFY_CLEANUP.
    let Handled::Block(op) = t.b.dispatch(&CTX, req(4096)) else { panic!() };
    let waiter = std::thread::spawn(move || op.run());
    std::thread::sleep(Duration::from_millis(30));
    let watch = Arc::downgrade(&t.watch(h).unwrap());
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    let Unblocked::Io(done) = waiter.join().unwrap() else { panic!() };
    assert_eq!(t.b.complete_io(&CTX, done, &mut Mem(&t.m)), Some(NtStatus::NOTIFY_CLEANUP));
    assert_eq!(t.block(), (NtStatus::NOTIFY_CLEANUP, 0));
    assert!(t.b.requests().is_empty());
    assert!(Weak::upgrade(&watch).is_none(), "the watch and its inotify instance went with the file object");
}

#[test]
fn overflow_too_small_and_zero_length_requests_report_enum_dir_without_names() {
    let (mut t, fake, h) = T::with_dir("dn-overflow", "work/o");
    let w = t._dirs.path("work/o");
    // The first call's length (64) is the watch's buffer.
    assert_eq!(t.notify(h, 64, n::CHANGE_FILE_NAME, false), NtStatus::PENDING);
    std::fs::write(w.join("a"), b"").unwrap();
    t.settle(take_job(&fake));
    assert_eq!(records(&t.m, BUF, t.block().1 as usize), [r(ADDED, "a")]);
    // 20 names of 34-byte records cannot be kept in 64 bytes.
    for i in 0..20 {
        std::fs::write(w.join(format!("file-{i:02}.txt")), b"").unwrap();
    }
    t.m.write(BUF, &[0xEE; 64]).unwrap();
    assert_eq!(t.notify(h, 64, n::CHANGE_FILE_NAME, false), NtStatus::NOTIFY_ENUM_DIR);
    assert_eq!(t.block(), (NtStatus::NOTIFY_ENUM_DIR, 0));
    assert_eq!(t.m.read_vec(BUF, 64).unwrap(), vec![0xEE; 64], "no name is invented");
    // After the overflow, changes are reported again.
    assert_eq!(t.notify(h, 64, n::CHANGE_FILE_NAME, false), NtStatus::PENDING);
    std::fs::write(w.join("z"), b"").unwrap();
    t.settle(take_job(&fake));
    assert_eq!(records(&t.m, BUF, t.block().1 as usize), [r(ADDED, "z")]);
    // Records that fit the watch but not this call: the overflow outcome,
    // and they are gone.
    std::fs::write(w.join("abcdefgh"), b"").unwrap();
    assert_eq!(t.notify(h, 16, n::CHANGE_FILE_NAME, false), NtStatus::NOTIFY_ENUM_DIR);
    assert_eq!(t.block(), (NtStatus::NOTIFY_ENUM_DIR, 0));
    assert_eq!(t.notify(h, 64, n::CHANGE_FILE_NAME, false), NtStatus::PENDING);
    let pending_job = take_job(&fake);
    // A zero-length first call (FindFirstChangeNotification's): any change
    // is the overflow outcome.
    let h0 = t.open_dir("work/o", LIST, 0);
    t.m.write(IOSB, &[0xEE; 16]).unwrap();
    assert_eq!(
        t.call(RawCall::new(
            Sysno::NtNotifyChangeDirectoryFile,
            &[h0.0, 0, 0, 0, IOSB, 0, 0, n::CHANGE_FILE_NAME as u64, 0]
        )),
        NtStatus::PENDING
    );
    std::fs::remove_file(w.join("a")).unwrap();
    let report = t.settle(take_job(&fake));
    assert_eq!(report.status, NtStatus::NOTIFY_ENUM_DIR);
    assert_eq!(t.block(), (NtStatus::NOTIFY_ENUM_DIR, 0));
    // The first handle's request saw the same delete.
    t.settle(pending_job);
    assert_eq!(records(&t.m, BUF, t.block().1 as usize), [r(REMOVED, "a")]);
}

#[test]
fn a_subtree_watch_covers_new_moved_and_deep_directories_and_releases_their_watches() {
    let (mut t, fake, h) = T::with_dir("dn-tree", "work/t");
    std::fs::create_dir_all(t._dirs.path("outside")).unwrap();
    std::fs::create_dir_all(t._dirs.path("work/t/old/inner")).unwrap();
    // A second file object, not a subtree watch, sees only its own names.
    let flat = t.open_dir("work/t", LIST, 0);
    assert_eq!(t.notify(h, 8192, NAMES, true), NtStatus::PENDING);
    let job = take_job(&fake);
    assert_eq!(t.watch(h).unwrap().watched(), 3, "the root, old and old/inner");
    assert_eq!(t.notify_with(flat, Handle::NULL, 0, BUF + 0x4000, 8192, NAMES, false), NtStatus::PENDING);
    let flat_job = take_job(&fake);
    let root = t._dirs.path("work/t");
    // The subtree-creation race: a file made in a new directory before its
    // watch could exist is still reported, once.
    std::fs::create_dir(root.join("sub")).unwrap();
    std::fs::write(root.join("sub/x"), b"").unwrap();
    std::fs::write(root.join("old/inner/deep"), b"").unwrap();
    t.settle(job);
    let got = records(&t.m, BUF, t.block().1 as usize);
    assert_eq!(got, [r(ADDED, "sub"), r(ADDED, r"sub\x"), r(ADDED, r"old\inner\deep")]);
    t.settle(flat_job);
    assert_eq!(records(&t.m, BUF + 0x4000, t.block().1 as usize), [r(ADDED, "sub")]);
    // A directory renamed within the tree keeps its watch under the new name.
    std::fs::rename(root.join("sub"), root.join("sub2")).unwrap();
    std::fs::write(root.join("sub2/y"), b"").unwrap();
    // Moved out of the tree: removed, and no longer watched.
    std::fs::rename(root.join("old"), t._dirs.path("outside/old")).unwrap();
    std::fs::write(t._dirs.path("outside/old/unseen"), b"").unwrap();
    // Moved in from outside: its own name only (its contents were not
    // created), then watched once the move is read.
    std::fs::create_dir_all(t._dirs.path("outside/in/kept")).unwrap();
    std::fs::rename(t._dirs.path("outside/in"), root.join("in")).unwrap();
    // A deep tree made at once.
    std::fs::create_dir_all(root.join("a/b/c")).unwrap();
    assert_eq!(t.notify(h, 8192, NAMES, true), NtStatus::SUCCESS);
    let got = records(&t.m, BUF, t.block().1 as usize);
    assert_eq!(
        got,
        [
            r(OLD, "sub"),
            r(NEW, "sub2"),
            r(ADDED, r"sub2\y"),
            r(REMOVED, "old"),
            r(ADDED, "in"),
            r(ADDED, "a"),
            r(ADDED, r"a\b"),
            r(ADDED, r"a\b\c"),
        ]
    );
    std::fs::write(root.join("in/kept/w"), b"").unwrap();
    assert_eq!(t.notify(h, 8192, NAMES, true), NtStatus::SUCCESS);
    assert_eq!(records(&t.m, BUF, t.block().1 as usize), [r(ADDED, r"in\kept\w")]);
    // root, sub2, in, in/kept, a, a/b, a/b/c: old and old/inner were let go.
    assert_eq!(t.watch(h).unwrap().watched(), 7);
    // Moves between two directories of the tree: removed, then added
    // (observed natively, D299); a directory keeps its watch under its new
    // path.
    std::fs::rename(root.join("in/kept/w"), root.join("sub2/w2")).unwrap();
    std::fs::rename(root.join("in/kept"), root.join("sub2/kept")).unwrap();
    std::fs::write(root.join("sub2/kept/z"), b"").unwrap();
    assert_eq!(t.notify(h, 8192, NAMES, true), NtStatus::SUCCESS);
    assert_eq!(
        records(&t.m, BUF, t.block().1 as usize),
        [
            r(REMOVED, r"in\kept\w"),
            r(ADDED, r"sub2\w2"),
            r(REMOVED, r"in\kept"),
            r(ADDED, r"sub2\kept"),
            r(ADDED, r"sub2\kept\z"),
        ]
    );
    assert_eq!(t.watch(h).unwrap().watched(), 7);
    // Removing a tree releases its watches as their IN_IGNORED arrive.
    std::fs::remove_dir_all(root.join("a")).unwrap();
    assert_eq!(t.notify(h, 8192, NAMES, true), NtStatus::SUCCESS);
    let got = records(&t.m, BUF, t.block().1 as usize);
    assert_eq!(got, [r(REMOVED, r"a\b\c"), r(REMOVED, r"a\b"), r(REMOVED, "a")]);
    assert_eq!(t.watch(h).unwrap().watched(), 4);
}

#[test]
fn the_filter_selects_names_directories_writes_and_attributes() {
    let (mut t, fake, h) = T::with_dir("dn-filter", "work/f");
    let root = t._dirs.path("work/f");
    std::fs::write(root.join("file"), b"").unwrap();
    // Files only.
    assert_eq!(t.notify(h, 4096, n::CHANGE_FILE_NAME, false), NtStatus::PENDING);
    std::fs::create_dir(root.join("dir")).unwrap();
    std::fs::write(root.join("f2"), b"").unwrap();
    t.settle(take_job(&fake));
    assert_eq!(records(&t.m, BUF, t.block().1 as usize), [r(ADDED, "f2")]);
    // Directories only (another file object).
    let d = t.open_dir("work/f", LIST, 0);
    assert_eq!(t.notify(d, 4096, n::CHANGE_DIR_NAME, false), NtStatus::PENDING);
    std::fs::write(root.join("f3"), b"").unwrap();
    std::fs::create_dir(root.join("dir2")).unwrap();
    t.settle(take_job(&fake));
    assert_eq!(records(&t.m, BUF, t.block().1 as usize), [r(ADDED, "dir2")]);
    // Writes: one MODIFIED for three writes in a row.
    let wr = t.open_dir("work/f", LIST, 0);
    assert_eq!(t.notify(wr, 4096, n::CHANGE_LAST_WRITE, false), NtStatus::PENDING);
    let job = take_job(&fake);
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().append(true).open(root.join("file")).unwrap();
        for _ in 0..3 {
            f.write_all(b"x").unwrap();
        }
    }
    t.settle(job);
    assert_eq!(records(&t.m, BUF, t.block().1 as usize), [r(MODIFIED, "file")]);
    // Attributes.
    let at = t.open_dir("work/f", LIST, 0);
    assert_eq!(t.notify(at, 4096, n::CHANGE_ATTRIBUTES, false), NtStatus::PENDING);
    let job = take_job(&fake);
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(root.join("f2"), std::fs::Permissions::from_mode(0o444)).unwrap();
    t.settle(job);
    assert_eq!(records(&t.m, BUF, t.block().1 as usize), [r(MODIFIED, "f2")]);
    // The first call's filter stays: a later call's is not used.
    let (filter, tree, _) = t.watch(h).unwrap().settings();
    assert_eq!((filter, tree), (n::CHANGE_FILE_NAME, false));
    assert_eq!(t.notify(h, 4096, n::CHANGE_DIR_NAME, true), NtStatus::SUCCESS, "f3 was recorded");
    assert_eq!(records(&t.m, BUF, t.block().1 as usize), [r(ADDED, "f3")]);
    assert_eq!(t.watch(h).unwrap().settings().0, n::CHANGE_FILE_NAME);
}

#[test]
fn cancel_ends_a_request_cancelled_and_the_last_close_ends_it_with_notify_cleanup() {
    let (mut t, fake, h) = T::with_dir("dn-cancel", "work/c");
    let e = t.event_handle();
    assert_eq!(t.notify_with(h, e, 0, BUF, 4096, NAMES, false), NtStatus::PENDING);
    assert_eq!(t.call(RawCall::new(Sysno::NtCancelIoFileEx, &[h.0, 0, OUT])), NtStatus::SUCCESS);
    let ticket = fake.tickets.lock().unwrap().remove(0);
    let job = take_job(&fake);
    let c = pending::Completion { id: job.job.id, result: Err(NtStatus::CANCELLED), staging: Vec::new() };
    let report = t.b.complete_request(c, &mut Mem(&t.m)).unwrap();
    assert_eq!((report.status, report.event), (NtStatus::CANCELLED, true));
    assert_eq!(t.block(), (NtStatus::CANCELLED, 0));
    t.b.cancel_completed(ticket, true).unwrap();
    assert!(t.b.requests().is_empty());
    drop(job);
    // A duplicate keeps the file object; the last close cleans up.
    let dup = {
        let call = RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, h.0, u64::MAX, OUT, 0, 0, 2]);
        assert_eq!(t.call(call), NtStatus::SUCCESS);
        Handle(t.m.read_u64(OUT).unwrap())
    };
    assert_eq!(t.notify_with(h, e, 0, BUF, 4096, NAMES, false), NtStatus::PENDING);
    let job = take_job(&fake);
    let watch = Arc::downgrade(&t.watch(h).unwrap());
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert!(fake.tickets.lock().unwrap().is_empty(), "a duplicate is still open");
    assert_eq!(t.close(dup), NtStatus::SUCCESS);
    let ticket = fake.tickets.lock().unwrap().remove(0);
    let c = pending::Completion { id: job.job.id, result: Err(NtStatus::CANCELLED), staging: Vec::new() };
    drop(job);
    let report = t.b.complete_request(c, &mut Mem(&t.m)).unwrap();
    assert_eq!((report.status, report.event), (NtStatus::NOTIFY_CLEANUP, true));
    assert_eq!(t.block(), (NtStatus::NOTIFY_CLEANUP, 0));
    t.b.cancel_completed(ticket, true).unwrap();
    assert!(t.b.requests().is_empty());
    assert!(Weak::upgrade(&watch).is_none(), "the watch went with the request and the file object");
    // The closed handle is stale now.
    assert_eq!(t.notify(h, 4096, NAMES, false), NtStatus::INVALID_HANDLE);
}

#[test]
fn bad_arguments_handles_types_and_access_fail_before_any_watch() {
    let (mut t, fake, h) = T::with_dir("dn-args", "work/a");
    std::fs::write(t._dirs.path("work/a/plain"), b"").unwrap();
    // The filter: none, or a bit past FILE_NOTIFY_VALID_MASK.
    assert_eq!(t.notify(h, 64, 0, false), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.notify(h, 64, 0x1000, false), NtStatus::INVALID_PARAMETER);
    // The class of the Ex call.
    let ex = |class: u64| {
        RawCall::new(Sysno::NtNotifyChangeDirectoryFileEx, &[h.0, 0, 0, 0, IOSB, BUF, 64, NAMES as u64, 0, class])
    };
    // Class 2 is the extended class (D300); 3 and up are refused.
    assert_eq!(t.call(ex(3)), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(t.call(ex(9)), NtStatus::INVALID_INFO_CLASS);
    assert!(t.watch(h).is_none(), "nothing was watched (rollback)");
    // Handles: none, pseudo, stale, the wrong type, a std stream, a file.
    assert_eq!(t.notify(Handle(0x1234), 64, NAMES, false), NtStatus::INVALID_HANDLE);
    assert_eq!(t.notify(Handle::CURRENT_PROCESS, 64, NAMES, false), NtStatus::OBJECT_TYPE_MISMATCH);
    let e = t.event_handle();
    assert_eq!(t.notify(e, 64, NAMES, false), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.notify(STD_OUTPUT, 64, NAMES, false), NtStatus::INVALID_DEVICE_REQUEST);
    let file = t.open(r"\??\C:\work\a\plain", acc::FILE_READ_DATA);
    assert_eq!(t.notify(file, 64, NAMES, false), NtStatus::INVALID_PARAMETER);
    // Access: listing is needed.
    let blind = t.open_dir("work/a", acc::FILE_READ_ATTRIBUTES | acc::SYNCHRONIZE, 0);
    assert_eq!(t.notify(blind, 64, NAMES, false), NtStatus::ACCESS_DENIED);
    assert!(t.watch(blind).is_none());
    // The decoder: a NULL buffer with a length, misaligned, no IOSB.
    let raw = |buf: u64, iosb: u64| {
        RawCall::new(Sysno::NtNotifyChangeDirectoryFile, &[h.0, 0, 0, 0, iosb, buf, 64, NAMES as u64, 0])
    };
    assert_eq!(t.call(raw(0, IOSB)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(raw(BUF + 2, IOSB)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(raw(BUF, 0)), NtStatus::ACCESS_VIOLATION);
    assert!(fake.jobs.lock().unwrap().is_empty() && t.b.requests().is_empty());
    // A huge length is accepted and bounded; a buffer past the mapping
    // faults only at publication.
    assert_eq!(t.notify_with(h, Handle::NULL, 0, BUF, 0xFFFF_FFFF, NAMES, false), NtStatus::PENDING);
    assert_eq!(t.watch(h).unwrap().settings().2, crate::dirnotify::MAX_BUFFER);
    std::fs::write(t._dirs.path("work/a/one"), b"").unwrap();
    t.settle(take_job(&fake));
    assert_eq!(records(&t.m, BUF, t.block().1 as usize), [r(ADDED, "one")]);
    assert_eq!(t.notify_with(h, Handle::NULL, 0, RO, 64, NAMES, false), NtStatus::PENDING);
    std::fs::write(t._dirs.path("work/a/two"), b"").unwrap();
    let report = t.settle(take_job(&fake));
    assert_eq!(report.status, NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.block(), (NtStatus::ACCESS_VIOLATION, 0));
    assert!(t.b.requests().is_empty());
}

#[test]
fn a_watched_directory_removed_on_the_host_ends_with_delete_pending() {
    let (mut t, fake, h) = T::with_dir("dn-gone", "work/g");
    assert_eq!(t.notify(h, 4096, NAMES, false), NtStatus::PENDING);
    std::fs::write(t._dirs.path("work/g/last"), b"").unwrap();
    t.settle(take_job(&fake));
    assert_eq!(records(&t.m, BUF, t.block().1 as usize), [r(ADDED, "last")]);
    assert_eq!(t.notify(h, 4096, NAMES, false), NtStatus::PENDING);
    std::fs::remove_file(t._dirs.path("work/g/last")).unwrap();
    std::fs::remove_dir(t._dirs.path("work/g")).unwrap();
    // Its last change first, then the end.
    t.settle(take_job(&fake));
    assert_eq!(records(&t.m, BUF, t.block().1 as usize), [r(REMOVED, "last")]);
    assert_eq!(t.notify(h, 4096, NAMES, false), NtStatus::DELETE_PENDING);
    assert!(t.b.requests().is_empty());
    // A request already waiting is ended by the removal alone, which Linux
    // reports in the parent while the directory is open (D298).
    std::fs::create_dir_all(t._dirs.path("work/g2")).unwrap();
    let h2 = t.open_dir("work/g2", LIST, 0);
    assert_eq!(t.notify(h2, 4096, NAMES, false), NtStatus::PENDING);
    let job = take_job(&fake);
    std::fs::remove_dir(t._dirs.path("work/g2")).unwrap();
    let report = t.settle(job);
    assert_eq!(report.status, NtStatus::DELETE_PENDING);
    assert_eq!(t.block(), (NtStatus::DELETE_PENDING, 0));
}

#[test]
fn a_full_kernel_queue_is_the_overflow_outcome() {
    let max: usize = std::fs::read_to_string("/proc/sys/fs/inotify/max_queued_events")
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(16384);
    if max > 70_000 {
        eprintln!("skipped: max_queued_events is {max}");
        return;
    }
    let (mut t, fake, h) = T::with_dir("dn-queue", "work/q");
    // The largest buffer (1 MiB) holds every record of `max` short names:
    // only the kernel's queue can overflow here.
    let big = crate::dirnotify::MAX_BUFFER as u64;
    assert_eq!(t.notify(h, big, n::CHANGE_FILE_NAME, false), NtStatus::PENDING);
    std::fs::write(t._dirs.path("work/q/first"), b"").unwrap();
    t.settle(take_job(&fake));
    // A full queue's worth fits: every name comes back.
    for i in 0..max {
        std::fs::File::create(t._dirs.path(&format!("work/q/{i}"))).unwrap();
    }
    t.m.map(0x100_0000, crate::dirnotify::MAX_BUFFER);
    assert_eq!(t.notify_with(h, Handle::NULL, 0, 0x100_0000, big, n::CHANGE_FILE_NAME, false), NtStatus::SUCCESS);
    assert_eq!(records(&t.m, 0x100_0000, t.block().1 as usize).len(), max);
    // One more than the kernel queues, none read meanwhile.
    for i in 0..=max {
        std::fs::File::create(t._dirs.path(&format!("work/q/n{i}"))).unwrap();
    }
    assert_eq!(t.notify(h, big, n::CHANGE_FILE_NAME, false), NtStatus::NOTIFY_ENUM_DIR);
    assert_eq!(t.block(), (NtStatus::NOTIFY_ENUM_DIR, 0));
}

// ---- the extended class (D300)

const XBUF: u64 = BUF + 0x4000;
const FILE_INTERNAL_INFORMATION: u32 = 6;

/// One `FILE_NOTIFY_EXTENDED_INFORMATION` record.
#[derive(Debug)]
struct Ext {
    action: u32,
    name: String,
    times: [u64; 4],
    allocated: u64,
    size: u64,
    attributes: u32,
    file_id: u64,
    parent_id: u64,
}

/// The extended records at `at` (`len` bytes): each 8-byte aligned, the last
/// with `NextEntryOffset` 0 and ending at `len`.
fn ext_records(m: &VecMemory, at: u64, len: usize) -> Vec<Ext> {
    const NAME: usize = FileNotifyExtendedInformation::SIZE;
    let mut out = Vec::new();
    let mut off = 0usize;
    if len == 0 {
        return out;
    }
    loop {
        assert_eq!(off % 8, 0, "extended records are 8-byte aligned");
        let a = at + off as u64;
        let r = m.read_pod(GuestPtr::<FileNotifyExtendedInformation>::new(a)).unwrap();
        let name_len = r.file_name_length as usize;
        let raw = m.read_vec(a + NAME as u64, name_len).unwrap();
        let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
        out.push(Ext {
            action: r.action,
            name: String::from_utf16(&units).unwrap(),
            times: [
                r.creation_time as u64,
                r.last_modification_time as u64,
                r.last_change_time as u64,
                r.last_access_time as u64,
            ],
            allocated: r.allocated_length as u64,
            size: r.file_size as u64,
            attributes: r.file_attributes,
            file_id: r.file_id as u64,
            parent_id: r.parent_file_id as u64,
        });
        let next = r.next_entry_offset as usize;
        if next == 0 {
            assert_eq!(off + NAME + name_len, len, "the last record ends the data");
            return out;
        }
        assert!(next >= NAME + name_len);
        off += next;
    }
}

impl T {
    fn notify_ex(&mut self, h: Handle, buf: u64, len: u64, filter: u32, tree: bool, class: u32) -> NtStatus {
        self.call(RawCall::new(
            Sysno::NtNotifyChangeDirectoryFileEx,
            &[h.0, 0, 0, 0, IOSB, buf, len, filter as u64, tree as u64, class as u64],
        ))
    }

    /// `FileInternalInformation` of a handle.
    fn internal_id(&mut self, h: Handle) -> u64 {
        assert_eq!(self.query_file(h, FILE_INTERNAL_INFORMATION, 8), NtStatus::SUCCESS);
        self.m.read_u64(BUF).unwrap()
    }

    /// `FileInternalInformation` of the file at `C:\<rel>`.
    fn id_of(&mut self, rel: &str) -> u64 {
        let h = self.open(&format!(r"\??\C:\{}", rel.replace('/', "\\")), acc::FILE_READ_ATTRIBUTES);
        let id = self.internal_id(h);
        assert_eq!(self.close(h), NtStatus::SUCCESS);
        id
    }
}

const EXT: u32 = n::CLASS_EXTENDED_INFORMATION;

#[test]
fn extended_records_carry_the_ids_sizes_and_attributes_of_added_removed_renamed_and_moved_names() {
    let (mut t, fake, h) = T::with_dir("dn-ext", "work/x");
    std::fs::create_dir_all(t._dirs.path("outside")).unwrap();
    std::fs::write(t._dirs.path("work/x/old.txt"), b"hello").unwrap();
    let dir_id = t.internal_id(h);
    let old_id = t.id_of("work/x/old.txt");
    // The first call: the names already there are remembered (D300).
    assert_eq!(t.notify_ex(h, XBUF, 0x4000, NAMES, false, EXT), NtStatus::PENDING);
    std::fs::write(t._dirs.path("work/x/new.bin"), vec![7u8; 3000]).unwrap();
    t.settle(take_job(&fake));
    let got = ext_records(&t.m, XBUF, t.block().1 as usize);
    let new_id = t.id_of("work/x/new.bin");
    assert_eq!(got.len(), 1, "{got:?}");
    let a = &got[0];
    assert_eq!((a.action, a.name.as_str()), (ADDED, "new.bin"));
    assert_eq!((a.size, a.attributes), (3000, nt_types::file::attribute::ARCHIVE));
    assert!(a.allocated >= 3000 && a.allocated.is_multiple_of(512), "{}", a.allocated);
    assert!(a.times.iter().all(|&x| x > 0), "{:?}", a.times);
    assert_eq!((a.file_id, a.parent_id), (new_id, dir_id), "FileInternalInformation's ids");
    // A name that was there before the watch, removed; a rename; a file
    // moved in, then out.
    std::fs::remove_file(t._dirs.path("work/x/old.txt")).unwrap();
    std::fs::rename(t._dirs.path("work/x/new.bin"), t._dirs.path("work/x/renamed.bin")).unwrap();
    std::fs::write(t._dirs.path("outside/in.dat"), b"in").unwrap();
    let in_id = t.id_of("outside/in.dat");
    std::fs::rename(t._dirs.path("outside/in.dat"), t._dirs.path("work/x/in.dat")).unwrap();
    assert_eq!(t.notify_ex(h, XBUF, 0x4000, NAMES, false, EXT), NtStatus::SUCCESS);
    let got = ext_records(&t.m, XBUF, t.block().1 as usize);
    let seen: Vec<(u32, &str, u64, u64)> = got.iter().map(|r| (r.action, r.name.as_str(), r.file_id, r.size)).collect();
    assert_eq!(
        seen,
        [
            (REMOVED, "old.txt", old_id, 5),
            (OLD, "new.bin", new_id, 3000),
            (NEW, "renamed.bin", new_id, 3000),
            (ADDED, "in.dat", in_id, 2),
        ]
    );
    // A removed name keeps its last known state (D301): the first walk's
    // snapshot here, with cluster-rounded allocation; its parent is known.
    let removed = &got[0];
    assert_eq!(
        (removed.attributes, removed.allocated, removed.parent_id),
        (nt_types::file::attribute::ARCHIVE, 4096, dir_id)
    );
    assert!(removed.times.iter().all(|&x| x > 0), "{:?}", removed.times);
    // Moved out of the watched directory: removed, with the cached id.
    std::fs::rename(t._dirs.path("work/x/in.dat"), t._dirs.path("outside/in2.dat")).unwrap();
    assert_eq!(t.notify_ex(h, XBUF, 0x4000, NAMES, false, EXT), NtStatus::SUCCESS);
    let got = ext_records(&t.m, XBUF, t.block().1 as usize);
    let seen: Vec<(u32, &str, u64, u64)> = got.iter().map(|r| (r.action, r.name.as_str(), r.file_id, r.size)).collect();
    assert_eq!(seen, [(REMOVED, "in.dat", in_id, 2)]);
    assert_eq!(t.notify_ex(h, XBUF, 0x4000, NAMES, false, EXT), NtStatus::PENDING);
    std::fs::remove_file(t._dirs.path("work/x/renamed.bin")).unwrap();
    t.settle(take_job(&fake));
    let got = ext_records(&t.m, XBUF, t.block().1 as usize);
    let seen: Vec<(u32, &str, u64, u64)> = got.iter().map(|r| (r.action, r.name.as_str(), r.file_id, r.size)).collect();
    assert_eq!(seen, [(REMOVED, "renamed.bin", new_id, 3000)]);
}

#[test]
fn an_extended_subtree_watch_knows_the_ids_of_names_below_that_existed_before_it() {
    let (mut t, fake, h) = T::with_dir("dn-ext-tree", "work/y");
    std::fs::create_dir_all(t._dirs.path("work/y/sub")).unwrap();
    std::fs::write(t._dirs.path("work/y/sub/deep.txt"), b"d").unwrap();
    let deep_id = t.id_of("work/y/sub/deep.txt");
    let sub_id = t.id_of("work/y/sub");
    assert_eq!(t.notify_ex(h, XBUF, 0x4000, NAMES, true, EXT), NtStatus::PENDING);
    std::fs::remove_file(t._dirs.path("work/y/sub/deep.txt")).unwrap();
    t.settle(take_job(&fake));
    let got = ext_records(&t.m, XBUF, t.block().1 as usize);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!((got[0].action, got[0].name.as_str()), (REMOVED, r"sub\deep.txt"));
    assert_eq!((got[0].file_id, got[0].parent_id), (deep_id, sub_id));
    // A directory moved within the tree keeps its names' ids below it.
    std::fs::write(t._dirs.path("work/y/sub/kept"), b"k").unwrap();
    assert_eq!(t.notify_ex(h, XBUF, 0x4000, NAMES, true, EXT), NtStatus::SUCCESS);
    let kept_id = t.id_of("work/y/sub/kept");
    std::fs::rename(t._dirs.path("work/y/sub"), t._dirs.path("work/y/sub2")).unwrap();
    std::fs::remove_file(t._dirs.path("work/y/sub2/kept")).unwrap();
    assert_eq!(t.notify_ex(h, XBUF, 0x4000, NAMES, true, EXT), NtStatus::SUCCESS);
    let got = ext_records(&t.m, XBUF, t.block().1 as usize);
    let seen: Vec<(u32, &str, u64)> = got.iter().map(|r| (r.action, r.name.as_str(), r.file_id)).collect();
    assert_eq!(seen, [(OLD, "sub", sub_id), (NEW, "sub2", sub_id), (REMOVED, r"sub2\kept", kept_id)]);
}

#[test]
fn the_extended_class_keeps_the_argument_buffer_and_class_rules() {
    let (mut t, fake, h) = T::with_dir("dn-ext-args", "work/z");
    // NULL with a length, a misaligned buffer: the decoder (D297).
    assert_eq!(t.notify_ex(h, 0, 64, NAMES, false, EXT), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.notify_ex(h, XBUF + 2, 64, NAMES, false, EXT), NtStatus::DATATYPE_MISALIGNMENT);
    assert!(t.watch(h).is_none());
    // A buffer too small for one record (84 bytes and a name): every change
    // is the overflow outcome.
    assert_eq!(t.notify_ex(h, XBUF, 64, NAMES, false, EXT), NtStatus::PENDING);
    std::fs::write(t._dirs.path("work/z/a"), b"").unwrap();
    let r = t.settle(take_job(&fake));
    assert_eq!((r.status, t.block()), (NtStatus::NOTIFY_ENUM_DIR, (NtStatus::NOTIFY_ENUM_DIR, 0)));
    assert_eq!(t.watch(h).unwrap().class(), EXT);
    // The first call's class stays: the other class is refused.
    assert_eq!(t.notify_ex(h, XBUF, 64, NAMES, false, n::CLASS_INFORMATION), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.notify(h, 64, NAMES, false), NtStatus::INVALID_PARAMETER);
    let one = t.open_dir("work/z", LIST, 0);
    assert_eq!(t.notify(one, 4096, NAMES, false), NtStatus::PENDING);
    let _class1 = take_job(&fake);
    assert_eq!(t.notify_ex(one, XBUF, 4096, NAMES, false, EXT), NtStatus::INVALID_PARAMETER);
    // A huge length is bounded; a buffer past the mapping faults at
    // publication.
    let big = t.open_dir("work/z", LIST, 0);
    assert_eq!(t.notify_ex(big, RO, 0xFFFF_FFFF, NAMES, false, EXT), NtStatus::PENDING);
    assert_eq!(t.watch(big).unwrap().settings().2, crate::dirnotify::MAX_BUFFER);
    std::fs::write(t._dirs.path("work/z/b"), b"").unwrap();
    let job = fake.jobs.lock().unwrap().pop().unwrap();
    let r = t.settle(job);
    assert_eq!(r.status, NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.block(), (NtStatus::ACCESS_VIOLATION, 0));
}

#[test]
fn a_removed_names_record_keeps_its_last_known_state_which_lags_between_sightings() {
    let (mut t, fake, h) = T::with_dir("dn-ext-snap", "work/s");
    // Names only: a write is not a sighting, so the removal reports the
    // state the creation's sighting saw (D301's lag).
    assert_eq!(t.notify_ex(h, XBUF, 0x4000, NAMES, false, EXT), NtStatus::PENDING);
    std::fs::write(t._dirs.path("work/s/a"), b"12345").unwrap();
    t.settle(take_job(&fake));
    std::fs::write(t._dirs.path("work/s/a"), vec![1u8; 9000]).unwrap();
    std::fs::remove_file(t._dirs.path("work/s/a")).unwrap();
    assert_eq!(t.notify_ex(h, XBUF, 0x4000, NAMES, false, EXT), NtStatus::SUCCESS);
    let got = ext_records(&t.m, XBUF, t.block().1 as usize);
    assert_eq!((got[0].action, got[0].name.as_str(), got[0].size, got[0].allocated), (REMOVED, "a", 5, 4096));
    // With LAST_WRITE in the filter, each write is a sighting: the removal
    // reports the last write's size.
    let w = t.open_dir("work/s", LIST, 0);
    let filter = NAMES | n::CHANGE_LAST_WRITE | n::CHANGE_SIZE;
    assert_eq!(t.notify_ex(w, XBUF, 0x4000, filter, false, EXT), NtStatus::PENDING);
    std::fs::write(t._dirs.path("work/s/b"), b"1").unwrap();
    t.settle(fake.jobs.lock().unwrap().pop().unwrap());
    std::fs::write(t._dirs.path("work/s/b"), vec![1u8; 9000]).unwrap();
    assert_eq!(t.notify_ex(w, XBUF, 0x4000, filter, false, EXT), NtStatus::SUCCESS);
    std::fs::remove_file(t._dirs.path("work/s/b")).unwrap();
    assert_eq!(t.notify_ex(w, XBUF, 0x4000, filter, false, EXT), NtStatus::SUCCESS);
    let got = ext_records(&t.m, XBUF, t.block().1 as usize);
    let last = got.last().unwrap();
    assert_eq!((last.action, last.name.as_str(), last.size, last.allocated), (REMOVED, "b", 9000, 12288));
    assert_eq!(last.attributes, nt_types::file::attribute::ARCHIVE);
}
