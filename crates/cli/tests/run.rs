//! End-to-end `minwine run` on small images (M2 to M5).
//! Each run is its own process, so the fixed guest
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

use common::{KillOnDrop, fixture, min_with_code, minwine, minwine_in, scratch_exe, wait_started};

fn run_path(path: &Path, args: &[&str]) -> Output {
    minwine().arg(path).args(args).output().unwrap()
}

fn run_bytes(name: &str, exe: &[u8], args: &[&str]) -> Output {
    run_path(&scratch_exe(name, exe), args)
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn entry_point_return_value_is_the_exit_code() {
    // min.exe's entry returns sizeof "minwine fixture" == 16.
    let o = run_path(&fixture("min.exe"), &["ignored", "args"]);
    assert_eq!(o.status.code(), Some(16), "{}", stderr(&o));
    assert!(o.stdout.is_empty());
    assert_eq!(stderr(&o), "");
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
    let o = run_bytes("teb.exe", &min_with_code(&code), &[]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
}

#[test]
fn client_ids_are_synthetic() {
    #[rustfmt::skip]
    let code = [
        0x65, 0x48, 0x8B, 0x04, 0x25, 0x40, 0, 0, 0, // mov rax, gs:[0x40]      ; ClientId.UniqueProcess
        0x65, 0x48, 0x03, 0x04, 0x25, 0x48, 0, 0, 0, // add rax, gs:[0x48]      ; ClientId.UniqueThread
        0xC3,                                        // ret
    ];
    // Process 8 plus main thread 12, whatever the host pid is: the first
    // root of a fresh prefix region (D537), so not the shared test prefix,
    // where other tests' runs have taken ids already.
    let exe = scratch_exe("cid.exe", &min_with_code(&code));
    let o = minwine_in(&common::own_prefix("cid")).arg(&exe).output().unwrap();
    assert_eq!(o.status.code(), Some(20), "{}", stderr(&o));
}

#[test]
fn null_dereference_exits_with_access_violation() {
    // xor eax, eax; mov eax, [rax]; ret
    let o = run_bytes("null.exe", &min_with_code(&[0x31, 0xC0, 0x8B, 0x00, 0xC3]), &[]);
    // 0xC0000005; Linux keeps the low 8 bits, as the oracle records them.
    assert_eq!(o.status.code(), Some(0x05), "{}", stderr(&o));
    let e = stderr(&o);
    assert!(e.contains("minwine: unhandled SIGSEGV at rip=0x140001002, fault address 0x0"), "{e}");
    assert!(e.contains("exiting with 0xC0000005"), "{e}");
}

#[test]
fn illegal_instruction_and_divide_by_zero() {
    // ud2
    let o = run_bytes("ud2.exe", &min_with_code(&[0x0F, 0x0B]), &[]);
    assert_eq!(o.status.code(), Some(0x1D), "{}", stderr(&o));
    assert!(stderr(&o).contains("SIGILL"));
    // xor ecx, ecx; xor edx, edx; mov eax, 1; div ecx
    let div0 = min_with_code(&[0x31, 0xC9, 0x31, 0xD2, 0xB8, 1, 0, 0, 0, 0xF7, 0xF1, 0xC3]);
    let o = run_bytes("div0.exe", &div0, &[]);
    assert_eq!(o.status.code(), Some(0x94), "{}", stderr(&o));
    assert!(stderr(&o).contains("exiting with 0xC0000094"));
}

#[test]
fn writing_to_code_faults() {
    // lea rax, [rip]; mov byte [rax], 0xC3; ret   (.text is read-execute)
    let code = [0x48, 0x8D, 0x05, 0, 0, 0, 0, 0xC6, 0x00, 0xC3, 0xC3];
    let o = run_bytes("wx.exe", &min_with_code(&code), &[]);
    assert_eq!(o.status.code(), Some(0x05), "{}", stderr(&o));
}

#[test]
fn images_that_cannot_run_are_refused_clearly() {
    // A TLS directory is loaded from M4; a malformed one is refused.
    let mut exe = std::fs::read(fixture("min.exe")).unwrap();
    let tls_dir = u32::from_le_bytes(exe[0x3C..0x40].try_into().unwrap()) as usize + 24 + 112 + 9 * 8;
    exe[tls_dir..tls_dir + 8].copy_from_slice(&[0x00, 0x20, 0, 0, 40, 0, 0, 0]);
    let o = run_bytes("tls.exe", &exe, &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("TLS directory"), "{}", stderr(&o));

    // fixdll.dll is found next to the exe (C:\app, M4); the API set hosts
    // are not in this System32, and are no known DLLs either.
    let o = run_path(&fixture("fixexe.exe"), &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("kernel32.dll not found"), "{}", stderr(&o));
}

#[test]
fn missing_imports_bind_to_thunks_that_fail_closed() {
    // tests/fixtures/thunk.exe imports user32.dll!MessageBoxA (a known DLL,
    // synthesized) and a function ntdll does not export; it starts, and its
    // call to MessageBoxA ends it with STATUS_NOT_IMPLEMENTED. The runtime's
    // messages reach the broker through MinwineLog under both gateways
    // (D66).
    let o = run_path(&fixture("thunk.exe"), &[]);
    assert_eq!(o.status.code(), Some(0x02), "{}", stderr(&o));
    let e = stderr(&o);
    assert!(e.contains("minwine[guest]: user32.dll is not available; its functions fail closed\n"), "{e}");
    assert!(
        e.contains(
            "minwine[guest]: user32.dll!MessageBoxA is not implemented: terminating with STATUS_NOT_IMPLEMENTED\n"
        ),
        "{e}"
    );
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
    let o = run_bytes("gate.exe", &min_with_code(&code), &[]);
    assert_eq!(o.status.code(), Some(42), "{}", stderr(&o));
    assert_eq!(o.stdout, b"hi\n");
}

#[test]
fn a_guest_reads_stdin_through_the_broker() {
    let exe = scratch_exe("stdin.exe", &min_with_code(&common::READ_STDIN));
    let mut c = minwine().arg(&exe).stdin(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    use std::io::Write;
    c.stdin.take().unwrap().write_all(b"input\n").unwrap();
    let o = c.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(0x33), "{}", stderr(&o));
}

#[test]
fn ntdll_is_required() {
    let empty = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("system32-empty");
    std::fs::create_dir_all(&empty).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_minwine"))
        .env("HOME", common::empty_home())
        .args(["run", "--prefix"])
        .arg(common::test_prefix())
        .arg("--system32")
        .arg(&empty)
        .arg(fixture("min.exe"))
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("ntdll.dll not found"), "{}", stderr(&o));
}

#[test]
fn explicit_work_directory_and_persistent_prefix_are_kept() {
    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("work-given");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("kept.txt"), b"x").unwrap();
    let o = minwine().arg("--work-dir").arg(&work).arg(fixture("min.exe")).output().unwrap();
    assert_eq!(o.status.code(), Some(16), "{}", stderr(&o));
    assert!(work.join("kept.txt").is_file(), "a given work directory is left alone");
    let o = minwine().arg("--keep").arg(fixture("min.exe")).output().unwrap();
    let e = stderr(&o);
    assert!(e.contains("--keep is deprecated; prefixes always persist"));
    assert!(common::test_prefix().join("drive_c").is_dir());
}

