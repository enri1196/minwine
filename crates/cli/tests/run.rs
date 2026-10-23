//! End-to-end `minwine run --unsandboxed` on small images (M2 to M5), under
//! both gateways (D66). Each run is its own process, so the fixed guest
//! addresses never collide.
//!
//! The images are `tests/fixtures/min.exe` with its `.text` replaced by the
//! hand-assembled code below, and `C:\Windows\System32` holds only
//! `tests/fixtures/ntdll_min.dll` as `ntdll.dll`, so the host CI job needs
//! no llvm-mingw. The compiled programs in `tests/guest-progs/` run against
//! the real guest DLLs in the guest job (`cargo xtask conformance`).

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use common::{GATEWAYS, KillOnDrop, fixture, guest_pid, min_with_code, minwine, scratch_exe};

/// Run `path` under `gateway`.
fn run_with(gateway: &str, path: &Path, args: &[&str]) -> Output {
    minwine(gateway).arg(path).args(args).output().unwrap()
}

/// Run `path` under each gateway.
fn run_path(path: &Path, args: &[&str]) -> Vec<(&'static str, Output)> {
    GATEWAYS.iter().map(|&g| (g, run_with(g, path, args))).collect()
}

/// Write `exe` to a scratch file named `name` and run it under each
/// gateway.
fn run_bytes(name: &str, exe: &[u8], args: &[&str]) -> Vec<(&'static str, Output)> {
    run_path(&scratch_exe(name, exe), args)
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn entry_point_return_value_is_the_exit_code() {
    // min.exe's entry returns sizeof "minwine fixture" == 16.
    for (g, o) in run_path(&fixture("min.exe"), &["ignored", "args"]) {
        assert_eq!(o.status.code(), Some(16), "{g}: {}", stderr(&o));
        assert!(o.stdout.is_empty());
        assert_eq!(stderr(&o), "minwine: WARNING: running without a sandbox\n", "{g}");
    }
}

#[test]
fn teb_peb_and_stack_are_consistent() {
    #[rustfmt::skip]
    let code = [
        0x65, 0x48, 0x8B, 0x04, 0x25, 0x30, 0, 0, 0, // mov rax, gs:[0x30]      ; TEB
        0x48, 0x3B, 0x40, 0x30,                      // cmp rax, [rax+0x30]     ; NtTib.Self
        0x75, 0x1D,                                  // jne fail
        0x65, 0x48, 0x8B, 0x14, 0x25, 0x60, 0, 0, 0, // mov rdx, gs:[0x60]      ; PEB
        0x48, 0x39, 0xCA,                            // cmp rdx, rcx            ; the entry's argument
        0x75, 0x0F,                                  // jne fail
        0x48, 0x3B, 0x60, 0x08,                      // cmp rsp, [rax+0x08]     ; StackBase
        0x73, 0x09,                                  // jae fail
        0x48, 0x3B, 0x60, 0x10,                      // cmp rsp, [rax+0x10]     ; StackLimit
        0x72, 0x03,                                  // jb fail
        0x31, 0xC0,                                  // xor eax, eax
        0xC3,                                        // ret
        0xB8, 0x01, 0, 0, 0,                         // fail: mov eax, 1
        0xC3,                                        // ret
    ];
    for (g, o) in run_bytes("teb.exe", &min_with_code(&code), &[]) {
        assert_eq!(o.status.code(), Some(0), "{g}: {}", stderr(&o));
    }
}

#[test]
fn client_ids_are_synthetic() {
    #[rustfmt::skip]
    let code = [
        0x65, 0x48, 0x8B, 0x04, 0x25, 0x40, 0, 0, 0, // mov rax, gs:[0x40]      ; ClientId.UniqueProcess
        0x65, 0x48, 0x03, 0x04, 0x25, 0x48, 0, 0, 0, // add rax, gs:[0x48]      ; ClientId.UniqueThread
        0xC3,                                        // ret
    ];
    // Process 8 plus main thread 12, whatever the host pid is.
    for (g, o) in run_bytes("cid.exe", &min_with_code(&code), &[]) {
        assert_eq!(o.status.code(), Some(20), "{g}: {}", stderr(&o));
    }
}

#[test]
fn null_dereference_exits_with_access_violation() {
    // xor eax, eax; mov eax, [rax]; ret
    for (g, o) in run_bytes("null.exe", &min_with_code(&[0x31, 0xC0, 0x8B, 0x00, 0xC3]), &[]) {
        // 0xC0000005; Linux keeps the low 8 bits, as the oracle records them.
        assert_eq!(o.status.code(), Some(0x05), "{g}: {}", stderr(&o));
        let e = stderr(&o);
        assert!(e.contains("minwine: unhandled SIGSEGV at rip=0x140001002, fault address 0x0"), "{g}: {e}");
        assert!(e.contains("exiting with 0xC0000005"), "{g}: {e}");
    }
}

#[test]
fn illegal_instruction_and_divide_by_zero() {
    // ud2
    for (g, o) in run_bytes("ud2.exe", &min_with_code(&[0x0F, 0x0B]), &[]) {
        assert_eq!(o.status.code(), Some(0x1D), "{g}: {}", stderr(&o));
        assert!(stderr(&o).contains("SIGILL"), "{g}");
    }
    // xor ecx, ecx; xor edx, edx; mov eax, 1; div ecx
    let div0 = min_with_code(&[0x31, 0xC9, 0x31, 0xD2, 0xB8, 1, 0, 0, 0, 0xF7, 0xF1, 0xC3]);
    for (g, o) in run_bytes("div0.exe", &div0, &[]) {
        assert_eq!(o.status.code(), Some(0x94), "{g}: {}", stderr(&o));
        assert!(stderr(&o).contains("exiting with 0xC0000094"), "{g}");
    }
}

#[test]
fn writing_to_code_faults() {
    // lea rax, [rip]; mov byte [rax], 0xC3; ret   (.text is read-execute)
    let code = [0x48, 0x8D, 0x05, 0, 0, 0, 0, 0xC6, 0x00, 0xC3, 0xC3];
    for (g, o) in run_bytes("wx.exe", &min_with_code(&code), &[]) {
        assert_eq!(o.status.code(), Some(0x05), "{g}: {}", stderr(&o));
    }
}

#[test]
fn images_that_cannot_run_are_refused_clearly() {
    // A TLS directory is loaded from M4; a malformed one is refused.
    let mut exe = std::fs::read(fixture("min.exe")).unwrap();
    let tls_dir = u32::from_le_bytes(exe[0x3C..0x40].try_into().unwrap()) as usize + 24 + 112 + 9 * 8;
    exe[tls_dir..tls_dir + 8].copy_from_slice(&[0x00, 0x20, 0, 0, 40, 0, 0, 0]);
    for (g, o) in run_bytes("tls.exe", &exe, &[]) {
        assert_eq!(o.status.code(), Some(1), "{g}");
        assert!(stderr(&o).contains("TLS directory"), "{g}: {}", stderr(&o));
    }

    // fixdll.dll is found next to the exe (C:\app, M4); the API set hosts
    // are not in this System32, and are no known DLLs either.
    for (g, o) in run_path(&fixture("fixexe.exe"), &[]) {
        assert_eq!(o.status.code(), Some(1), "{g}");
        assert!(stderr(&o).contains("kernel32.dll not found"), "{g}: {}", stderr(&o));
    }
}

#[test]
fn missing_imports_bind_to_thunks_that_fail_closed() {
    // tests/fixtures/thunk.exe imports user32.dll!MessageBoxA (a known DLL,
    // synthesized) and a function ntdll does not export; it starts, and its
    // call to MessageBoxA ends it with STATUS_NOT_IMPLEMENTED. The runtime's
    // messages reach the broker through MinwineLog under both gateways
    // (D66).
    for (g, o) in run_path(&fixture("thunk.exe"), &[]) {
        assert_eq!(o.status.code(), Some(0x02), "{g}: {}", stderr(&o));
        let e = stderr(&o);
        assert!(e.contains("minwine[guest]: user32.dll is not available; its functions fail closed\n"), "{g}: {e}");
        assert!(
            e.contains(
                "minwine[guest]: user32.dll!MessageBoxA is not implemented: terminating with STATUS_NOT_IMPLEMENTED\n"
            ),
            "{g}: {e}"
        );
    }
}

#[test]
fn a_guest_calls_the_broker_through_the_gate() {
    // NtWriteFile(STD_OUTPUT, ..., "hi\n") and NtTerminateProcess(-1, 42),
    // each as a RawCall on the guest stack, called through the gate page's
    // entry slot (tests/fixtures/README.md has the source).
    #[rustfmt::skip]
    let code = [
        0x48, 0x81, 0xec, 0xd8, 0x00, 0x00, 0x00, 0xc7, 0x44, 0x24, 0x20, 0x02, 0x00, 0x00, 0x00, 0xc7,
        0x44, 0x24, 0x24, 0x09, 0x00, 0x00, 0x00, 0x48, 0xc7, 0x44, 0x24, 0x28, 0x08, 0x00, 0x00, 0x00,
        0x48, 0xc7, 0x44, 0x24, 0x30, 0x00, 0x00, 0x00, 0x00, 0x48, 0xc7, 0x44, 0x24, 0x38, 0x00, 0x00,
        0x00, 0x00, 0x48, 0xc7, 0x44, 0x24, 0x40, 0x00, 0x00, 0x00, 0x00, 0x48, 0x8d, 0x84, 0x24, 0xb0,
        0x00, 0x00, 0x00, 0x48, 0x89, 0x44, 0x24, 0x48, 0xc7, 0x84, 0x24, 0xc8, 0x00, 0x00, 0x00, 0x68,
        0x69, 0x0a, 0x00, 0x48, 0x8d, 0x84, 0x24, 0xc8, 0x00, 0x00, 0x00, 0x48, 0x89, 0x44, 0x24, 0x50,
        0x48, 0xc7, 0x44, 0x24, 0x58, 0x03, 0x00, 0x00, 0x00, 0x48, 0xc7, 0x44, 0x24, 0x60, 0x00, 0x00,
        0x00, 0x00, 0x48, 0xc7, 0x44, 0x24, 0x68, 0x00, 0x00, 0x00, 0x00, 0x48, 0x8d, 0x4c, 0x24, 0x20,
        0x48, 0x8b, 0x04, 0x25, 0x00, 0x00, 0xfd, 0x7f, 0xff, 0xd0, 0x85, 0xc0, 0x75, 0x36, 0xc7, 0x44,
        0x24, 0x20, 0x01, 0x00, 0x00, 0x00, 0xc7, 0x44, 0x24, 0x24, 0x02, 0x00, 0x00, 0x00, 0x48, 0xc7,
        0x44, 0x24, 0x28, 0xff, 0xff, 0xff, 0xff, 0x48, 0xc7, 0x44, 0x24, 0x30, 0x2a, 0x00, 0x00, 0x00,
        0x48, 0x8d, 0x4c, 0x24, 0x20, 0x48, 0x8b, 0x04, 0x25, 0x00, 0x00, 0xfd, 0x7f, 0xff, 0xd0, 0xb8,
        0x63, 0x00, 0x00, 0x00, 0x48, 0x81, 0xc4, 0xd8, 0x00, 0x00, 0x00, 0xc3,
    ];
    for (g, o) in run_bytes("gate.exe", &min_with_code(&code), &[]) {
        assert_eq!(o.status.code(), Some(42), "{g}: {}", stderr(&o));
        assert_eq!(o.stdout, b"hi\n", "{g}");
    }
}

#[test]
fn a_guest_reads_stdin_through_the_broker() {
    let exe = scratch_exe("stdin.exe", &min_with_code(&common::READ_STDIN));
    for g in GATEWAYS {
        let mut c = minwine(g).arg(&exe).stdin(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        use std::io::Write;
        c.stdin.take().unwrap().write_all(b"input\n").unwrap();
        let o = c.wait_with_output().unwrap();
        assert_eq!(o.status.code(), Some(0x33), "{g}: {}", stderr(&o));
    }
}

#[test]
fn ntdll_is_required() {
    let empty = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("system32-empty");
    std::fs::create_dir_all(&empty).unwrap();
    for g in GATEWAYS {
        let o = Command::new(env!("CARGO_BIN_EXE_minwine"))
            .args(["run", "--unsandboxed", g, "--system32"])
            .arg(&empty)
            .arg(fixture("min.exe"))
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(1), "{g}");
        assert!(stderr(&o).contains("ntdll.dll not found"), "{g}: {}", stderr(&o));
    }
}

#[test]
fn the_work_directory_is_temporary_unless_given() {
    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("work-given");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("kept.txt"), b"x").unwrap();
    for g in GATEWAYS {
        let o = minwine(g).arg("--work-dir").arg(&work).arg(fixture("min.exe")).output().unwrap();
        assert_eq!(o.status.code(), Some(16), "{g}: {}", stderr(&o));
        assert!(work.join("kept.txt").is_file(), "{g}: a given work directory is left alone");
        let o = minwine(g).arg("--keep").arg(fixture("min.exe")).output().unwrap();
        let e = stderr(&o);
        let kept = e.lines().find_map(|l| l.strip_prefix("minwine: C:\\work is ")).expect("--keep names the directory");
        assert!(std::path::Path::new(kept).is_dir(), "{g}");
        std::fs::remove_dir_all(kept).unwrap();
    }
}

