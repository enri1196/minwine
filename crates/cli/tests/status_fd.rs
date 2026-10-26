//! The launcher contract is exercised through inherited fd 3 in a subprocess.
mod common;

use std::io::{BufRead, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

const O_NONBLOCK: i32 = 0x800;

fn pipe() -> (std::io::PipeReader, std::fs::File) {
    let (reader, writer) = std::io::pipe().unwrap();
    let file = std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(O_NONBLOCK)
        .open(format!("/proc/self/fd/{}", writer.as_raw_fd()))
        .unwrap();
    (reader, file)
}

fn launch(name: &str, exe: &Path, channel: &str) -> (Child, Option<std::io::PipeReader>, std::path::PathBuf) {
    let (reader, mut writer) = pipe();
    let stdout = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("status-{name}.stdout"));
    if channel == "full" {
        loop {
            match writer.write(&[0xCC; 4096]) {
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                e => panic!("filling status pipe: {e:?}"),
            }
        }
    }
    let reader = if channel == "closed" {
        drop(reader);
        None
    } else {
        Some(reader)
    };
    // Stdio makes the nonblocking pipe fd 1 in the shell; duplicate it to
    // inherited fd 3, then restore a separate guest stdout destination.
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", "exec 3>&1; exec 1>\"$1\"; shift; exec \"$@\"", "status-test"])
        .arg(&stdout)
        .arg(env!("CARGO_BIN_EXE_minwine"))
        .args(["run", "--unsandboxed", "--gateway=inproc", "--status-fd", "3", "--system32"])
        .arg(common::system32())
        .arg(exe)
        .stdout(Stdio::from(writer))
        .stderr(Stdio::piped());
    let child = command.spawn().unwrap();
    drop(command); // Parent must not retain an extra write end.
    (child, reader, stdout)
}

fn wait(child: &mut Child) -> ExitStatus {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("minwine stalled with a status descriptor");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn record(mut reader: std::io::PipeReader) -> Vec<u8> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes).unwrap();
    bytes
}
fn assert_record(bytes: &[u8], kind: u32, status: u32) {
    assert_eq!(bytes.len(), 16, "exactly one complete record");
    assert_eq!(&bytes[..8], b"MWST\x01\x00\x10\x00");
    assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), kind);
    assert_eq!(u32::from_le_bytes(bytes[12..].try_into().unwrap()), status);
}

#[test]
fn reports_full_guest_status_and_fatal_faults_on_a_separate_channel() {
    for (name, code, kind, status) in [
        ("return-high", vec![0xB8, 0xEF, 0xBE, 0xAD, 0xDE, 0xC3], 1, 0xDEAD_BEEFu32),
        ("return-zero", vec![0x31, 0xC0, 0xC3], 1, 0),
        ("null-fault", vec![0x31, 0xC0, 0x8B, 0x00, 0xC3], 2, 0xC000_0005),
        ("illegal-fault", vec![0x0F, 0x0B], 2, 0xC000_001D),
    ] {
        let exe = common::scratch_exe(&format!("status-{name}.exe"), &common::min_with_code(&code));
        let (mut child, reader, stdout) = launch(name, &exe, "normal");
        let exit = wait(&mut child);
        assert_eq!(exit.code(), Some((status & 255) as i32), "{name}");
        assert_record(&record(reader.unwrap()), kind, status);
        assert!(std::fs::read(stdout).unwrap().is_empty());
        let mut stderr = String::new();
        child.stderr.take().unwrap().read_to_string(&mut stderr).unwrap();
        if kind == 1 {
            assert_eq!(stderr, "minwine: WARNING: running without a sandbox\n");
        } else {
            assert!(stderr.contains("exiting with 0xC00000"), "{stderr}");
        }
    }
}

#[test]
fn closed_and_full_status_channels_preserve_unix_exit_behavior() {
    let exe = common::scratch_exe("status-channel.exe", &common::min_with_code(&[0xB8, 0xEF, 0xBE, 0xAD, 0xDE, 0xC3]));
    for channel in ["closed", "full"] {
        let (mut child, reader, _) = launch(channel, &exe, channel);
        assert_eq!(wait(&mut child).code(), Some(0xEF));
        if let Some(reader) = reader {
            let bytes = record(reader);
            assert!(bytes.len() >= 4096);
            assert!(bytes.iter().all(|&b| b == 0xCC), "no partial record in a full pipe");
        }
    }
}

#[test]
fn startup_errors_are_reported_and_sigkill_has_no_terminal_record() {
    let (mut child, reader, _) = launch("missing", Path::new("/nonexistent/minwine-status-test.exe"), "normal");
    assert_eq!(wait(&mut child).code(), Some(1));
    assert_record(&record(reader.unwrap()), 4, nt_types::NtStatus::UNSUCCESSFUL.to_raw());

    let exe = common::scratch_exe("status-kill.exe", &common::min_with_code(&common::SPIN));
    let (mut child, reader, _) = launch("kill", &exe, "normal");
    // Wait until exec and reporter initialization are complete: kill the
    // actual minwine process rather than the short-lived launcher shell.
    let mut stderr = std::io::BufReader::new(child.stderr.take().unwrap());
    let mut line = String::new();
    stderr.read_line(&mut line).unwrap();
    assert_eq!(line, "minwine: WARNING: running without a sandbox\n");
    child.kill().unwrap();
    assert_eq!(wait(&mut child).signal(), Some(9));
    assert!(record(reader.unwrap()).is_empty());
}

#[test]
fn invalid_or_unsupported_descriptors_are_usage_errors_without_guest_entry() {
    for args in [vec!["--gateway=inproc", "--status-fd", "2147483647"], vec!["--gateway=ring", "--status-fd", "3"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_minwine"))
            .args(["run", "--unsandboxed"])
            .args(args)
            .arg(common::fixture("min.exe"))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stderr).contains("--status-fd"));
        assert!(output.stdout.is_empty());
    }
}
