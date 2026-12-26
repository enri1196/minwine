//! Family objects across real processes (M9 Task 13, D272): this test binary
//! re-executes itself as the child (and grandchild) members. Each member has
//! its own engine and maps the one arena it received over a socketpair, as
//! the child bootstrap does (D271); the test-only message here carries the
//! member index and the object ids, nothing else.
//!
//! The roles are test functions that do nothing unless `MINWINE_FAMILY_ROLE`
//! names them.

use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nt_layer::family::{Family, ObjId};
use nt_layer::sync::{Engine, MutexState, SyncBackend, SyncError, SyncObject, Timeout, Woken};

const ROLE: &str = "MINWINE_FAMILY_ROLE";
const SOCK: &str = "MINWINE_FAMILY_SOCK";
const DIR: &str = "MINWINE_FAMILY_DIR";

fn role() -> Option<String> {
    std::env::var(ROLE).ok()
}

/// Start this binary as member `role` of `fam`, with references to `ids`
/// for it, and wait until it has attached.
fn spawn_member(fam: &Family, role: &str, test: &str, ids: &[ObjId], dir: Option<&Path>) -> (Child, OwnedFd) {
    let pid = fam.allocate_id().unwrap() as u32;
    let member = fam.reserve_member(pid).unwrap();
    {
        let g = fam.lock();
        for &id in ids {
            assert!(fam.add_ref(&g, id, member));
        }
    }
    let (ours, theirs) = sys::fd::socketpair().unwrap();
    sys::fd::set_cloexec(theirs.as_fd(), false).unwrap();
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env(ROLE, role)
        .env(SOCK, theirs.as_raw_fd().to_string())
        .stdin(Stdio::null());
    if let Some(d) = dir {
        cmd.env(DIR, d);
    }
    let child = cmd.spawn().unwrap();
    drop(theirs);
    let mut data = Vec::new();
    data.extend(member.to_le_bytes());
    for id in ids {
        data.extend(id.slot.to_le_bytes());
        data.extend(id.generation.to_le_bytes());
    }
    sys::fd::send_with_fds(ours.as_fd(), &data, &[fam.fd()]).unwrap();
    let mut ack = [0u8; 8];
    let r = sys::fd::recv_with_fds(ours.as_fd(), &mut ack).unwrap();
    assert_eq!(&ack[..r.len], b"attached", "the child attached");
    fam.release_reservation(member);
    (child, ours)
}

/// The child side: the arena and the objects this member was given.
fn receive() -> (Engine, Vec<SyncObject>, OwnedFd) {
    let raw: i32 = std::env::var(SOCK).unwrap().parse().unwrap();
    let sock = sys::shm::adopt_fd(raw).expect("the inherited socket");
    let mut buf = [0u8; 4096];
    let mut r = sys::fd::recv_with_fds(sock.as_fd(), &mut buf).unwrap();
    assert!(!r.truncated && r.fds.len() == 1 && r.len >= 4);
    let member = u32::from_le_bytes(buf[..4].try_into().unwrap());
    let fam = Family::attach(r.fds.remove(0), member).unwrap();
    let engine = Engine::new();
    engine.set_family(Arc::new(fam)).unwrap();
    let objs = buf[4..r.len]
        .chunks(8)
        .map(|c| {
            let id = ObjId {
                slot: u32::from_le_bytes(c[..4].try_into().unwrap()),
                generation: u32::from_le_bytes(c[4..].try_into().unwrap()),
            };
            engine.import(id).unwrap()
        })
        .collect();
    sys::fd::send_with_fds(sock.as_fd(), b"attached", &[]).unwrap();
    (engine, objs, sock)
}

fn secs(n: u64) -> Timeout {
    Timeout::Relative(Duration::from_secs(n))
}

fn wait1(e: &Engine, o: &SyncObject, owner: u32, t: Timeout) -> Result<Woken, SyncError> {
    e.wait(&[o], false, owner, t)
}