#[test]
fn retired_transport_entry_points_are_usage_errors() {
    for flag in ["--gateway=inproc", "--gateway=ring", "--gateway", "--unsandboxed"] {
        let o =
            Command::new(env!("CARGO_BIN_EXE_minwine")).args(["run", flag]).arg(fixture("min.exe")).output().unwrap();
        assert_eq!(o.status.code(), Some(2));
        assert!(stderr(&o).contains("unknown option"));
    }
    let o = Command::new(env!("CARGO_BIN_EXE_minwine")).arg("__guest").output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("unknown command"));
}

#[test]
fn the_guest_runs_in_one_root_process_and_host_signals_keep_their_identity() {
    use std::os::unix::process::ExitStatusExt;
    let exe = scratch_exe("spin.exe", &min_with_code(&common::SPIN));
    let mut child = KillOnDrop(minwine().arg(&exe).stderr(Stdio::piped()).spawn().unwrap());
    let root = wait_started(&mut child.0);
    // `minwine run` supervises one root (D841), which runs the runtime and
    // the guest in its own process: it starts no runtime child.
    let pid = child.0.id();
    assert_eq!(common::children_of(pid), [root]);
    for task in std::fs::read_dir(format!("/proc/{root}/task")).unwrap() {
        let tid = task.unwrap().file_name();
        let children =
            std::fs::read_to_string(format!("/proc/{root}/task/{}/children", tid.to_string_lossy())).unwrap();
        assert!(children.trim().is_empty(), "minwine spawned a runtime child: {children}");
    }
    // A signal to `minwine run` reaches the guest, and the run ends by it.
    assert!(Command::new("kill").args(["-TERM", &pid.to_string()]).status().unwrap().success());
    assert_eq!(child.0.wait().unwrap().signal(), Some(15));
}

