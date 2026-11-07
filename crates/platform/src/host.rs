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
use sys::{fd, kernel, notify, process, timer, uring};

const ENOENT: i32 = 2;
const EPERM: i32 = 1;
const EACCES: i32 = 13;
const ENODEV: i32 = 19;
const ENOSYS: i32 = 38;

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
/// asked for; SDL display and audio are not started by this function.
pub fn gather(requested: ProbeRequest) -> HostFacts {
    let (io_uring_setup, io_uring_opcodes) = io_uring();
    let timerfd = timer::probe_clocks();
    HostFacts {
        kernel_release: kernel::release().ok(),
        io_uring_setup,
        io_uring_opcodes,
        io_uring_disabled_sysctl: uring::disabled_sysctl(),
        pidfd_open: probe("pidfd_open", process::pidfd_open(std::process::id() as i32)),
        clone3: probe("clone3", process::clone3_present()),
        timerfd: probe("timerfd_create", timerfd),
        eventfd: probe("eventfd2", notify::eventfd()),
        inotify: probe("inotify", notify::inotify_probe()),
        memfd_seal: probe("memfd_create", fd::memfd_sealable()),
        socketpair: probe("socketpair", fd::socketpair()),
        futex_waitv: probe("futex_waitv", kernel::futex_waitv_present()),
        ntsync_device: probe("/dev/ntsync", kernel::ntsync_device()),
        wayland_socket: wayland_socket(),
        sdl: sdl_facts(requested),
        requested,
    }
}

/// SDL3 as this build sees it. Built with the `sdl` feature: the linked version
/// and, only when asked, the Wayland and PipeWire driver probes.
#[cfg(feature = "sdl")]
fn sdl_facts(requested: ProbeRequest) -> SdlFacts {
    let not_asked = |what: &str| Outcome::NotRun(format!("{what} probe not requested"));
    let video_wayland = if requested.display {
        match sys::sdl::probe_video_wayland() {
            Ok(_) => Outcome::Available,
            Err(e) => Outcome::Missing(format!("SDL video (wayland): {e}")),
        }
    } else {
        not_asked("display")
    };
    let audio_pipewire = if requested.audio {
        match sys::sdl::probe_audio_pipewire() {
            Ok(_) => Outcome::Available,
            Err(e) => Outcome::Missing(format!("SDL audio (pipewire): {e}")),
        }
    } else {
        not_asked("audio")
    };
    SdlFacts::Built { version: sys::sdl::version(), video_wayland, audio_pipewire }
}

/// SDL3 is not compiled into this build: the `sdl` feature is off.
#[cfg(not(feature = "sdl"))]
fn sdl_facts(_requested: ProbeRequest) -> SdlFacts {
    SdlFacts::NotBuilt {
        reason: "built without the sdl feature; the pinned SDL is built with `cargo xtask sdl-build` (docs/dependencies.md §5)".into(),
    }
}
