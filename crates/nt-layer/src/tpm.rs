//! `\Device\TPM` (M11, D955): the host's TPM 2.0 for tbs.dll.
//!
//! An open of the device opens the host's resource manager
//! (`/dev/tpmrm0`), so each TBS context has its own session space, which
//! the kernel flushes when the handle closes (Learn: closing a context
//! flushes its objects). The firmware's TCG event log is read at the open.
//! The handle serves the three codes of [`nt_types::tpm::ioctl`] on the
//! blocking executor, as a HID collection's do (D942).
//!
//! A host whose TPM cannot be opened, because it has none or because this
//! user may not open it or its log (`/dev/tpmrm0` and the log are usually
//! the `tss` group's), refuses the open; tbs.dll then answers as a PC
//! without a TPM (`TBS_E_TPM_NOT_FOUND`). That is a normal state, not an
//! error: one informational diagnostics line says so, once a process.

use std::fs::File;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use nt_abi::NtRequest;
use nt_types::NtStatus;
use nt_types::file::{access as acc, ioctl as io_code};
use nt_types::tpm::{MAX_BUFFER, iftype, info, ioctl};

use crate::files::Prepared;
use crate::handles::{FileObject, Object};
use crate::{CallCtx, NtLayer, pending};

/// A TPM handle's file object part: what the open learned.
#[derive(Debug)]
pub struct TpmEnd {
    /// `TPM_VERSION_*` from sysfs; 0 unknown.
    version: u32,
    /// `TPM_IFTYPE_*`.
    interface: u32,
    /// The firmware's event log; `None` when the host has none.
    log: Option<Vec<u8>>,
}

/// The process's TPM: where the host's files are (none: no TPM), and
/// whether the first refusal was reported.
#[derive(Debug, Default)]
pub struct Tpm {
    paths: Mutex<Option<sys::tpm::Paths>>,
    reported: AtomicBool,
}

impl Tpm {
    pub fn set_paths(&self, p: Option<sys::tpm::Paths>) {
        *self.paths.lock().unwrap_or_else(|e| e.into_inner()) = p;
    }

