//! End-to-end `minwine run --unsandboxed` on small images (M2, M3). Each
//! run is its own process, so the fixed guest addresses never collide.
//!
//! The images are `tests/fixtures/min.exe` with its `.text` replaced by the
//! hand-assembled code below, and `C:\Windows\System32` holds only
//! `tests/fixtures/ntdll_min.dll` as `ntdll.dll`, so the host CI job needs
//! no llvm-mingw. The compiled programs in `tests/guest-progs/` run against
//! the real guest DLLs in the guest job (`cargo xtask conformance`).

use std::path::PathBuf;
use std::process::{Command, Output};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures").join(name)
}

fn u32_at(b: &[u8], o: usize) -> usize {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize
}

/// `min.exe` with `code` at its entry point (the start of `.text`), and
/// `.text`'s VirtualSize grown to its raw size so all of `code` is mapped.
fn min_with_code(code: &[u8]) -> Vec<u8> {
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

/// Write `exe` to a scratch file named `name` and run it.
fn run_bytes(name: &str, exe: &[u8], args: &[&str]) -> Output {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("run-{name}"));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, exe).unwrap();
    run_path(&path, args)
}

/// A System32 directory with only the minimal ntdll in it.
fn system32() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("system32-min");
    std::fs::create_dir_all(&dir).unwrap();
    // Tests run in parallel: copy under a unique name and rename, so no run
    // ever reads a half-written DLL.
    let tmp = dir.join(format!("ntdll.{:?}.tmp", std::thread::current().id()));
    std::fs::copy(fixture("ntdll_min.dll"), &tmp).unwrap();
    std::fs::rename(&tmp, dir.join("ntdll.dll")).unwrap();
    dir
}

fn run_path(path: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_minwine"))
        .args(["run", "--unsandboxed", "--system32"])
        .arg(system32())
        .arg(path)
        .args(args)
        .output()
        .unwrap()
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
    assert_eq!(stderr(&o), "minwine: WARNING: running without a sandbox\n");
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
    // Process 8 plus main thread 12, whatever the host pid is.
    let o = run_bytes("cid.exe", &min_with_code(&code), &[]);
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
    let o = run_bytes("div0.exe", &min_with_code(&[0x31, 0xC9, 0x31, 0xD2, 0xB8, 1, 0, 0, 0, 0xF7, 0xF1, 0xC3]), &[]);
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
    let tls_dir = u32_at(&exe, 0x3C) + 24 + 112 + 9 * 8;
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
    // call to MessageBoxA ends it with STATUS_NOT_IMPLEMENTED.
    let o = run_path(&fixture("thunk.exe"), &[]);
    assert_eq!(o.status.code(), Some(0x02), "{}", stderr(&o));
    let e = stderr(&o);
    assert!(e.contains("minwine: user32.dll is not available; its functions fail closed"), "{e}");
    assert!(
        e.contains("minwine: user32.dll!MessageBoxA is not implemented: terminating with STATUS_NOT_IMPLEMENTED"),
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
fn ntdll_is_required() {
    let empty = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("system32-empty");
    std::fs::create_dir_all(&empty).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_minwine"))
        .args(["run", "--unsandboxed", "--system32"])
        .arg(&empty)
        .arg(fixture("min.exe"))
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("ntdll.dll not found"), "{}", stderr(&o));
}

#[test]
fn the_work_directory_is_temporary_unless_given() {
    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("work-given");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("kept.txt"), b"x").unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_minwine"))
        .args(["run", "--unsandboxed", "--system32"])
        .arg(system32())
        .arg("--work-dir")
        .arg(&work)
        .arg(fixture("min.exe"))
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(16), "{}", stderr(&o));
    assert!(work.join("kept.txt").is_file(), "a given work directory is left alone");
    let o = Command::new(env!("CARGO_BIN_EXE_minwine"))
        .args(["run", "--unsandboxed", "--keep", "--system32"])
        .arg(system32())
        .arg(fixture("min.exe"))
        .output()
        .unwrap();
    let e = stderr(&o);
    let kept = e.lines().find_map(|l| l.strip_prefix("minwine: C:\\work is ")).expect("--keep names the directory");
    assert!(std::path::Path::new(kept).is_dir());
    std::fs::remove_dir_all(kept).unwrap();
}

#[test]
fn refuses_without_unsandboxed() {
    let o = Command::new(env!("CARGO_BIN_EXE_minwine")).args(["run"]).arg(fixture("min.exe")).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
}
