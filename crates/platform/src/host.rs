//! Gathers the host facts that [`crate::capability::evaluate`] classifies.
//!
//! This is the only platform module that calls `sys`. Each probe creates the
//! kernel object, reads back what it needs, and closes it, so a probe leaves
//! nothing behind. Display and audio are never initialised here: SDL facts
//! come from the build (see [`crate::capability::SdlFacts`]).

use std::io;
use std::os::unix::fs::FileTypeExt;
use std::path::Path;

use crate::capability::{HostFacts, Outcome, ProbeRequest, REQUIRED_OPCODES, SdlFacts};
use sys::{fd, kernel, notify, process, uring};

const ENOENT: i32 = 2;
const EPERM: i32 = 1;
const EACCES: i32 = 13;
const ENODEV: i32 = 19;
const ENOSYS: i32 = 38;
const EINVAL: i32 = 22;

/// Map an I/O error from a probe to an outcome. `ENOSYS`, `ENOENT` and
/// `ENODEV` mean the interface is absent; `EPERM` and `EACCES` mean it is
/// present but refused; anything else is a failed operation.
pub fn classify(err: &io::Error, what: &str) -> Outcome {
    let text = format!("{what}: {err}");
    match err.raw_os_error() {
        Some(ENOSYS | ENOENT | ENODEV) => Outcome::Missing(text),
        Some(EPERM | EACCES) => Outcome::Denied(text),
        _ => Outcome::Failed(text),
    }
}

fn probe<T>(what: &str, result: io::Result<T>) -> Outcome {
    match result {
        Ok(_) => Outcome::Available,
        Err(e) => classify(&e, what),
    }
}

/// The kernel number of a required io_uring opcode, by its check name.
fn opcode_number(name: &str) -> u8 {
    match name {
        "read" => uring::OP_READ,
        "write" => uring::OP_WRITE,
        "poll_add" => uring::OP_POLL_ADD,
        "timeout" => uring::OP_TIMEOUT,
        "async_cancel" => uring::OP_ASYNC_CANCEL,
        "fsync" => uring::OP_FSYNC,
        "futex_wait" => uring::OP_FUTEX_WAIT,
        other => unreachable!("unlisted io_uring opcode {other}"),
    }
}

