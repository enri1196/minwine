//! Shared by the CLI tests: hand-assembled guests in `min.exe`, the
//! minimal System32, and finding the guest child of a running broker.
#![allow(dead_code)]

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

/// The two gateways (D66): every CLI test runs under both.
pub const GATEWAYS: [&str; 2] = ["--gateway=inproc", "--gateway=ring"];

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

/// `minwine run --unsandboxed <gateway> --system32 <minimal>`; the caller
/// adds the exe and its arguments.
pub fn minwine(gateway: &str) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_minwine"));
    c.args(["run", "--unsandboxed", gateway, "--system32"]).arg(system32());
    c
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

/// The guest child of the broker `pid`, once it runs `minwine __guest`.
pub fn guest_pid(broker: u32) -> u32 {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let children = std::fs::read_to_string(format!("/proc/{broker}/task/{broker}/children")).unwrap_or_default();
        for pid in children.split_whitespace().filter_map(|p| p.parse::<u32>().ok()) {
            let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
            if cmdline.split(|&b| b == 0).any(|a| a == b"__guest") {
                return pid;
            }
        }
        assert!(Instant::now() < deadline, "no guest child of {broker}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Kills the broker if a test fails half-way; its guest child follows
/// (`PR_SET_PDEATHSIG`).
pub struct KillOnDrop(pub std::process::Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
