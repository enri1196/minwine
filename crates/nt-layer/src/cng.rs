//! `\Device\CNG` and `NtDeviceIoControlFile` (M9 Task 35, D571, D575): the
//! device `bcrypt.dll` asks for random bytes with `IOCTL_KSEC_RNG`, as on
//! Windows, and the call's answers on the other objects native runs r1 and
//! r2 showed.
//!
//! The device holds no host descriptor (invariant 3). A served code is a
//! Task 09 request on the blocking executor, as `NtFsControlFile`'s codes
//! are (D255, D302): checked under the NT-layer lock, its bytes produced
//! without it, then published as a read's data, the `IO_STATUS_BLOCK`, the
//! event and the APC. Every refusal is returned only (the block untouched,
//! the event not set), as every failing line of the runs shows.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use nt_abi::NtRequest;
use nt_types::NtStatus;
use nt_types::file::{access as acc, ioctl, options as opt};

use crate::files::Prepared;
use crate::handles::{DeviceFile, Object};
use crate::{CallCtx, NtLayer, pending};

/// `\Device\CNG`'s object: which open it is, and its synchronous options, which
/// `FileModeInformation` reports (`cng-file-info-mode`, D575 item 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CngDevice {
    pub file: DeviceFile,
    pub mode: u32,
}

/// The access masks the device grants: the union of those r1 and r2
/// accepted (D575 item 2): `FILE_READ_DATA`, `FILE_WRITE_DATA`,
/// `FILE_READ_EA`, `FILE_READ_ATTRIBUTES`, `READ_CONTROL`, `SYNCHRONIZE`.
pub const ACCEPTED_ACCESS: u32 = 0x0012_008B;

/// The largest output a random request fills: minwine's bound, the largest
/// read it serves (`Limits::max_io_len`); Windows' is its pool quota (D575
/// item 5).
pub const MAX_OUTPUT: u32 = 64 << 20;

/// The chunk random bytes are produced in (D575 item 6).
pub const CHUNK: usize = 64 << 10;

/// `NtCreateFile`/`NtOpenFile` of `\Device\CNG` (D575 item 2), after the
/// usual option and access checks: `access` is the mapped mask.
pub(crate) fn open(access: u32, options: u32) -> Result<Object, NtStatus> {
    if access == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    if access & !ACCEPTED_ACCESS != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let mode = options & (opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT);
    Ok(Object::CngDevice(CngDevice { file: DeviceFile::new(), mode }))
}

// ------------------------------------------------------------ entropy

/// Where random bytes come from (D571 item 5, D575 item 7). Production uses
/// [`HostEntropy`]; tests install sources that fail.
pub trait EntropySource: Send + Sync + std::fmt::Debug {
    /// Fill all of `buf`, or fail.
    fn fill(&self, buf: &mut [u8]) -> std::io::Result<()>;
}

/// The host kernel's `getrandom` ([`sys::random::fill`]).
#[derive(Debug, Default)]
pub struct HostEntropy;

impl EntropySource for HostEntropy {
    fn fill(&self, buf: &mut [u8]) -> std::io::Result<()> {
        sys::random::fill(buf)
    }
}

/// What a random request takes to its executor: the source, and the way to
/// report the process's first failure (one diagnostics line, D575 item 7).
#[derive(Clone)]
pub struct Entropy {
    source: Arc<dyn EntropySource>,
    report: Arc<dyn Fn(&str) + Send + Sync>,
    reported: Arc<AtomicBool>,
}

impl Entropy {
    pub(crate) fn new(
        source: Arc<dyn EntropySource>,
        report: Arc<dyn Fn(&str) + Send + Sync>,
        reported: Arc<AtomicBool>,
    ) -> Self {
        Entropy { source, report, reported }
    }
}

impl PartialEq for Entropy {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.source, &other.source)
    }
}

impl Eq for Entropy {}

impl std::fmt::Debug for Entropy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Entropy")
    }
}

