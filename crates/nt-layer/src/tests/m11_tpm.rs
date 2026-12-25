//! M11 (D955): `\Device\TPM` over a fake host TPM. The device is a FIFO,
//! which hands each command back as its response; the log and the sysfs
//! attributes are plain files. Covers the opens (no TPM, a TPM not open to
//! this user), the three codes and their bad arguments, and the one
//! informational line. Calls go through the real decoder over mock memory.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use nt_types::tpm::{DEVICE, info, ioctl};

use super::*;

/// The fake host's files in `dir`: a FIFO device, a log of `log` bytes
/// (none: no log), TPM 2.0, a CRB driver.
fn fake(dir: &Path, log: Option<&[u8]>) -> sys::tpm::Paths {
    std::fs::create_dir_all(dir.join("drivers/tpm_crb_acpi")).unwrap();
    let device = dir.join("tpmrm0");
    if !device.exists() {
        let ok = std::process::Command::new("mkfifo").arg(&device).status().unwrap().success();
        assert!(ok, "mkfifo");
    }
    let log_path = dir.join("binary_bios_measurements");
    if let Some(l) = log {
        std::fs::write(&log_path, l).unwrap();
    }
    std::fs::write(dir.join("tpm_version_major"), "2\n").unwrap();
    let driver = dir.join("driver");
    if driver.symlink_metadata().is_err() {
        std::os::unix::fs::symlink(dir.join("drivers/tpm_crb_acpi"), &driver).unwrap();
    }
    sys::tpm::Paths { device, log: log_path, version_major: dir.join("tpm_version_major"), driver }
}