    fn paths(&self) -> Option<sys::tpm::Paths> {
        self.paths.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// Is `lower` (a lower-case absolute NT name) the device's name?
pub fn is_device_name(lower: &str) -> bool {
    lower == r"\device\tpm"
}

/// `TPM_IFTYPE_*` for how the chip is attached (inferred: Learn calls the
/// member reserved and lists the values only).
pub fn interface_of(a: sys::tpm::Attachment) -> u32 {
    use sys::tpm::Attachment as A;
    match a {
        A::Mmio => iftype::HW,
        A::SerialBus => iftype::SPB,
        A::TrustedFirmware => iftype::TRUSTZONE,
        A::Software => iftype::EMULATOR,
        A::Unknown => iftype::UNKNOWN,
    }
}

/// Why the host's TPM is not usable, as the status of the open: absent
/// (`STATUS_OBJECT_NAME_NOT_FOUND`), or there but not open to this user
/// (`STATUS_ACCESS_DENIED`).
fn refusal(e: &io::Error) -> NtStatus {
    match e.kind() {
        io::ErrorKind::PermissionDenied => NtStatus::ACCESS_DENIED,
        _ if matches!(e.raw_os_error(), Some(1 | 13)) => NtStatus::ACCESS_DENIED,
        _ => NtStatus::OBJECT_NAME_NOT_FOUND,
    }
}

/// The informational line for a TPM programs cannot use.
pub fn refusal_line(path: &std::path::Path, e: &io::Error) -> String {
    if refusal(e) == NtStatus::ACCESS_DENIED {
        format!(
            "TPM: {} is not open to this user ({e}); programs see a PC without a TPM, which is normal. \
             Optional: a member of the group that owns it (usually tss, after logging in again) lets them \
             use the host's TPM (D955)",
            path.display()
        )
    } else {
        format!("TPM: no host TPM to use ({}: {e}); programs see a PC without a TPM (D955)", path.display())
    }
}

/// `NtCreateFile`/`NtOpenFile` of `\Device\TPM`: the resource manager's
/// file and the end, for `create_file` to make the file object. Any
/// disposition and access open it (inferred).
pub(crate) fn open(b: &NtLayer) -> Result<(File, TpmEnd), NtStatus> {
    let Some(p) = b.tpm.paths() else { return Err(NtStatus::OBJECT_NAME_NOT_FOUND) };
    let report = |path: &std::path::Path, e: &io::Error| {
        if !b.tpm.reported.swap(true, Ordering::Relaxed) {
            (b.diagnostics.line_writer())(&refusal_line(path, e));
        }
        refusal(e)
    };
    let file = sys::tpm::open_device(&p).map_err(|e| report(&p.device, &e))?;
    let log = match sys::tpm::read_log(&p) {
        Ok(l) => Some(l),
        // A TPM without a firmware log: usable, Tbsi_Get_TCG_Log fails.
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(report(&p.log, &e)),
    };
    let d = sys::tpm::describe(&p);
    let end = TpmEnd { version: d.version_major.unwrap_or(0), interface: interface_of(d.attachment), log };
    Ok((file, end))
}

/// Is `object` a TPM handle's file?
pub(crate) fn end_of(object: &Object) -> Option<&Arc<FileObject>> {
    match object {
        Object::File(f) if f.tpm.is_some() => Some(f),
        _ => None,
    }
}

/// A read or write of the handle: the device takes requests by code only
/// (inferred status).
pub(crate) fn fails_at_once(f: &FileObject) -> Option<NtStatus> {
    f.tpm.as_ref().map(|_| NtStatus::INVALID_DEVICE_REQUEST)
}

/// Is `req` an `NtDeviceIoControlFile` of a TPM handle?
pub(crate) fn serves(b: &NtLayer, req: &NtRequest) -> bool {
    let NtRequest::DeviceIoControlFile { file, .. } = req else { return false };
    !file.is_pseudo() && b.handles.get(*file).is_ok_and(|e| end_of(&e.object).is_some())
}

/// `NtDeviceIoControlFile` of a TPM handle: checked under the lock, then
/// run on the blocking executor (a command may take the chip seconds) and
/// published as a read's data.
pub(crate) fn prepare(b: &mut NtLayer, ctx: &CallCtx, req: NtRequest) -> Result<Prepared, NtStatus> {
    let NtRequest::DeviceIoControlFile { file, notify, io_status, code, input, output, output_length, .. } = req else {
        unreachable!("only NtDeviceIoControlFile")
    };
    let e = b.handles.get(file)?;
    let (object, access) = (e.object.clone(), e.access);
    if !matches!(code, ioctl::SUBMIT | ioctl::INFO | ioctl::LOG) {
        return Err(NtStatus::INVALID_DEVICE_REQUEST);
    }
    let need = io_code::access(code);
    if (need & io_code::FILE_READ_ACCESS != 0 && access.0 & acc::FILE_READ_DATA == 0)
        || (need & io_code::FILE_WRITE_ACCESS != 0 && access.0 & acc::FILE_WRITE_DATA == 0)
    {
        return Err(NtStatus::ACCESS_DENIED);
    }
    if output.addr() == 0 && output_length != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if code == ioctl::SUBMIT && (input.len() < 10 || input.len() > MAX_BUFFER) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let event = crate::files::event_of(b, notify)?;
    let mode = crate::files::mode_of(&object);
    let (apc, port) = crate::files::apc_and_port(&object, notify, mode)?;
    let id = b.pending.prepare(pending::Prepare {
        initiator: *ctx,
        file: object.clone(),
        access,
        mode,
        operation: pending::Operation::Control { code, input, length: output_length as usize, source: None },
        io_status: io_status.addr(),
        buffer: output.addr(),
        event,
        apc,
        port,
        cancellable: false,
    })?;
    let job = b.submit_request(id);
    Ok(Prepared::Block(crate::files::job_op(b, object, access, job)))
}

/// Run a checked code without the NT-layer lock.
pub(crate) fn execute(f: &FileObject, code: u32, input: &[u8], length: usize) -> (pending::IoResult, Vec<u8>) {
    let t = f.tpm.as_ref().expect("a TPM end");
    let r = (|| match code {
        ioctl::SUBMIT => {
            // One command at a time on a descriptor (the kernel pairs each
            // write with the next read): the caller holds the file's I/O
            // lock, as for every control request (`IoOp::run_with`).
            let mut buf = vec![0u8; MAX_BUFFER];
            let n = sys::tpm::submit(&f.file, input, &mut buf).map_err(|_| NtStatus::IO_DEVICE_ERROR)?;
            if n > length {
                return Err(NtStatus::BUFFER_TOO_SMALL);
            }
            buf.truncate(n);
            Ok((n as u64, buf))
        }
        ioctl::INFO => {
            if length < info::SIZE {
                return Err(NtStatus::BUFFER_TOO_SMALL);
            }
            let log_len = t.log.as_ref().map_or(0, |l| l.len() as u32);
            let mut out = vec![0u8; info::SIZE];
            for (at, v) in [
                (info::VERSION, t.version),
                (info::INTERFACE, t.interface),
                (info::REVISION, 0),
                (info::LOG_LENGTH, log_len),
            ] {
                out[at..at + 4].copy_from_slice(&v.to_le_bytes());
            }
            Ok((info::SIZE as u64, out))
        }
        ioctl::LOG => {
            let log = t.log.as_ref().ok_or(NtStatus::NOT_FOUND)?;
            if log.len() > length {
                return Err(NtStatus::BUFFER_TOO_SMALL);
            }
            Ok((log.len() as u64, log.clone()))
        }
        _ => Err(NtStatus::INVALID_DEVICE_REQUEST),
    })();
    match r {
        Ok((information, data)) => (Ok((NtStatus::SUCCESS, information)), data),
        Err(s) => (Err(s), Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_are_informational_and_name_the_optional_group() {
        let denied = io::Error::from_raw_os_error(13);
        assert_eq!(refusal(&denied), NtStatus::ACCESS_DENIED);
        let l = refusal_line(std::path::Path::new("/dev/tpmrm0"), &denied);
        assert!(l.contains("without a TPM, which is normal") && l.contains("Optional") && l.contains("tss"), "{l}");
        let absent = io::Error::from_raw_os_error(2);
        assert_eq!(refusal(&absent), NtStatus::OBJECT_NAME_NOT_FOUND);
        assert!(refusal_line(std::path::Path::new("/dev/tpmrm0"), &absent).contains("no host TPM"));
    }

    #[test]
    fn attachments_map_to_interface_types() {
        use sys::tpm::Attachment as A;
        assert_eq!(interface_of(A::Mmio), iftype::HW);
        assert_eq!(interface_of(A::SerialBus), iftype::SPB);
        assert_eq!(interface_of(A::TrustedFirmware), iftype::TRUSTZONE);
        assert_eq!(interface_of(A::Software), iftype::EMULATOR);
        assert_eq!(interface_of(A::Unknown), iftype::UNKNOWN);
        assert!(is_device_name(r"\device\tpm") && !is_device_name(r"\device\tpm\x"));
    }
}