/// Run a random request without the NT-layer lock: `length` bytes from the
/// source in [`CHUNK`]s. A failure is `STATUS_UNSUCCESSFUL` with no bytes
/// (an immediate failure: nothing reaches the guest), and the staging
/// already filled is zeroed before it is dropped.
pub(crate) fn execute(length: usize, e: &Entropy) -> (pending::IoResult, Vec<u8>) {
    let mut data = vec![0u8; length];
    for chunk in data.chunks_mut(CHUNK) {
        if let Err(err) = e.source.fill(chunk) {
            wipe(&mut data);
            if !e.reported.swap(true, Ordering::Relaxed) {
                (e.report)(&format!("\\Device\\CNG: the host refused random bytes ({err}); the request fails"));
            }
            return (Err(NtStatus::UNSUCCESSFUL), Vec::new());
        }
    }
    (Ok((NtStatus::SUCCESS, length as u64)), data)
}

/// Zero random bytes before their buffer is released (D569 item 6, D575
/// item 6).
pub(crate) fn wipe(data: &mut [u8]) {
    data.fill(0);
    std::hint::black_box(&*data);
    std::sync::atomic::compiler_fence(Ordering::SeqCst);
}

// ------------------------------------------------------------ the call

/// The answer of each `FILE_DEVICE_KSEC` code on `\Device\CNG` that is not
/// served (D575 item 5, `cng-sweep-*`, r1 and r2).
fn refused(code: u32) -> NtStatus {
    match code {
        // Succeed on Windows (METHOD_OUT_DIRECT functions 3 to 8 and 30);
        // undocumented in the material read, not computed here.
        0x0039_000E | 0x0039_0012 | 0x0039_0016 | 0x0039_001A | 0x0039_001E | 0x0039_0022 | 0x0039_007A => {
            NtStatus::NOT_IMPLEMENTED
        }
        0x0039_0024 | 0x0039_0040 | 0x0039_0044 | 0x0039_0048 | 0x0039_0064 | 0x0039_007E => NtStatus::ACCESS_DENIED,
        0x0039_0073 | 0x0039_0074 | 0x0039_0084 => NtStatus::INVALID_PARAMETER,
        _ => NtStatus::NOT_SUPPORTED,
    }
}