fn finish(mut child: Child, limit: Duration) {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "a member failed: {status:?}");
            return;
        }
        if start.elapsed() > limit {
            child.kill().unwrap();
            let _ = child.wait();
            panic!("a member timed out");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn poll(limit: Duration, mut f: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    false
}

/// Parent and child operate independently on the same objects: an event the
/// parent sets wakes the child; a semaphore the child releases completes the
/// parent's mixed wait-all only together with a local event; a mutex the
/// child holds when it exits is abandoned to the parent.
#[test]
fn parent_and_child_share_inherited_objects() {
    if role().is_some() {
        return;
    }
    let fam = Arc::new(Family::create(8, 16).unwrap());
    let parent = Engine::new();
    parent.set_family(fam.clone()).unwrap();
    let e = parent.create_event(false, false).unwrap();
    let s = parent.create_semaphore(0, 5).unwrap();
    let m = parent.create_mutex(0, 0).unwrap();
    let local = parent.create_event(false, false).unwrap();
    let ids: Vec<ObjId> = [&e, &s, &m].iter().map(|o| parent.promote(o).unwrap()).collect();
    let (child, _sock) = spawn_member(&fam, "child", "role_child", &ids, None);

    // 1. The child waits on the event; the parent sets it.
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(parent.set_event(&e), Ok(false));

    // 2. A mixed wait-all: the child's release alone completes nothing.
    let (p2, l2, s2) = (parent.clone(), local.clone(), s.clone());
    let all = std::thread::spawn(move || p2.wait(&[&l2, &s2], true, 12, secs(10)));
    assert!(poll(Duration::from_secs(10), || parent.read_semaphore(&s) == Ok((1, 5))), "the child released");
    std::thread::sleep(Duration::from_millis(30));
    assert!(!all.is_finished(), "half a wait-all is not taken");
    assert_eq!(parent.read_semaphore(&s), Ok((1, 5)));
    assert_eq!(parent.set_event(&local), Ok(false));
    assert_eq!(all.join().unwrap(), Ok(Woken { index: 0, abandoned: false }));
    assert_eq!(parent.read_semaphore(&s), Ok((0, 5)));

    // 3. The child takes the mutex and exits holding it.
    assert!(
        poll(Duration::from_secs(10), || parent.read_mutex(&m).is_ok_and(|st| st.owner == 100)),
        "the child holds it"
    );
    assert_eq!(wait1(&parent, &m, 12, secs(10)), Ok(Woken { index: 0, abandoned: true }), "abandoned by its exit");
    assert_eq!(parent.read_mutex(&m), Ok(MutexState { owner: 12, count: 1, abandoned: false }));
    finish(child, Duration::from_secs(10));
    fam.sweep();
    assert_eq!(fam.member_info(1), None, "the child's member was reaped");
    assert_eq!(fam.waiters_in_use(), 0);
}

#[test]
fn role_child() {
    if role().as_deref() != Some("child") {
        return;
    }
    let (c, objs, _sock) = receive();
    let [e, s, m] = &objs[..] else { panic!("three objects") };
    assert_eq!(wait1(&c, e, 100, secs(10)), Ok(Woken { index: 0, abandoned: false }));
    assert_eq!(c.release_semaphore(s, 1), Ok(0));
    // Wait until the parent's wait-all took the semaphore, then take the
    // mutex and exit with it.
    assert!(poll(Duration::from_secs(10), || c.read_semaphore(s) == Ok((0, 5))));
    assert_eq!(wait1(&c, m, 100, secs(10)), Ok(Woken { index: 0, abandoned: false }));
    // No abandon, no release: the process just ends.
    std::process::exit(0);
}

/// A member killed while it holds the arena lock: the next locker gets the
/// lock back (`EOWNERDEAD`), the dead member is reaped and its mutex is
/// abandoned.
#[test]
fn a_member_killed_inside_the_arena_lock_is_recovered() {
    if role().is_some() {
        return;
    }
    let fam = Arc::new(Family::create(8, 16).unwrap());
    let parent = Engine::new();
    parent.set_family(fam.clone()).unwrap();
    let m = parent.create_mutex(0, 0).unwrap();
    let ids = [parent.promote(&m).unwrap()];
    let (mut child, sock) = spawn_member(&fam, "locker", "role_locker", &ids, None);
    let mut buf = [0u8; 16];
    let r = sys::fd::recv_with_fds(sock.as_fd(), &mut buf).unwrap();
    assert_eq!(&buf[..r.len], b"holding");
    let before = fam.sweeps();
    child.kill().unwrap();
    child.wait().unwrap();
    // The robust lock comes back; the sweep it triggers reaps the child.
    let g = fam.lock();
    drop(g);
    assert!(fam.sweeps() > before, "EOWNERDEAD ran a sweep");
    assert_eq!(fam.member_info(1), None);
    assert_eq!(wait1(&parent, &m, 12, secs(5)), Ok(Woken { index: 0, abandoned: true }));
}

#[test]
fn role_locker() {
    if role().as_deref() != Some("locker") {
        return;
    }
    let (c, objs, sock) = receive();
    assert_eq!(wait1(&c, &objs[0], 100, secs(10)), Ok(Woken { index: 0, abandoned: false }));
    let fam = c.family().unwrap();
    let _g = fam.lock();
    sys::fd::send_with_fds(sock.as_fd(), b"holding", &[]).unwrap();
    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Three generations, the first exiting first: the grandparent holds a
/// mutex and exits once both descendants are up; the child gets the mutex
/// abandoned, releases it and sets an event; the grandchild sees the event,
/// takes the mutex normally and finds the grandparent reaped.
#[test]
fn three_generations_survive_the_first_exiting_first() {
    if role().is_some() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("minwine-family-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut g1 = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "role_generation_1", "--nocapture", "--test-threads=1"])
        .env(ROLE, "g1")
        .env(DIR, &dir)
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let status = g1.wait().unwrap();
    assert!(status.success(), "generation 1: {status:?}");
    // Written, not only created: a report is there for a moment without its text.
    let done = |n: &str| std::fs::metadata(dir.join(n)).is_ok_and(|m| m.len() > 0);
    let ok = poll(Duration::from_secs(20), || done("g2-ok") && done("g3-ok"));
    if !ok {
        // Kill exactly the members this test started, then fail.
        for f in ["g2-pid", "g3-pid"] {
            if let Ok(pid) = std::fs::read_to_string(dir.join(f)) {
                let _ = Command::new("kill").args(["-9", pid.trim()]).status();
            }
        }
    }
    let report = |n: &str| std::fs::read_to_string(dir.join(n)).unwrap_or_default();
    assert!(ok, "g2: {:?} g3: {:?}", report("g2-ok"), report("g3-ok"));
    assert_eq!(report("g3-ok"), "event set; mutex taken, not abandoned; generation 1 reaped");
    let _ = std::fs::remove_dir_all(&dir);
}

fn dir() -> PathBuf {
    PathBuf::from(std::env::var(DIR).unwrap())
}

#[test]
fn role_generation_1() {
    if role().as_deref() != Some("g1") {
        return;
    }
    let fam = Arc::new(Family::create(8, 16).unwrap());
    let e1 = Engine::new();
    e1.set_family(fam.clone()).unwrap();
    let m = e1.create_mutex(12, 1).unwrap();
    let e = e1.create_event(true, false).unwrap();
    let s = e1.create_semaphore(0, 2).unwrap();
    let ids: Vec<ObjId> = [&m, &e, &s].iter().map(|o| e1.promote(o).unwrap()).collect();
    let (child, _sock) = spawn_member(&fam, "g2", "role_generation_2", &ids, Some(&dir()));
    // Both descendants are up when the semaphore holds 2.
    assert!(poll(Duration::from_secs(10), || e1.read_semaphore(&s) == Ok((2, 2))));
    // Exit first, holding the mutex; generation 2 is not waited for.
    std::mem::forget(child);
    std::process::exit(0);
}

#[test]
fn role_generation_2() {
    if role().as_deref() != Some("g2") {
        return;
    }
    std::fs::write(dir().join("g2-pid"), std::process::id().to_string()).unwrap();
    let (c, objs, _sock) = receive();
    let [m, e, s] = &objs[..] else { panic!("three objects") };
    let fam = c.family().unwrap().clone();
    let ids: Vec<ObjId> = objs.iter().map(|o| Engine::family_id(o).unwrap()).collect();
    let (g3, _sock3) = spawn_member(&fam, "g3", "role_generation_3", &ids, Some(&dir()));
    c.release_semaphore(s, 1).unwrap();
    let r = wait1(&c, m, 200, secs(15));
    assert_eq!(r, Ok(Woken { index: 0, abandoned: true }), "generation 1 died holding it");
    assert_eq!(c.unlock_mutex(m, 200), Ok(1));
    assert_eq!(c.set_event(e), Ok(false));
    std::fs::write(dir().join("g2-ok"), "abandoned, released, event set").unwrap();
    std::mem::forget(g3);
}

#[test]
fn role_generation_3() {
    if role().as_deref() != Some("g3") {
        return;
    }
    std::fs::write(dir().join("g3-pid"), std::process::id().to_string()).unwrap();
    let (c, objs, _sock) = receive();
    let [m, e, s] = &objs[..] else { panic!("three objects") };
    c.release_semaphore(s, 1).unwrap();
    assert_eq!(wait1(&c, e, 300, secs(15)), Ok(Woken { index: 0, abandoned: false }));
    assert_eq!(wait1(&c, m, 300, secs(15)), Ok(Woken { index: 0, abandoned: false }));
    let fam = c.family().unwrap();
    fam.sweep();
    let reaped = fam.member_info(0).is_none();
    let report = format!(
        "event set; mutex taken, {}; generation 1 {}",
        if c.read_mutex(m).unwrap().abandoned { "abandoned" } else { "not abandoned" },
        if reaped { "reaped" } else { "alive" }
    );
    std::fs::write(dir().join("g3-ok"), report).unwrap();
}

/// The prefix object region (D537): made by the first root, joined by the
/// next, refused while in use with a damaged header, made again once nobody
/// uses it; its initialiser empties `run/sections/`.
#[test]
fn the_prefix_region_is_made_joined_and_recovered_only_when_unused() {
    use std::os::unix::fs::FileExt;
    let dir = std::env::temp_dir().join(format!("minwine-region-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let sections = dir.join("sections");
    std::fs::create_dir_all(&sections).unwrap();
    let run = || OwnedFd::from(std::fs::File::open(&dir).unwrap());
    let secs = || Some(OwnedFd::from(std::fs::File::open(&sections).unwrap()));
    std::fs::write(sections.join("stale"), b"x").unwrap();

    let (a, pid_a, tid_a) = Family::join_prefix(run().as_fd(), secs()).unwrap();
    assert_eq!((pid_a, tid_a), (8, 12), "a fresh region starts at D40's ids");
    assert!(!sections.join("stale").exists(), "the initialiser empties run/sections");
    std::fs::write(sections.join("in-use"), b"x").unwrap();
    let (b, pid_b, tid_b) = Family::join_prefix(run().as_fd(), secs()).unwrap();
    assert_eq!((pid_b, tid_b), (16, 20), "the next root gets the next ids");
    assert_ne!(a.member(), b.member());
    assert!(sections.join("in-use").exists(), "joining an existing region removes nothing");

    // A damaged header while members live: refused, never repaired.
    let objects = std::fs::OpenOptions::new().read(true).write(true).open(dir.join("objects")).unwrap();
    let mut version = [0u8; 4];
    objects.read_exact_at(&mut version, 8).unwrap();
    objects.write_all_at(&[0xFF; 4], 8).unwrap();
    assert_eq!(Family::join_prefix(run().as_fd(), secs()).err(), Some(nt_types::NtStatus::DEVICE_NOT_READY));

    // Nobody alive: made again, ids from the start, run/sections emptied.
    // Dropping a member inside a running process can leave its liveness
    // description open for a moment in a child another test of this binary
    // is forking (until that child's exec closes it); a real member's
    // descriptions all close with its process. So the join may need a
    // second look.
    drop((a, b));
    let start = Instant::now();
    let (c, pid_c, _) = loop {
        match Family::join_prefix(run().as_fd(), secs()) {
            Ok(r) => break r,
            Err(_) if start.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => panic!("join after every member left: {e:?}"),
        }
    };
    assert_eq!(pid_c, 8);
    assert!(!sections.join("in-use").exists());
    // Another layout of the right size, in use: refused too.
    objects.write_all_at(&[0xFF; 4], 8).unwrap();
    assert_eq!(Family::join_prefix(run().as_fd(), secs()).err(), Some(nt_types::NtStatus::DEVICE_NOT_READY));
    objects.write_all_at(&version, 8).unwrap();
    let (d, pid_d, _) = Family::join_prefix(run().as_fd(), secs()).unwrap();
    assert_eq!(pid_d, 16, "the header is whole again: joined");
    drop((c, d));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A root that takes the slot of a 32-bit process is not one itself (D1220).
#[test]
fn a_roots_slot_does_not_keep_the_last_members_32_bit_mark() {
    let dir = std::env::temp_dir().join(format!("minwine-region-mark-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let join = || Family::join_prefix(OwnedFd::from(std::fs::File::open(&dir).unwrap()).as_fd(), None).unwrap();
    let (a, pid_a, _) = join();
    let (b, pid_b, _) = join();
    b.set_wow64_peb(0x7FFD_E000);
    assert_eq!(a.wow64_peb_of_pid(pid_b), 0x7FFD_E000);
    let slot = b.member();
    drop(b);
    // As above, `b` can seem alive for a moment more: then another slot is
    // taken, and tried again.
    let start = Instant::now();
    let (c, pid_c) = loop {
        let (c, pid, _) = join();
        if c.member() == slot || start.elapsed() > Duration::from_secs(5) {
            break (c, pid);
        }
        drop(c);
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(c.member(), slot);
    assert_eq!((a.wow64_peb_of_pid(pid_c), a.wow64_peb_of_pid(pid_a)), (0, 0));
    drop((a, c));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A lock held too long is reported once, naming its holder, and the waiter
/// still gets it when it is released (D537).
#[test]
fn a_long_lock_wait_is_reported_with_its_holder() {
    use std::sync::Mutex;
    let dir = std::env::temp_dir().join(format!("minwine-region-lock-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let run = || OwnedFd::from(std::fs::File::open(&dir).unwrap());
    let (a, _, _) = Family::join_prefix(run().as_fd(), None).unwrap();
    let (b, _, _) = Family::join_prefix(run().as_fd(), None).unwrap();
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = seen.clone();
    b.set_reporter(nt_layer::family::Reporter(Box::new(move |m| sink.lock().unwrap().push(m.to_string()))));
    let held = a.lock();
    std::thread::scope(|s| {
        let waiter = s.spawn(|| {
            let _g = b.lock();
        });
        let start = Instant::now();
        while seen.lock().unwrap().is_empty() && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(50));
        }
        drop(held);
        waiter.join().unwrap();
    });
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert!(seen[0].contains(&format!("host process {}", std::process::id())), "{}", seen[0]);
    drop((a, b));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The role of `members_killed_at_random_leave_a_consistent_region`: an
/// independent root of the region in `DIR` that takes the lock again and
/// again, sometimes holding it for a while, creating objects and dropping
/// most of them, until it is killed.
#[test]
fn region_churn_member() {
    if role().as_deref() != Some("region-churn") {
        return;
    }
    let dir = PathBuf::from(std::env::var(DIR).unwrap());
    let run = OwnedFd::from(std::fs::File::open(&dir).unwrap());
    let (f, _, _) = Family::join_prefix(run.as_fd(), None).unwrap();
    let state = nt_layer::family::ObjState::Event { manual: true, signaled: false };
    let mut n = 0u64;
    loop {
        let g = f.lock();
        let id = f.create_object(&g, state).unwrap();
        if n.is_multiple_of(3) {
            // Killed here, the lock is held: the next taker recovers it.
            std::thread::sleep(Duration::from_micros(500));
        }
        if !n.is_multiple_of(7) {
            f.release_with(&g, id);
        }
        drop(g);
        std::thread::sleep(Duration::from_micros(200));
        n = n.wrapping_add(1);
    }
}

/// Members killed at random, often while holding the region's lock: the
/// next lock recovers it, the sweep drops every reference and slot of the
/// dead, and the region is as before (D272, D537).
#[test]
fn members_killed_at_random_leave_a_consistent_region() {
    if role().is_some() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("minwine-region-kill-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let run = OwnedFd::from(std::fs::File::open(&dir).unwrap());
    let (me, _, _) = Family::join_prefix(run.as_fd(), None).unwrap();
    let baseline = me.objects_in_use();
    let live = |f: &Family| {
        (0..nt_layer::family::MEMBER_CAP as u32).filter(|&i| matches!(f.member_info(i), Some((_, true)))).count()
    };
    // A small deterministic generator for the kill times.
    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for _round in 0..12 {
        let mut kids: Vec<Child> = (0..4)
            .map(|_| {
                Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "region_churn_member", "--nocapture", "--test-threads=1"])
                    .env(ROLE, "region-churn")
                    .env(DIR, &dir)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap()
            })
            .collect();
        // Let them all join and churn, then kill each at its own random
        // moment.
        let start = Instant::now();
        while live(&me) < 5 {
            assert!(start.elapsed() < Duration::from_secs(20), "the members did not join");
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(10));
        for k in &mut kids {
            std::thread::sleep(Duration::from_micros(next() % 3000));
            let _ = k.kill();
            let _ = k.wait();
        }
        me.sweep();
        assert_eq!(live(&me), 1, "only this member is left");
        assert_eq!(me.objects_in_use(), baseline, "every reference of the dead was dropped");
    }
    // The region still works: a new member joins and gets a slot.
    let (other, _, _) = Family::join_prefix(run.as_fd(), None).unwrap();
    assert_eq!(live(&me), 2);
    drop(other);
    drop(me);
    let _ = std::fs::remove_dir_all(&dir);
}
