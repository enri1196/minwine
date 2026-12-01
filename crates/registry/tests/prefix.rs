//! The registry store across real, independent processes of one prefix
//! (M9 Task 18, D304): this test binary re-executes itself as other
//! processes, each opening the store on its own, as other `minwine run`
//! roots would. The processes meet only through `<prefix>/registry/`.
//!
//! The roles do nothing unless `MINWINE_REG_ROLE` names them. The last test
//! decodes the files with a reader written from `docs/registry.md`, not
//! with the crate's own.

use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use registry::testing::{self, CrashPoint};
use registry::{HiveKind, ROOT, Store, utf16};

const ROLE: &str = "MINWINE_REG_ROLE";
const PREFIX: &str = "MINWINE_REG_PREFIX";
const ARG: &str = "MINWINE_REG_ARG";

fn scratch(name: &str) -> PathBuf {
    let base = std::env::var_os("TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let p = base.join(format!("minwine-registry-it-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn spawn(role: &str, prefix: &Path, arg: &str) -> std::process::Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "role", "--nocapture", "--test-threads=1"])
        .env(ROLE, role)
        .env(PREFIX, prefix)
        .env(ARG, arg)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap()
}

fn u(s: &str) -> Vec<u16> {
    utf16(s)
}

fn get(s: &Store, kind: HiveKind, key: &str, name: &str) -> Option<Vec<u8>> {
    let k = u(key);
    s.hive(kind)
        .read(|t| {
            let id = t.lookup(ROOT, &[&k])?;
            t.key(id)?.value(&u(name)).map(|v| v.data.clone())
        })
        .unwrap()
}

fn set(s: &Store, kind: HiveKind, key: &str, name: &str, data: &[u8]) {
    s.hive(kind)
        .write(|t| {
            let (id, _) = t.create_key(ROOT, &u(key), None, 0)?;
            t.set_value(id, &u(name), 3, data)
        })
        .unwrap();
}

/// Add one to `Counter\n` of the machine hive: a read-modify-write inside
/// one commit.
fn increment(s: &Store) -> u32 {
    s.hive(HiveKind::Machine)
        .write(|t| {
            let (k, _) = t.create_key(ROOT, &u("Counter"), None, 0)?;
            let n = t
                .tree()
                .key(k)
                .and_then(|k| k.value(&u("n")))
                .map_or(0, |v| u32::from_le_bytes(v.data[..4].try_into().unwrap()));
            t.set_value(k, &u("n"), 4, &(n + 1).to_le_bytes())?;
            Ok(n + 1)
        })
        .unwrap()
}

fn counter(s: &Store) -> u32 {
    get(s, HiveKind::Machine, "Counter", "n").map_or(0, |d| u32::from_le_bytes(d[..4].try_into().unwrap()))
}

#[test]
fn role() {
    let Ok(role) = std::env::var(ROLE) else { return };
    let prefix = PathBuf::from(std::env::var_os(PREFIX).unwrap());
    let arg = std::env::var(ARG).unwrap_or_default();
    match role.as_str() {
        // `arg` increments, with a small checkpoint threshold so that the
        // writers check out under each other.
        "count" => {
            testing::set_checkpoint_min(8192);
            let s = Store::open(&prefix, "it").unwrap();
            let tag = std::process::id();
            for i in 0..arg.parse::<u32>().unwrap() {
                increment(&s);
                set(&s, HiveKind::User, "Each", &format!("{tag}-{i}"), &i.to_le_bytes());
            }
        }
        "read" => {
            let s = Store::open(&prefix, "it").unwrap();
            let each = s
                .hive(HiveKind::User)
                .read(|t| t.lookup(ROOT, &[&u("Each")]).map_or(0, |id| t.key(id).unwrap().values().len()))
                .unwrap();
            println!("counter={} each={each} sid={}", counter(&s), s.sid());
        }
        "loop" => {
            let s = Store::open(&prefix, "it").unwrap();
            loop {
                increment(&s);
            }
        }
        point => {
            let p = match point {
                "MidAppend" => CrashPoint::MidAppend,
                "AfterAppend" => CrashPoint::AfterAppend,
                "CheckpointTmp" => CrashPoint::CheckpointTmp,
                "CheckpointRenamed" => CrashPoint::CheckpointRenamed,
                "CheckpointLogTmp" => CrashPoint::CheckpointLogTmp,
                "CreateHalfway" => {
                    testing::crash_at(CrashPoint::CreateHalfway);
                    let _ = Store::open(&prefix, "it");
                    unreachable!("the crash point aborts");
                }
                other => panic!("unknown role {other}"),
            };
            let s = Store::open(&prefix, "it").unwrap();
            if arg == "checkpoint" {
                set(&s, HiveKind::User, "K", "crashed", &[1]);
                testing::crash_at(p);
                s.hive(HiveKind::User).write_checkpoint().unwrap();
            } else {
                testing::crash_at(p);
                set(&s, HiveKind::User, "K", "crashed", &[1]);
            }
            unreachable!("the crash point aborts");
        }
    }
}