/// io_uring setup and the required opcodes, probed on one ring.
fn io_uring() -> (Outcome, Vec<(&'static str, bool)>) {
    let ring = match uring::setup(8) {
        Ok(ring) => ring,
        Err(e) => return (classify(&e, "io_uring_setup"), Vec::new()),
    };
    match uring::opcodes(&ring) {
        Ok(ops) => {
            let supported =
                REQUIRED_OPCODES.iter().map(|(name, _)| (*name, ops.supported(opcode_number(name)))).collect();
            (Outcome::Available, supported)
        }
        Err(e) => (classify(&e, "io_uring_register(IORING_REGISTER_PROBE)"), Vec::new()),
    }
}

/// Syscall User Dispatch (D953), turned on and off on a thread of its own.
/// The kernel refuses an unknown `prctl` option with `EINVAL`, so that is
/// absence here.
fn syscall_user_dispatch() -> Outcome {
    match sys::signals::raw_syscall_dispatch_probe() {
        Ok(()) => Outcome::Available,
        Err(e) if e.raw_os_error() == Some(EINVAL) => {
            Outcome::Missing(format!("prctl(PR_SET_SYSCALL_USER_DISPATCH): {e}; Linux 5.11 has it"))
        }
        Err(e) => classify(&e, "prctl(PR_SET_SYSCALL_USER_DISPATCH)"),
    }
}

/// The host's TPM for tbs.dll (D955): its resource manager and its event
/// log opened and closed (nothing is sent to the chip). Without them
/// programs see a PC without a TPM, which is normal, so each detail says
/// so; group membership is only an optional hint.
fn tpm() -> Outcome {
    let p = sys::tpm::Paths::host();
    let opened = sys::tpm::open_device(&p).map(drop).map_err(|e| (e, &p.device)).and_then(|()| {
        match sys::tpm::open_log(&p) {
            Ok(_) => Ok(()),
            // A TPM without a firmware log is still a TPM.
            Err(e) if e.raw_os_error() == Some(ENOENT) => Ok(()),
            Err(e) => Err((e, &p.log)),
        }
    });
    let (e, path) = match opened {
        Ok(()) => return Outcome::Available,
        Err(x) => x,
    };
    let what = format!("{}", path.display());
    match classify(&e, &what) {
        Outcome::Denied(d) => Outcome::Denied(format!(
            "{d}; programs see a PC without a TPM, which is normal (optional: membership of the group that owns it, \
             usually tss, lets them use it)"
        )),
        Outcome::Missing(d) => Outcome::Missing(format!("{d}; programs see a PC without a TPM")),
        other => other,
    }
}

/// The Wayland socket for this user: `$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY`.
fn wayland_socket() -> Outcome {
    let display = match std::env::var("WAYLAND_DISPLAY") {
        Ok(d) if !d.is_empty() => d,
        _ => return Outcome::Missing("WAYLAND_DISPLAY is not set".into()),
    };
    let runtime = match std::env::var("XDG_RUNTIME_DIR") {
        Ok(d) if !d.is_empty() => d,
        _ => return Outcome::Missing("XDG_RUNTIME_DIR is not set".into()),
    };
    let path = Path::new(&runtime).join(&display);
    match std::fs::metadata(&path) {
        Ok(meta) if meta.file_type().is_socket() => Outcome::Available,
        Ok(_) => Outcome::Missing(format!("{} is not a socket", path.display())),
        Err(e) => Outcome::Missing(format!("{}: {e}", path.display())),
    }
}

/// Probe the host. `requested` only records which optional probes the caller
/// asked for; neither display nor audio is started without it.
pub fn gather(requested: ProbeRequest) -> HostFacts {
    let (io_uring_setup, io_uring_opcodes) = io_uring();
    HostFacts {
        kernel_release: kernel::release().ok(),
        io_uring_setup,
        io_uring_opcodes,
        io_uring_disabled_sysctl: uring::disabled_sysctl(),
        pidfd_open: probe("pidfd_open", process::pidfd_open(std::process::id() as i32)),
        clone3: probe("clone3", process::clone3_present()),
        pidfd_child: probe("clone3(CLONE_PIDFD) and waitid(P_PIDFD)", process::clone3_pidfd_child()),
        io_uring_timeout: probe("io_uring absolute timeout on each clock", uring::timeout_probe()),
        eventfd: probe("eventfd signal and read", notify::eventfd_probe()),
        inotify: probe("inotify", notify::inotify_probe()),
        memfd_seal: probe("memfd_create", fd::memfd_sealable()),
        socketpair: probe("socketpair", fd::socketpair()),
        scm_rights: probe("SCM_RIGHTS", fd::scm_rights_probe()),
        mmap_fixed_noreplace: probe("MAP_FIXED_NOREPLACE", kernel::mmap_fixed_noreplace_probe()),
        syscall_user_dispatch: syscall_user_dispatch(),
        tpm: tpm(),
        wayland_socket: wayland_socket(),
        sdl: sdl_facts(requested),
        audio_pipewire: audio_pipewire(requested),
        requested,
    }
}

/// SDL3 as this build sees it: the linked version and, only when asked, the
/// Wayland driver probe (D228).
fn sdl_facts(requested: ProbeRequest) -> SdlFacts {
    let video_wayland = if requested.display {
        match sys::sdl::probe_video_wayland() {
            Ok(_) => Outcome::Available,
            Err(e) => Outcome::Missing(format!("SDL video (wayland): {e}")),
        }
    } else {
        Outcome::NotRun("display probe not requested".into())
    };
    SdlFacts { version: sys::sdl::version(), video_wayland }
}

/// A PipeWire server answers (D1600); asked only on request.
fn audio_pipewire(requested: ProbeRequest) -> Outcome {
    if !requested.audio {
        return Outcome::NotRun("audio probe not requested".into());
    }
    match sys::audio::probe() {
        Ok(_) => Outcome::Available,
        Err(e) => Outcome::Missing(e),
    }
}