#[test]
fn default_prefix_persists_and_explicit_prefix_needs_no_home() {
    let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("prefix-home");
    let drive = home.join(".local/share/minwine/prefix/drive_c");
    std::fs::create_dir_all(drive.join("Windows/System32")).unwrap();
    std::fs::copy(fixture("ntdll_min.dll"), drive.join("Windows/System32/ntdll.dll")).unwrap();
    let marker = drive.join("retained.txt");
    std::fs::write(&marker, b"keep").unwrap();
    // No guest DLL set beside the binary: the prefix's own System32 (D1084).
    let bin = common::installed("no-set", None);
    for _ in 0..2 {
        let o = Command::new(&bin)
            .env("HOME", &home)
            .env("USER", "fixture")
            .args(["run"])
            .arg(fixture("min.exe"))
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(16), "{}", stderr(&o));
        assert_eq!(std::fs::read(&marker).unwrap(), b"keep");
    }
    let o = minwine().env_remove("HOME").arg(fixture("min.exe")).output().unwrap();
    assert_eq!(o.status.code(), Some(16), "{}", stderr(&o));
    let o = Command::new(env!("CARGO_BIN_EXE_minwine"))
        .env_remove("HOME")
        .args(["run", "--system32"])
        .arg(common::system32())
        .arg(fixture("min.exe"))
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("cannot resolve HOME; pass --prefix"));
}

/// D1084: without `--system32`, the DLL set beside the binary is the guest's
/// System32, over the prefix's own; a folder that holds no whole set is
/// installed from, as before; `--system32` wins over both.
#[test]
fn the_dll_set_beside_the_binary_is_the_system32_of_an_ordinary_run() {
    let ntdll = std::fs::read(fixture("ntdll_min.dll")).unwrap();
    let bad = b"not a DLL".to_vec();
    let others = ["kernelbase.dll", "kernel32.dll", "user32.dll", "ucrtbase.dll", "msvcrt.dll"];
    // The loader starts kernel32.dll too: any DLL will do for `min.exe`.
    let set = |first: &[u8]| -> Vec<(&str, Vec<u8>)> {
        std::iter::once(("ntdll.dll", first.to_vec())).chain(others.map(|n| (n, ntdll.clone()))).collect()
    };
    let run = |bin: &Path, prefix: &Path, options: &[&std::ffi::OsStr]| {
        Command::new(bin)
            .env("HOME", common::empty_home())
            .args(["run", "--prefix"])
            .arg(prefix)
            .args(options)
            .arg(fixture("min.exe"))
            .output()
            .unwrap()
    };
    let in_prefix = |prefix: &Path| -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(prefix.join("drive_c/Windows/System32"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".dll"))
            .collect();
        names.sort();
        names
    };

    // A whole set: a fresh prefix gets no copies.
    let whole = common::installed("whole-set", Some(&set(&ntdll)));
    let prefix = common::own_prefix("whole-set");
    let o = run(&whole, &prefix, &[]);
    assert_eq!((o.status.code(), stderr(&o).as_str()), (Some(16), ""));
    assert_eq!(in_prefix(&prefix), [""; 0]);
    // An older copy in the prefix is neither used, reported nor changed.
    let old = prefix.join("drive_c/Windows/System32/ntdll.dll");
    std::fs::write(&old, &bad).unwrap();
    let o = run(&whole, &prefix, &[]);
    assert_eq!((o.status.code(), stderr(&o).as_str()), (Some(16), ""));
    assert_eq!(std::fs::read(&old).unwrap(), bad);

    // `--system32` wins over the set beside the binary.
    let broken = common::installed("broken-set", Some(&set(&bad)));
    let o = run(&broken, &prefix, &[]);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    let o = run(&broken, &prefix, &["--system32".as_ref(), common::system32().as_os_str()]);
    assert_eq!((o.status.code(), stderr(&o).as_str()), (Some(16), ""));

    // A partial set is copied into the prefix, with a line for what it lacks.
    let partial = common::installed("partial-set", Some(&[("ntdll.dll", ntdll.clone())]));
    let prefix = common::own_prefix("partial-set");
    let o = run(&partial, &prefix, &[]);
    assert_eq!(o.status.code(), Some(16), "{}", stderr(&o));
    assert!(stderr(&o).contains("kernelbase.dll, kernel32.dll, user32.dll, ucrtbase.dll, msvcrt.dll in neither "));
    assert_eq!(in_prefix(&prefix), ["ntdll.dll"]);

    // No folder, or an empty one, and a prefix without DLLs: both are named.
    for (name, dlls) in [("no-folder", None), ("empty-folder", Some(&[][..]))] {
        let o = run(&common::installed(name, dlls), &common::own_prefix(name), &[]);
        assert_eq!(o.status.code(), Some(1), "{name}");
        let e = stderr(&o);
        assert!(e.contains("ntdll.dll, kernelbase.dll") && e.contains("cargo xtask guest-dlls"), "{name}: {e}");
        assert!(e.contains("ntdll.dll not found"), "{name}: {e}");
    }
}