#[test]
fn independent_writers_lose_no_update_and_another_process_reads_them() {
    if std::env::var(ROLE).is_ok() {
        return;
    }
    // Enough commits for the machine journal to outgrow its checkpoint,
    // which holds the seeds (the CNG configuration of level 10 included).
    const N: u32 = 1000;
    let p = scratch("writers");
    let here = Store::open(&p, "it").unwrap();
    let kids: Vec<_> = (0..2).map(|_| spawn("count", &p, &N.to_string())).collect();
    for _ in 0..N {
        increment(&here);
    }
    for mut k in kids {
        assert!(k.wait().unwrap().success());
    }
    assert_eq!(counter(&here), 3 * N, "every read-modify-write kept");
    let log = std::fs::read(Store::dir(&p).join("machine.log")).unwrap();
    let base = u64::from_le_bytes(log[32..40].try_into().unwrap());
    assert!(base > 0, "the writers checked out under each other (journal base {base})");
    let out = spawn("read", &p, "").wait_with_output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains(&format!("counter={} each={} sid={}", 3 * N, 2 * N, here.sid())), "{text}");
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn every_crash_point_leaves_a_store_the_next_process_repairs() {
    if std::env::var(ROLE).is_ok() {
        return;
    }
    let cases = [
        ("MidAppend", "", false),
        ("AfterAppend", "", true),
        ("CheckpointTmp", "checkpoint", true),
        ("CheckpointRenamed", "checkpoint", true),
        ("CheckpointLogTmp", "checkpoint", true),
    ];
    for (point, arg, kept) in cases {
        let p = scratch(point);
        {
            let s = Store::open(&p, "it").unwrap();
            set(&s, HiveKind::User, "K", "before", &[7]);
        }
        let log = Store::dir(&p).join("user.log");
        let len_before = std::fs::metadata(&log).unwrap().len();
        let status = spawn(point, &p, arg).wait().unwrap();
        assert_eq!(status.signal(), Some(libc_sigabrt()), "{point}: the child aborted at its point");
        let s = Store::open(&p, "it").unwrap();
        assert_eq!(get(&s, HiveKind::User, "K", "before"), Some(vec![7]), "{point}");
        assert_eq!(get(&s, HiveKind::User, "K", "crashed").is_some(), kept, "{point}");
        if point == "MidAppend" {
            assert_eq!(std::fs::metadata(&log).unwrap().len(), len_before, "the torn record was cut");
        }
        for tmp in ["user.hive.tmp", "user.log.tmp"] {
            assert!(!Store::dir(&p).join(tmp).exists(), "{point}: {tmp} left");
        }
        set(&s, HiveKind::User, "K", "after", &[8]);
        drop(s);
        let again = Store::open(&p, "it").unwrap();
        assert_eq!(get(&again, HiveKind::User, "K", "after"), Some(vec![8]), "{point}");
        let _ = std::fs::remove_dir_all(p);
    }
    // Creation stopped halfway: the next process creates the store again.
    let p = scratch("CreateHalfway");
    let status = spawn("CreateHalfway", &p, "").wait().unwrap();
    assert_eq!(status.signal(), Some(libc_sigabrt()));
    let dir = Store::dir(&p);
    assert!(dir.join("user.hive").exists() && !dir.join("machine.hive").exists());
    let s = Store::open(&p, "it").unwrap();
    assert!(s.sid().starts_with("S-1-5-21-"));
    assert!(get(&s, HiveKind::User, "Software", "anything").is_none());
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn a_process_that_caught_up_between_a_checkpoint_s_renames_loses_no_commit() {
    if std::env::var(ROLE).is_ok() {
        return;
    }
    for point in ["CheckpointRenamed", "CheckpointLogTmp"] {
        let p = scratch(&format!("stale-{point}"));
        let s = Store::open(&p, "it").unwrap();
        set(&s, HiveKind::User, "K", "before", &[7]);
        let status = spawn(point, &p, "checkpoint").wait().unwrap();
        assert_eq!(status.signal(), Some(libc_sigabrt()), "{point}: the child aborted at its point");
        // `s` catches up without the write lock: the new checkpoint with
        // the old journal. Its next commit must not go to that journal.
        assert_eq!(get(&s, HiveKind::User, "K", "crashed"), Some(vec![1]), "{point}");
        set(&s, HiveKind::User, "K", "after", &[8]);
        assert_eq!(get(&s, HiveKind::User, "K", "after"), Some(vec![8]), "{point}");
        drop(s);
        let again = Store::open(&p, "it").unwrap();
        assert_eq!(get(&again, HiveKind::User, "K", "after"), Some(vec![8]), "{point}: the commit was kept");
        assert_eq!(get(&again, HiveKind::User, "K", "crashed"), Some(vec![1]), "{point}");
        let _ = std::fs::remove_dir_all(p);
    }
}

fn libc_sigabrt() -> i32 {
    6
}

#[test]
fn a_writer_killed_at_any_moment_leaves_no_lock_and_no_lost_commit() {
    if std::env::var(ROLE).is_ok() {
        return;
    }
    let p = scratch("killed");
    let here = Store::open(&p, "it").unwrap();
    for round in 0..3 {
        let mut kid = spawn("loop", &p, "");
        let start = counter(&here);
        let t = Instant::now();
        while counter(&here) < start + 50 + round * 37 {
            assert!(t.elapsed() < Duration::from_secs(60), "the writer makes progress");
            std::thread::sleep(Duration::from_millis(1));
        }
        kid.kill().unwrap(); // SIGKILL, wherever it is
        assert_eq!(kid.wait().unwrap().signal(), Some(9));
        // The kernel dropped its lock; its last whole record counts.
        let before = counter(&here);
        let after = increment(&here);
        assert!(after > before, "round {round}: {before} -> {after}");
        let other = Store::open(&p, "it").unwrap();
        assert_eq!(counter(&other), after);
    }
    let _ = std::fs::remove_dir_all(p);
}

// ------------------------------------------------- an independent reader

/// CRC-32C computed bit by bit, as `docs/registry.md` defines it.
fn crc(bytes: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in bytes {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 == 1 { (c >> 1) ^ 0x82F6_3B78 } else { c >> 1 };
        }
    }
    !c
}

