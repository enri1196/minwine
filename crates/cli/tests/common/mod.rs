//! Shared by the CLI tests: hand-assembled guests in `min.exe`, the
//! minimal System32 and bounded process supervision.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures").join(name)
}

fn u32_at(b: &[u8], o: usize) -> usize {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize
}

/// `min.exe` with `code` at its entry point (the start of `.text`), and
/// `.text`'s VirtualSize grown to its raw size so all of `code` is mapped.
pub fn min_with_code(code: &[u8]) -> Vec<u8> {
    let mut exe = std::fs::read(fixture("min.exe")).unwrap();
    let opt = u32_at(&exe, 0x3C) + 24;
    let text = opt + 240; // the first section header
    assert_eq!(&exe[text..text + 5], b".text");
    let (raw_size, raw_off) = (u32_at(&exe, text + 16), u32_at(&exe, text + 20));
    assert!(code.len() <= raw_size);
    exe[text + 8..text + 12].copy_from_slice(&(raw_size as u32).to_le_bytes());
    exe[raw_off..raw_off + code.len()].copy_from_slice(code);
    exe
}

/// Write `exe` to a scratch file named `name`; returns its path.
pub fn scratch_exe(name: &str, exe: &[u8]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("run-{name}"));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, exe).unwrap();
    path
}

/// A System32 directory with only the minimal ntdll in it.
pub fn system32() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("system32-min");
    std::fs::create_dir_all(&dir).unwrap();
    // Tests run in parallel: copy under a unique name and rename, so no run
    // ever reads a half-written DLL.
    let tmp = dir.join(format!("ntdll.{}.{:?}.tmp", std::process::id(), std::thread::current().id()));
    std::fs::copy(fixture("ntdll_min.dll"), &tmp).unwrap();
    std::fs::rename(&tmp, dir.join("ntdll.dll")).unwrap();
    dir
}

/// A copy of the binary laid out as an installation in a folder of its own
/// named `name`: `bin/minwine`, `lib/` with the FFmpeg libraries (D1004) and
/// `guest/system32` (D1084) with `dlls` alone, each with these bytes; `None`:
/// no such folder. Returns the binary: a hard link, whose own path
/// `/proc/self/exe` names. The next run replaces the folder: one named by the
/// process would keep every build's binary on disk.
pub fn installed(name: &str, dlls: Option<&[(&str, Vec<u8>)]>) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("installed-{name}"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("bin")).unwrap();
    let bin = root.join("bin/minwine");
    let built = env!("CARGO_BIN_EXE_minwine");
    std::fs::hard_link(built, &bin).or_else(|_| std::fs::copy(built, &bin).map(drop)).unwrap();
    std::os::unix::fs::symlink(Path::new(env!("FFMPEG_DIR")).join("lib"), root.join("lib")).unwrap();
    if let Some(dlls) = dlls {
        let dir = root.join("guest/system32");
        std::fs::create_dir_all(&dir).unwrap();
        for (dll, bytes) in dlls {
            std::fs::write(dir.join(dll), bytes).unwrap();
        }
    }
    bin
}

/// `minwine run --system32 <minimal>` in the shared [`test_prefix`]; the
/// caller adds the exe and its arguments.
pub fn minwine() -> Command {
    minwine_in(&test_prefix())
}

/// [`minwine`] in `prefix`.
pub fn minwine_in(prefix: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_minwine"));
    c.env("HOME", empty_home());
    c.args(["run", "--prefix"]).arg(prefix).arg("--system32").arg(system32());
    c
}

/// The `HOME` of every run in a test prefix: nothing is installed there. With
/// the user's own, an installed FSR 4 provider (D1022) is linked into the
/// prefix by whichever run comes first, which says so on its stderr.
pub fn empty_home() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("empty-home");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `jmp $`: a guest that computes forever without calling the broker.
pub const SPIN: [u8; 2] = [0xEB, 0xFE];

/// `NtReadFile(STD_INPUT, ..., 16 bytes)` through the gate, then return
/// 0x33: a guest blocked in the broker until stdin has data or ends.
#[rustfmt::skip]
pub const READ_STDIN: [u8; 140] = [
    0x48, 0x81, 0xec, 0xd8, 0x00, 0x00, 0x00, 0xc7, 0x44, 0x24, 0x20, 0x03, 0x00, 0x00, 0x00, 0xc7,
    0x44, 0x24, 0x24, 0x09, 0x00, 0x00, 0x00, 0x48, 0xc7, 0x44, 0x24, 0x28, 0x04, 0x00, 0x00, 0x00,
    0x48, 0xc7, 0x44, 0x24, 0x30, 0x00, 0x00, 0x00, 0x00, 0x48, 0xc7, 0x44, 0x24, 0x38, 0x00, 0x00,
    0x00, 0x00, 0x48, 0xc7, 0x44, 0x24, 0x40, 0x00, 0x00, 0x00, 0x00, 0x48, 0x8d, 0x84, 0x24, 0xb0,
    0x00, 0x00, 0x00, 0x48, 0x89, 0x44, 0x24, 0x48, 0x48, 0x8d, 0x84, 0x24, 0xc0, 0x00, 0x00, 0x00,
    0x48, 0x89, 0x44, 0x24, 0x50, 0x48, 0xc7, 0x44, 0x24, 0x58, 0x10, 0x00, 0x00, 0x00, 0x48, 0xc7,
    0x44, 0x24, 0x60, 0x00, 0x00, 0x00, 0x00, 0x48, 0xc7, 0x44, 0x24, 0x68, 0x00, 0x00, 0x00, 0x00,
    0x48, 0x8d, 0x4c, 0x24, 0x20, 0x48, 0x8b, 0x04, 0x25, 0x00, 0x00, 0xfd, 0x7f, 0xff, 0xd0, 0xb8,
    0x33, 0x00, 0x00, 0x00, 0x48, 0x81, 0xc4, 0xd8, 0x00, 0x00, 0x00, 0xc3,
];

/// The children of process `pid` (its main thread's).
pub fn children_of(pid: u32) -> Vec<u32> {
    let list = std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")).unwrap_or_default();
    list.split_whitespace().filter_map(|p| p.parse().ok()).collect()
}

/// Wait until the runtime has started its guest and clock host threads in
/// the root, `minwine run`'s one child (D841); returns the root's pid.
/// This also proves the launcher has exec'd the actual minwine process.
pub fn wait_started(child: &mut std::process::Child) -> u32 {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(child.try_wait().unwrap().is_none(), "minwine exited before startup");
        if let [root] = children_of(child.id())[..] {
            let tasks = std::fs::read_dir(format!("/proc/{root}/task")).map_or(0, |d| d.count());
            if tasks >= 3 {
                return root;
            }
        }
        assert!(Instant::now() < deadline, "minwine never started its guest threads");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Kills and reaps minwine if a test fails half-way.
pub struct KillOnDrop(pub std::process::Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Persistent but runner-owned, never the user's default prefix.
pub fn test_prefix() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("cli-prefix-{}", std::process::id()))
}

/// A prefix only the calling test uses, removed first. Its first run makes
/// its object region afresh (D537), so ids start at 8 whatever other tests
/// run meanwhile: the region keeps counting across every root that joins
/// it, live or gone, and [`test_prefix`] is shared by the whole binary.
pub fn own_prefix(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("cli-prefix-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    p
}
