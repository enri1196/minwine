//! The host's TPM 2.0 for tbs.dll (M11, D955): Linux's in-kernel resource
//! manager `/dev/tpmrm0`, the firmware's TCG event log under securityfs,
//! and the sysfs attributes that describe the chip. Safe Rust over `std`;
//! nothing here changes the host (opening the resource manager creates
//! only this descriptor's own session space, flushed when it closes).

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::PathBuf;

/// The largest command or response the kernel's TPM character devices
/// move in one write or read (`TPM_BUFSIZE`).
pub const BUFFER_SIZE: usize = 4096;

/// Where the TPM's files are. [`Paths::host`] is the real host; tests use
/// plain files in a scratch directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    /// The resource manager device, opened read-write.
    pub device: PathBuf,
    /// The firmware's TCG event log (`binary_bios_measurements`).
    pub log: PathBuf,
    /// `tpm_version_major`: `1` or `2`.
    pub version_major: PathBuf,
    /// The bound driver's link (`device/driver`), whose name says how the
    /// chip is attached.
    pub driver: PathBuf,
}

impl Paths {
    /// The first TPM of the host.
    pub fn host() -> Self {
        Paths {
            device: "/dev/tpmrm0".into(),
            log: "/sys/kernel/security/tpm0/binary_bios_measurements".into(),
            version_major: "/sys/class/tpm/tpm0/tpm_version_major".into(),
            driver: "/sys/class/tpm/tpm0/device/driver".into(),
        }
    }
}

/// How the chip is attached, from its Linux driver's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attachment {
    /// Memory-mapped TIS or CRB (`tpm_tis`, `tpm_crb`, `tpm_crb_acpi`).
    Mmio,
    /// A serial peripheral bus (SPI or I2C drivers).
    SerialBus,
    /// A firmware TPM in a trusted execution environment (`tpm_ftpm_tee`).
    TrustedFirmware,
    /// A software TPM (`tpm_vtpm_proxy`).
    Software,
    /// Any other driver, or none readable.
    Unknown,
}

/// The attachment a driver name says.
pub fn attachment_of(driver: &str) -> Attachment {
    match driver {
        "tpm_tis" | "tpm_crb" | "tpm_crb_acpi" | "tpm_crb_ffa" | "tpm_tis_synquacer" => Attachment::Mmio,
        d if d.starts_with("tpm_tis_spi") || d.starts_with("tpm_tis_i2c") || d.starts_with("tpm_i2c") => {
            Attachment::SerialBus
        }
        "tpm_ftpm_tee" => Attachment::TrustedFirmware,
        "tpm_vtpm_proxy" => Attachment::Software,
        _ => Attachment::Unknown,
    }
}

/// What the sysfs attributes say about the chip; `None` for a value that
/// cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Description {
    pub version_major: Option<u32>,
    pub attachment: Attachment,
}

/// Read the chip's description.
pub fn describe(p: &Paths) -> Description {
    let version_major = std::fs::read_to_string(&p.version_major).ok().and_then(|s| s.trim().parse().ok());
    let attachment = std::fs::read_link(&p.driver)
        .ok()
        .and_then(|l| l.file_name().map(|n| n.to_string_lossy().into_owned()))
        .map_or(Attachment::Unknown, |d| attachment_of(&d));
    Description { version_major, attachment }
}

/// Open the resource manager for commands.
pub fn open_device(p: &Paths) -> io::Result<File> {
    OpenOptions::new().read(true).write(true).open(&p.device)
}

/// Open the event log for reading.
pub fn open_log(p: &Paths) -> io::Result<File> {
    File::open(&p.log)
}

/// The whole event log. securityfs reports a size of 0, so it is read to
/// the end.
pub fn read_log(p: &Paths) -> io::Result<Vec<u8>> {
    let mut v = Vec::new();
    open_log(p)?.read_to_end(&mut v)?;
    Ok(v)
}

/// One command: written whole, then its whole response read into `out`
/// (at least [`BUFFER_SIZE`] bytes). The caller serializes commands on one
/// descriptor; the kernel answers each write with exactly one response.
pub fn submit(device: &File, command: &[u8], out: &mut [u8]) -> io::Result<usize> {
    let mut d = device;
    let n = d.write(command)?;
    if n != command.len() {
        return Err(io::Error::new(io::ErrorKind::WriteZero, "a short write of a TPM command"));
    }
    d.read(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drivers_name_their_attachment() {
        assert_eq!(attachment_of("tpm_crb_acpi"), Attachment::Mmio);
        assert_eq!(attachment_of("tpm_tis"), Attachment::Mmio);
        assert_eq!(attachment_of("tpm_tis_spi"), Attachment::SerialBus);
        assert_eq!(attachment_of("tpm_i2c_nuvoton"), Attachment::SerialBus);
        assert_eq!(attachment_of("tpm_ftpm_tee"), Attachment::TrustedFirmware);
        assert_eq!(attachment_of("tpm_vtpm_proxy"), Attachment::Software);
        assert_eq!(attachment_of("something"), Attachment::Unknown);
    }

    #[test]
    fn a_description_reads_the_files_and_tolerates_their_absence() {
        let dir = std::env::temp_dir().join(format!("minwine-tpm-desc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("drivers/tpm_crb_acpi")).unwrap();
        std::fs::write(dir.join("major"), "2\n").unwrap();
        std::os::unix::fs::symlink(dir.join("drivers/tpm_crb_acpi"), dir.join("driver")).unwrap();
        let p = Paths {
            device: dir.join("dev"),
            log: dir.join("log"),
            version_major: dir.join("major"),
            driver: dir.join("driver"),
        };
        assert_eq!(describe(&p), Description { version_major: Some(2), attachment: Attachment::Mmio });
        let none = Paths { version_major: dir.join("nope"), driver: dir.join("nope2"), ..p.clone() };
        assert_eq!(describe(&none), Description { version_major: None, attachment: Attachment::Unknown });
        assert_eq!(open_device(&p).unwrap_err().kind(), io::ErrorKind::NotFound);
        std::fs::write(dir.join("log"), [1u8, 2, 3]).unwrap();
        assert_eq!(read_log(&p).unwrap(), vec![1, 2, 3]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