struct Cur<'a>(&'a [u8], usize);

impl Cur<'_> {
    fn take(&mut self, n: usize) -> &[u8] {
        let s = &self.0[self.1..self.1 + n];
        self.1 += n;
        s
    }
    fn u8(&mut self) -> u8 {
        self.take(1)[0]
    }
    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.take(4).try_into().unwrap())
    }
    fn u64(&mut self) -> u64 {
        u64::from_le_bytes(self.take(8).try_into().unwrap())
    }
    fn s16(&mut self) -> Vec<u16> {
        let n = u16::from_le_bytes(self.take(2).try_into().unwrap()) as usize;
        self.take(2 * n).chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
    }
    fn b32(&mut self) -> Vec<u8> {
        let n = self.u32() as usize;
        self.take(n).to_vec()
    }
}

/// (key id, value name, type, data) of every "set value" in a journal.
/// A value found on disk: (key id or key name, value name, type, data).
type Found<K> = (K, Vec<u16>, u32, Vec<u8>);

fn journal_values(log: &[u8]) -> (u64, Vec<Found<u64>>) {
    assert_eq!(&log[0..8], b"MWREGLOG");
    assert_eq!(crc(&log[..60]), u32::from_le_bytes(log[60..64].try_into().unwrap()));
    let durable = u64::from_le_bytes(log[40..48].try_into().unwrap());
    let mut out = Vec::new();
    let mut off = 64;
    let mut last_seq = u64::from_le_bytes(log[32..40].try_into().unwrap());
    while off < log.len() {
        let len = u32::from_le_bytes(log[off..off + 4].try_into().unwrap()) as usize;
        let rec = &log[off..off + len];
        assert_eq!(crc(&rec[8..]), u32::from_le_bytes(rec[4..8].try_into().unwrap()));
        let mut c = Cur(rec, 8);
        let seq = c.u64();
        assert_eq!(seq, last_seq + 1);
        last_seq = seq;
        c.take(16 + 8);
        for _ in 0..c.u32() {
            match c.u8() {
                1 => {
                    c.u64();
                    c.u64();
                    c.u32();
                    c.s16();
                    if c.u8() == 1 {
                        c.s16();
                    }
                }
                4 => {
                    let key = c.u64();
                    let name = c.s16();
                    let ty = c.u32();
                    out.push((key, name, ty, c.b32()));
                }
                t => panic!("an operation this test did not make: {t}"),
            }
        }
        assert_eq!(c.1, len);
        off += len;
    }
    (durable, out)
}

