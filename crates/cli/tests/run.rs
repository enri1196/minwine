//! End-to-end `minwine run --unsandboxed` on small images (M2). Each run is
//! its own process, so the fixed guest addresses never collide.
//!
//! The images are `tests/fixtures/min.exe` with its `.text` replaced by the
//! hand-assembled code below, so the host CI job needs no llvm-mingw. The
//! compiled M2 programs in `tests/guest-progs/` run in the guest job
//! (`cargo xtask conformance`).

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

fn run_path(path: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_minwine")).args(["run", "--unsandboxed"]).arg(path).args(args).output().unwrap()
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
fn images_m2_cannot_run_are_refused_clearly() {
    let mut exe = std::fs::read(fixture("min.exe")).unwrap();
    let tls_dir = u32_at(&exe, 0x3C) + 24 + 112 + 9 * 8;
    exe[tls_dir..tls_dir + 8].copy_from_slice(&[0x00, 0x20, 0, 0, 40, 0, 0, 0]);
    let o = run_bytes("tls.exe", &exe, &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("the image has a TLS directory: static TLS arrives in M4"), "{}", stderr(&o));

    let o = run_path(&fixture("fixexe.exe"), &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("imports from fixdll.dll"), "{}", stderr(&o));
}

#[test]
fn refuses_without_unsandboxed() {
    let o = Command::new(env!("CARGO_BIN_EXE_minwine")).args(["run"]).arg(fixture("min.exe")).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
}