/// `NtDeviceIoControlFile` (D575 items 4 to 6): checked under the lock, a
/// served code handed to the blocking executor.
pub(crate) fn prepare(b: &mut NtLayer, ctx: &CallCtx, req: NtRequest) -> Result<Prepared, NtStatus> {
    let NtRequest::DeviceIoControlFile {
        file,
        notify,
        io_status,
        code,
        input: _,
        input_length,
        output,
        output_length,
        ..
    } = req
    else {
        unreachable!("only NtDeviceIoControlFile")
    };
    if file.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(file)?;
    let (object, access) = (e.object.clone(), e.access);
    match &object {
        Object::CngDevice(_) => {}
        Object::NullDevice(_) | Object::Socket(_) => return Err(NtStatus::INVALID_DEVICE_REQUEST),
        Object::File(f) if !f.is_dir && f.pipe.is_none() => return Err(NtStatus::INVALID_PARAMETER),
        // Not observed (D575 item 4): a later task records Windows' answers.
        Object::File(_) | Object::StdStream(_) | Object::NamedPipeRoot(_) | Object::Console(_) => {
            return Err(NtStatus::NOT_IMPLEMENTED);
        }
        Object::Process
        | Object::Thread(_)
        | Object::Sync(_)
        | Object::Section(_)
        | Object::IoCompletion(_)
        | Object::Child(_)
        | Object::ChildThread(_)
        | Object::Key(_)
        | Object::Token(_)
        | Object::Job(_)
        | Object::GpuShared(_)
        | Object::KeyedEvent(_)
        | Object::Namespace(_)
        | Object::Base(_) => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    }
    // The code's access bits against the handle (`cng-ioctl-variant`).
    let need = ioctl::access(code);
    if (need & ioctl::FILE_READ_ACCESS != 0 && access.0 & acc::FILE_READ_DATA == 0)
        || (need & ioctl::FILE_WRITE_ACCESS != 0 && access.0 & acc::FILE_WRITE_DATA == 0)
    {
        return Err(NtStatus::ACCESS_DENIED);
    }
    if !matches!(code, ioctl::KSEC_RNG | ioctl::KSEC_RNG_REKEY) {
        return Err(refused(code));
    }
    if output.addr() == 0 && output_length != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if output_length == 0 && input_length == 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if output_length > MAX_OUTPUT {
        return Err(NtStatus::INSUFFICIENT_RESOURCES);
    }
    let event = crate::files::event_of(b, notify)?;
    let mode = crate::files::mode_of(&object);
    let (apc, port) = crate::files::apc_and_port(&object, notify, mode)?;
    let entropy = Entropy::new(b.entropy.clone(), Arc::new(b.diagnostics.line_writer()), b.entropy_reported.clone());
    let id = b.pending.prepare(pending::Prepare {
        initiator: *ctx,
        file: object.clone(),
        access,
        mode,
        operation: pending::Operation::Random { length: output_length as usize, entropy },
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sweep_answers_and_the_served_codes() {
        // r1 and r2's cng-sweep lines: every other code is the common answer.
        assert_eq!(refused(0x0039_0000), NtStatus::NOT_SUPPORTED);
        assert_eq!(refused(0x0039_0005), NtStatus::NOT_SUPPORTED, "another method of function 1");
        assert_eq!(refused(0x0039_4004), NtStatus::NOT_SUPPORTED);
        assert_eq!(refused(0x0039_0024), NtStatus::ACCESS_DENIED);
        assert_eq!(refused(0x0039_0084), NtStatus::INVALID_PARAMETER);
        assert_eq!(refused(0x0039_000E), NtStatus::NOT_IMPLEMENTED, "Windows succeeds; not computed here");
        assert_eq!(refused(0x0022_0000), NtStatus::NOT_SUPPORTED, "another device type");
        let common = (0..256u32)
            .map(|i| 0x0039_0000 | ((i >> 2) << 2) | (i & 3))
            .filter(|&c| !matches!(c, ioctl::KSEC_RNG | ioctl::KSEC_RNG_REKEY) && refused(c) == NtStatus::NOT_SUPPORTED)
            .count();
        assert_eq!(common, 238, "cng-sweep-common count=238");
    }

    #[test]
    fn opening_grants_the_accepted_masks_only() {
        assert_eq!(open(0, 0).unwrap_err(), NtStatus::ACCESS_DENIED);
        for a in [0x0010_0001, 0x1, 0x0012_0089, 0x0010_0002] {
            assert!(open(a, 0).is_ok(), "{a:#x}");
        }
        // GENERIC_READ | GENERIC_WRITE mapped, and FILE_ALL_ACCESS (MAXIMUM_ALLOWED).
        assert_eq!(open(0x0012_019F, 0x20).unwrap_err(), NtStatus::INVALID_PARAMETER);
        assert_eq!(open(acc::FILE_ALL_ACCESS, 0x20).unwrap_err(), NtStatus::INVALID_PARAMETER);
        let Ok(Object::CngDevice(d)) = open(0x0010_0001, 0x20 | 0x40) else { panic!() };
        assert_eq!(d.mode, 0x20, "only the synchronous options are kept");
    }

    #[derive(Debug)]
    struct Failing;
    impl EntropySource for Failing {
        fn fill(&self, _: &mut [u8]) -> std::io::Result<()> {
            Err(std::io::Error::from_raw_os_error(38))
        }
    }

    #[test]
    fn a_failure_reports_once_and_returns_no_bytes() {
        let lines = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let l = lines.clone();
        let e = Entropy::new(
            Arc::new(Failing),
            Arc::new(move |m: &str| l.lock().unwrap().push(m.to_string())),
            Arc::new(AtomicBool::new(false)),
        );
        for _ in 0..3 {
            let (r, data) = execute(100, &e);
            assert_eq!(r, Err(NtStatus::UNSUCCESSFUL));
            assert!(data.is_empty());
        }
        assert_eq!(lines.lock().unwrap().len(), 1, "the first failure only");
        let ok = Entropy::new(Arc::new(HostEntropy), Arc::new(|_: &str| {}), Arc::new(AtomicBool::new(false)));
        let (r, data) = execute(CHUNK * 3 + 1, &ok);
        assert_eq!(r, Ok((NtStatus::SUCCESS, (CHUNK * 3 + 1) as u64)));
        assert!(data.iter().any(|&x| x != 0));
        let mut w = vec![9u8; 10];
        wipe(&mut w);
        assert_eq!(w, vec![0; 10]);
    }
}