/// A layer whose TPM is the fake in its own directory, and that directory.
fn tpm_t(name: &str, log: Option<&[u8]>) -> (T, PathBuf) {
    let mut t = T::new(name);
    let dir = std::env::temp_dir().join(format!("minwine-tpm-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let p = fake(&dir, log);
    t.b.set_tpm_paths(Some(p));
    (t, dir)
}

/// Lines the layer's diagnostics wrote.
fn capture(t: &mut T) -> Capture {
    let c = Capture::default();
    t.b.set_diagnostics(crate::diag::Diagnostics::new(Box::new(c.clone())));
    c
}

impl T {
    fn tpm_ioctl(&mut self, h: Handle, code: u32, input: &[u8], out_len: u64) -> NtStatus {
        let (inp, outp) = (BUF + 0xA000, BUF + 0xB000);
        self.m.write(inp, input).unwrap();
        let input_ptr = if input.is_empty() { 0 } else { inp };
        let out_ptr = if out_len == 0 { 0 } else { outp };
        self.call(RawCall::new(
            Sysno::NtDeviceIoControlFile,
            &[h.0, 0, 0, 0, IOSB, code as u64, input_ptr, input.len() as u64, out_ptr, out_len],
        ))
    }

    fn tpm_out(&self) -> Vec<u8> {
        self.m.read_vec(BUF + 0xB000, self.info() as usize).unwrap()
    }
}

/// `TPM2_GetRandom(8)`'s bytes: a 10-byte header and a 2-byte count.
const GET_RANDOM: [u8; 12] = [0x80, 0x01, 0, 0, 0, 12, 0, 0, 0x01, 0x7B, 0, 8];

#[test]
fn commands_go_to_the_device_and_responses_come_back() {
    let (mut t, dir) = tpm_t("tpm-submit", Some(b"log bytes"));
    let (s, h) = t.create(0, DEVICE, RW, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.tpm_ioctl(h, ioctl::SUBMIT, &GET_RANDOM, 4096), NtStatus::SUCCESS);
    assert_eq!(t.tpm_out(), GET_RANDOM, "the FIFO's echo");
    // A response longer than the output buffer.
    assert_eq!(t.tpm_ioctl(h, ioctl::SUBMIT, &GET_RANDOM, 11), NtStatus::BUFFER_TOO_SMALL);
    // Shorter than a header, longer than the kernel's buffer, no output.
    assert_eq!(t.tpm_ioctl(h, ioctl::SUBMIT, &GET_RANDOM[..9], 4096), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.tpm_ioctl(h, ioctl::SUBMIT, &[0; 4097], 4096), NtStatus::INVALID_PARAMETER);
    let null_out = t.call(RawCall::new(
        Sysno::NtDeviceIoControlFile,
        &[h.0, 0, 0, 0, IOSB, ioctl::SUBMIT as u64, BUF + 0xA000, 12, 0, 64],
    ));
    assert_eq!(null_out, NtStatus::INVALID_PARAMETER);
    // A handle without write access cannot submit, but reads the log.
    let (s, r) = t.create(0, DEVICE, acc::GENERIC_READ | acc::SYNCHRONIZE, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.tpm_ioctl(r, ioctl::SUBMIT, &GET_RANDOM, 4096), NtStatus::ACCESS_DENIED);
    assert_eq!(t.tpm_ioctl(r, ioctl::LOG, &[], 64), NtStatus::SUCCESS);
    // Not a TPM code; a bad handle; reads and writes refused.
    assert_eq!(t.tpm_ioctl(h, 0x0022_2808 + 0x100, &[], 16), NtStatus::INVALID_DEVICE_REQUEST);
    assert_eq!(t.tpm_ioctl(Handle(0x7FFC), ioctl::INFO, &[], 16), NtStatus::INVALID_HANDLE);
    assert_eq!(t.read(h, 4, None).0, NtStatus::INVALID_DEVICE_REQUEST);
    // No directory holds it (D1200).
    let work = t.attributes_handle(r"\??\C:\work", SYNC).0.to_le_bytes();
    let own_name = nt_types::file::fsctl::MINWINE_OWN_NAME;
    assert_eq!(t.reparse_ctl(h, own_name, &work, 4), NtStatus::INVALID_DEVICE_REQUEST);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn information_and_the_log_answer_with_sizes() {
    let (mut t, dir) = tpm_t("tpm-info", Some(b"0123456789"));
    let (s, h) = t.create(0, DEVICE, RW, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.tpm_ioctl(h, ioctl::INFO, &[], 16), NtStatus::SUCCESS);
    let out = t.tpm_out();
    let word = |at: usize| u32::from_le_bytes(out[at..at + 4].try_into().unwrap());
    assert_eq!(
        [word(info::VERSION), word(info::INTERFACE), word(info::REVISION), word(info::LOG_LENGTH)],
        [2, nt_types::tpm::iftype::HW, 0, 10]
    );
    assert_eq!(t.tpm_ioctl(h, ioctl::INFO, &[], 15), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(t.tpm_ioctl(h, ioctl::LOG, &[], 10), NtStatus::SUCCESS);
    assert_eq!(t.tpm_out(), b"0123456789");
    assert_eq!(t.tpm_ioctl(h, ioctl::LOG, &[], 9), NtStatus::BUFFER_TOO_SMALL);
    let _ = std::fs::remove_dir_all(dir);
    // A TPM without a firmware log: usable, its log not found.
    let (mut t, dir) = tpm_t("tpm-nolog", None);
    let (s, h) = t.create(0, DEVICE, RW, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.tpm_ioctl(h, ioctl::INFO, &[], 16), NtStatus::SUCCESS);
    assert_eq!(t.tpm_out()[info::LOG_LENGTH..], [0, 0, 0, 0]);
    assert_eq!(t.tpm_ioctl(h, ioctl::LOG, &[], 64), NtStatus::NOT_FOUND);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn no_tpm_is_name_not_found_and_reported_once() {
    // The default layer has none.
    let mut t = T::new("tpm-none");
    assert_eq!(t.create(0, DEVICE, RW, disp::FILE_OPEN, SYNC).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    // A host without the device: one informational line.
    let (mut t, dir) = tpm_t("tpm-absent", Some(b"x"));
    std::fs::remove_file(dir.join("tpmrm0")).unwrap();
    let lines = capture(&mut t);
    assert_eq!(t.create(0, DEVICE, RW, disp::FILE_OPEN, SYNC).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(t.create(0, DEVICE, RW, disp::FILE_OPEN, SYNC).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    let text = String::from_utf8(lines.0.lock().unwrap().clone()).unwrap();
    assert_eq!(text.matches("TPM:").count(), 1, "{text}");
    assert!(text.contains("programs see a PC without a TPM"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_tpm_this_user_may_not_open_is_access_denied() {
    let (mut t, dir) = tpm_t("tpm-denied", Some(b"x"));
    let lines = capture(&mut t);
    // The log not readable (as securityfs's is to a user outside tss).
    std::fs::set_permissions(dir.join("binary_bios_measurements"), std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::File::open(dir.join("binary_bios_measurements")).is_ok() {
        // Run as root, who ignores modes: nothing to observe.
        let _ = std::fs::remove_dir_all(dir);
        return;
    }
    assert_eq!(t.create(0, DEVICE, RW, disp::FILE_OPEN, SYNC).0, NtStatus::ACCESS_DENIED);
    // The device not open to this user.
    std::fs::set_permissions(dir.join("tpmrm0"), std::fs::Permissions::from_mode(0o000)).unwrap();
    assert_eq!(t.create(0, DEVICE, RW, disp::FILE_OPEN, SYNC).0, NtStatus::ACCESS_DENIED);
    let text = String::from_utf8(lines.0.lock().unwrap().clone()).unwrap();
    assert_eq!(text.matches("TPM:").count(), 1, "{text}");
    assert!(text.contains("which is normal") && text.contains("Optional"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_device_name_is_matched_whole() {
    let (mut t, dir) = tpm_t("tpm-names", Some(b"x"));
    assert_eq!(t.create(0, r"\device\tpm", RW, disp::FILE_OPEN, SYNC).0, NtStatus::SUCCESS);
    assert_ne!(t.create(0, r"\Device\TPM\x", RW, disp::FILE_OPEN, SYNC).0, NtStatus::SUCCESS);
    // Attributes by name are a device's refusal.
    let _ = std::fs::remove_dir_all(dir);
}