/// (key name, value name, type, data) of every value in a checkpoint, and
/// its identity.
fn checkpoint_values(b: &[u8]) -> (String, Vec<Found<Vec<u16>>>) {
    assert_eq!(&b[0..8], b"MWREGHIV");
    let n = b.len();
    assert_eq!(crc(&b[..n - 4]), u32::from_le_bytes(b[n - 4..].try_into().unwrap()));
    let mut c = Cur(&b[..n - 4], 8);
    assert_eq!(c.u32(), 2, "version 2 (D305)");
    c.u32();
    c.take(16);
    c.u64();
    c.u64();
    c.take(16);
    c.u32();
    let keys = c.u32();
    let identity = String::from_utf16(&c.s16()).unwrap();
    let mut out = Vec::new();
    for _ in 0..keys {
        c.u64();
        c.u64();
        c.u32();
        c.take(16);
        c.u64();
        c.u32(); // user flags
        c.u32(); // control flags
        for _ in 0..4 {
            c.u32(); // high-water marks
        }
        let name = c.s16();
        if c.u8() == 1 {
            c.s16();
        }
        if c.u8() == 1 {
            c.b32();
        }
        for _ in 0..c.u32() {
            let vn = c.s16();
            let ty = c.u32();
            out.push((name.clone(), vn, ty, c.b32()));
        }
    }
    assert_eq!(c.1, n - 4, "nothing after the last key");
    (identity, out)
}

#[test]
fn the_files_hold_exactly_the_documented_bytes() {
    if std::env::var(ROLE).is_ok() {
        return;
    }
    let p = scratch("ondisk");
    let s = Store::open(&p, "it").unwrap();
    let multi: Vec<u8> = "one\0two\0\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let name = u("Wert ✓ 😀");
    s.hive(HiveKind::User)
        .write(|t| {
            let (k, _) = t.create_key(ROOT, &u("Inspect"), None, 0)?;
            t.set_value(k, &name, 7, &multi)?; // REG_MULTI_SZ
            t.set_value(k, &[], 1, &[b'x', 0, 0, 0])
        })
        .unwrap();
    s.hive(HiveKind::User).flush().unwrap();
    let dir = Store::dir(&p);
    let log = std::fs::read(dir.join("user.log")).unwrap();
    let (durable, values) = journal_values(&log);
    assert_eq!(durable, log.len() as u64, "the flush recorded the durable length");
    assert_eq!(values.len(), 2);
    assert_eq!((&values[0].1, values[0].2, &values[0].3), (&name, 7, &multi));
    assert_eq!((values[1].1.is_empty(), values[1].2, &values[1].3[..]), (true, 1, &[b'x', 0, 0, 0][..]));
    // After a checkpoint the same values are in the checkpoint file.
    s.hive(HiveKind::User).write_checkpoint().unwrap();
    let (identity, values) = checkpoint_values(&std::fs::read(dir.join("user.hive")).unwrap());
    assert_eq!(identity, format!(r"\REGISTRY\USER\{}", s.sid()));
    assert!(values.contains(&(u("Inspect"), name.clone(), 7, multi.clone())));
    assert!(values.contains(&(u("Classes"), u("SymbolicLinkValue"), 6, {
        format!(r"\REGISTRY\USER\{}_Classes", s.sid()).encode_utf16().flat_map(u16::to_le_bytes).collect()
    })));
    let (_, values) = journal_values(&std::fs::read(dir.join("user.log")).unwrap());
    assert!(values.is_empty(), "the new journal holds no record");
    let (identity, machine) = checkpoint_values(&std::fs::read(dir.join("machine.hive")).unwrap());
    assert_eq!(identity, r"\REGISTRY\MACHINE");
    assert!(machine.contains(&(u("CurrentVersion"), u("CurrentBuildNumber"), 1, {
        "26100\0".encode_utf16().flat_map(u16::to_le_bytes).collect()
    })));
    let shared = std::fs::read(dir.join("shared")).unwrap();
    assert_eq!(&shared[0..8], b"MWREGSHM");
    assert_eq!(&shared[16..32], &registry::boot_id().unwrap());
    let _ = std::fs::remove_dir_all(p);
}