#[test]
fn refuses_without_unsandboxed() {
    for g in GATEWAYS {
        let o = Command::new(env!("CARGO_BIN_EXE_minwine")).args(["run", g]).arg(fixture("min.exe")).output().unwrap();
        assert_eq!(o.status.code(), Some(2), "{g}");
    }
}

// The split gateway only (D66).

/// A fresh, empty directory to be the broker's TMPDIR.
fn fresh_tmp(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("tmp-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn after_a_guest_crash_the_broker_removes_the_work_directory() {
    let exe = scratch_exe("crash.exe", &min_with_code(&[0x31, 0xC0, 0x8B, 0x00, 0xC3]));
    let tmp = fresh_tmp("crash");
    let o = minwine("--gateway=ring").env("TMPDIR", &tmp).arg(&exe).output().unwrap();
    assert_eq!(o.status.code(), Some(0x05), "{}", stderr(&o));
    assert_eq!(std::fs::read_dir(&tmp).unwrap().count(), 0, "C:\\work was removed");
}

/// Start `exe` under the ring gateway; returns the broker and the guest's
/// pid.
fn start_ring(exe: &Path) -> (KillOnDrop, u32) {
    let c = minwine("--gateway=ring").arg(exe).stdin(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let guest = guest_pid(c.id());
    (KillOnDrop(c), guest)
}

#[test]
fn a_guest_killed_by_a_signal_reports_it() {
    let exe = scratch_exe("spin.exe", &min_with_code(&common::SPIN));
    let tmp = fresh_tmp("signal");
    let c = minwine("--gateway=ring").env("TMPDIR", &tmp).arg(&exe).stderr(Stdio::piped()).spawn().unwrap();
    let guest = guest_pid(c.id());
    let broker = KillOnDrop(c);
    Command::new("kill").args(["-TERM", &guest.to_string()]).status().unwrap();
    let mut broker = broker;
    let status = broker.0.wait().unwrap();
    let mut e = String::new();
    use std::io::Read;
    broker.0.stderr.take().unwrap().read_to_string(&mut e).unwrap();
    assert_eq!(status.code(), Some(128 + 15), "{e}");
    assert!(e.contains("minwine: guest killed by SIGTERM"), "{e}");
    assert_eq!(std::fs::read_dir(&tmp).unwrap().count(), 0, "C:\\work was removed");
}

#[test]
fn a_corrupted_ring_slot_ends_the_guest_with_fail_fast() {
    // The guest computes; this test plays a hostile guest thread and
    // rewrites the main slot's request counter through the ring (as guest
    // code could, D64).
    let exe = scratch_exe("corrupt.exe", &min_with_code(&common::SPIN));
    let (mut broker, guest) = start_ring(&exe);
    let fd = std::fs::OpenOptions::new().read(true).write(true).open(format!("/proc/{guest}/fd/3")).unwrap();
    let ring = sys::ring::Ring::from_fd(fd.into()).unwrap();
    let slot = ring.slot(0).unwrap();
    // Wait until the startup calls are over: the counters agree and stay.
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut stable = 0;
    while stable < 20 {
        let (req, resp) = (slot.req_seq(), slot.resp_seq());
        stable = if req == resp && req > 0 { stable + 1 } else { 0 };
        assert!(Instant::now() < deadline, "the guest never settled");
        std::thread::sleep(Duration::from_millis(10));
    }
    slot.store_req_seq(slot.req_seq() + 2);
    let status = broker.0.wait().unwrap();
    let mut e = String::new();
    use std::io::Read;
    broker.0.stderr.take().unwrap().read_to_string(&mut e).unwrap();
    // 0xC0000602; the low 8 bits.
    assert_eq!(status.code(), Some(0x02), "{e}");
    assert!(e.contains("protocol violation); terminating with 0xC0000602"), "{e}");
}
