//! Classification of host facts into checks and profiles (M9 Task 02).
//!
//! Every check names the layer it tests, so a report can separate what the
//! kernel offers from what the device, compositor or backend allows and from
//! what a test has actually exercised. A profile is supported only when all
//! its checks are [`Outcome::Available`]. Nothing here touches the host: the
//! inputs are [`HostFacts`], which [`crate::host`] fills in.

use std::fmt;

/// The minimum kernel for M9 (D216).
pub const MINIMUM_KERNEL: Version = Version { major: 7, minor: 3, patch: 0 };
/// The reference kernel that Task 02 pins (D222). Informational only: any
/// kernel at or above [`MINIMUM_KERNEL`] is supported.
pub const REFERENCE_KERNEL: Version = Version { major: 7, minor: 3, patch: 3 };
/// The SDL3 release the build pins (`docs/dependencies.md`).
pub const PINNED_SDL: &str = "3.4.20";

/// A kernel version `major.minor.patch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    /// Parse the numeric prefix of a kernel release such as `7.3.1-1-cachyos`.
    pub fn parse(release: &str) -> Option<Version> {
        let core = release.split(['-', '+', ' ']).next()?;
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next().map_or(Some(0), |p| p.parse().ok())?;
        Some(Version { major, minor, patch })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Whether a check must pass for its profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Requirement {
    Required,
    Optional,
}

impl Requirement {
    pub fn label(self) -> &'static str {
        match self {
            Requirement::Required => "required",
            Requirement::Optional => "optional",
        }
    }
}

/// The layer a check tests. A report keeps them apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// A kernel interface exists (syscall, procfs entry, sysctl).
    KernelAbi,
    /// The device or permission needed to use the interface is present.
    DeviceAccess,
    /// A Wayland compositor is reachable for this user.
    Compositor,
    /// A library built in and selected a backend.
    Backend,
    /// A library version or build configuration matches the pin.
    LibraryVersion,
}

impl Layer {
    pub fn label(self) -> &'static str {
        match self {
            Layer::KernelAbi => "kernel_abi",
            Layer::DeviceAccess => "device_access",
            Layer::Compositor => "compositor",
            Layer::Backend => "backend",
            Layer::LibraryVersion => "library_version",
        }
    }
}

/// The result of one check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The check passed in this run.
    Available,
    /// The kernel, library or device does not provide it.
    Missing(String),
    /// It exists but this user or sandbox may not use it.
    Denied(String),
    /// It exists and was usable, but the operation failed.
    Failed(String),
    /// Not exercised in this run (the probe was not requested, or the
    /// library is not built). Never a pass.
    NotRun(String),
}

impl Outcome {
    pub fn label(&self) -> &'static str {
        match self {
            Outcome::Available => "available",
            Outcome::Missing(_) => "missing",
            Outcome::Denied(_) => "denied",
            Outcome::Failed(_) => "failed",
            Outcome::NotRun(_) => "not_run",
        }
    }

    pub fn detail(&self) -> &str {
        match self {
            Outcome::Available => "",
            Outcome::Missing(d) | Outcome::Denied(d) | Outcome::Failed(d) | Outcome::NotRun(d) => d,
        }
    }

    pub fn is_available(&self) -> bool {
        matches!(self, Outcome::Available)
    }
}

/// One check in the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub id: &'static str,
    pub layer: Layer,
    pub requirement: Requirement,
    pub outcome: Outcome,
}

/// SDL3 as seen by this build. SDL is always linked (D228), so its version is
/// always known. The driver outcomes are used only when the caller asked for
/// those probes; otherwise the report says `NotRun`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdlFacts {
    pub version: String,
    pub video_wayland: Outcome,
    pub audio_pipewire: Outcome,
}

/// Which optional probes the caller asked for. Display and audio are
/// initialised only on request (plan M9 Task 02, item 4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProbeRequest {
    pub display: bool,
    pub audio: bool,
}

/// Facts gathered from the host. Every probe result is an [`Outcome`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostFacts {
    pub kernel_release: Option<String>,
    pub io_uring_setup: Outcome,
    /// Supported state of each required opcode `(name, supported)`. Empty
    /// when `io_uring_setup` did not succeed.
    pub io_uring_opcodes: Vec<(&'static str, bool)>,
    pub io_uring_disabled_sysctl: Option<u32>,
    pub pidfd_open: Outcome,
    pub clone3: Outcome,
    /// `clone3` with `CLONE_PIDFD` and `waitid(P_PIDFD)` on a child (R4).
    pub pidfd_child: Outcome,
    /// An absolute io_uring timeout on each clock completes with `-ETIME`
    /// (R5, D722).
    pub io_uring_timeout: Outcome,
    pub eventfd: Outcome,
    pub inotify: Outcome,
    pub memfd_seal: Outcome,
    pub socketpair: Outcome,
    /// A memfd passed over a socketpair with `SCM_RIGHTS` (R9).
    pub scm_rights: Outcome,
    /// `MAP_FIXED_NOREPLACE` refuses to replace a live mapping (R11).
    pub mmap_fixed_noreplace: Outcome,
    /// Syscall User Dispatch (Linux 5.11), which raw `syscall` instructions
    /// in guest code need to reach ntdll (D953). Optional: without it they
    /// go to Linux.
    pub syscall_user_dispatch: Outcome,
    /// The host's TPM 2.0 and its event log, which tbs.dll uses (D955).
    /// Optional and informational: without it programs see a PC without a
    /// TPM, which is normal.
    pub tpm: Outcome,
    pub wayland_socket: Outcome,
    pub sdl: SdlFacts,
    pub requested: ProbeRequest,
}

/// Check ids. Profiles refer to checks by these names.
pub mod id {
    pub const KERNEL_VERSION: &str = "kernel.version";
    pub const IO_URING_SETUP: &str = "io_uring.setup";
    pub const PIDFD_OPEN: &str = "pidfd.open";
    pub const CLONE3: &str = "clone3.abi";
    pub const PIDFD_CHILD: &str = "pidfd.clone3_child";
    /// An absolute io_uring timeout on each clock expires with `-ETIME`:
    /// the waitable timers' host side (R5, D722).
    pub const IO_URING_TIMEOUT: &str = "io_uring.timeout";
    pub const EVENTFD: &str = "eventfd.create";
    pub const INOTIFY: &str = "inotify.create";
    pub const MEMFD_SEAL: &str = "memfd.seal";
    pub const SOCKETPAIR: &str = "socketpair.seqpacket";
    pub const SCM_RIGHTS: &str = "socketpair.scm_rights";
    pub const MMAP_FIXED_NOREPLACE: &str = "mmap.fixed_noreplace";
    /// Syscall User Dispatch: a guest's raw `syscall` resumes in ntdll
    /// (D953). Optional; no profile requires it.
    pub const SYSCALL_USER_DISPATCH: &str = "syscall.user_dispatch";
    /// The host's TPM for tbs.dll (D955). Optional; no profile requires
    /// it.
    pub const TPM_DEVICE: &str = "tpm.device";
    pub const WAYLAND_SOCKET: &str = "wayland.socket";
    pub const SDL_VERSION: &str = "sdl.version";
    pub const SDL_VIDEO_WAYLAND: &str = "sdl.video.wayland";
    pub const SDL_AUDIO_PIPEWIRE: &str = "sdl.audio.pipewire";
}

/// The io_uring opcodes Task 10's reactor requires (D218): name and check id.
pub const REQUIRED_OPCODES: [(&str, &str); 7] = [
    ("read", "io_uring.op.read"),
    ("write", "io_uring.op.write"),
    ("poll_add", "io_uring.op.poll_add"),
    ("timeout", "io_uring.op.timeout"),
    ("async_cancel", "io_uring.op.async_cancel"),
    // D361: a flush on the reactor.
    ("fsync", "io_uring.op.fsync"),
    // D728: the asynchronous pipe writer's quota wait (D285).
    ("futex_wait", "io_uring.op.futex_wait"),
];

/// The checks every M9 host needs (D216, D218).
pub const LINUX_CORE: &[&str] = &[
    id::KERNEL_VERSION,
    id::IO_URING_SETUP,
    "io_uring.op.read",
    "io_uring.op.write",
    "io_uring.op.poll_add",
    "io_uring.op.timeout",
    "io_uring.op.async_cancel",
    "io_uring.op.fsync",
    "io_uring.op.futex_wait",
    id::PIDFD_OPEN,
    id::CLONE3,
    id::PIDFD_CHILD,
    id::IO_URING_TIMEOUT,
    id::EVENTFD,
    id::INOTIFY,
    id::MEMFD_SEAL,
    id::SOCKETPAIR,
    id::SCM_RIGHTS,
    id::MMAP_FIXED_NOREPLACE,
];

/// A named set of checks that a host must pass for a use case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    pub name: &'static str,
    pub purpose: &'static str,
    pub checks: &'static [&'static str],
}

const GUI_CHECKS: &[&str] = &[
    id::KERNEL_VERSION,
    id::IO_URING_SETUP,
    "io_uring.op.read",
    "io_uring.op.write",
    "io_uring.op.poll_add",
    "io_uring.op.timeout",
    "io_uring.op.async_cancel",
    "io_uring.op.fsync",
    "io_uring.op.futex_wait",
    id::PIDFD_OPEN,
    id::CLONE3,
    id::PIDFD_CHILD,
    id::IO_URING_TIMEOUT,
    id::EVENTFD,
    id::INOTIFY,
    id::MEMFD_SEAL,
    id::SOCKETPAIR,
    id::SCM_RIGHTS,
    id::MMAP_FIXED_NOREPLACE,
    id::WAYLAND_SOCKET,
    id::SDL_VERSION,
    id::SDL_VIDEO_WAYLAND,
];

const AUDIO_CHECKS: &[&str] = &[
    id::KERNEL_VERSION,
    id::IO_URING_SETUP,
    "io_uring.op.read",
    "io_uring.op.write",
    "io_uring.op.poll_add",
    "io_uring.op.timeout",
    "io_uring.op.async_cancel",
    "io_uring.op.fsync",
    "io_uring.op.futex_wait",
    id::PIDFD_OPEN,
    id::CLONE3,
    id::PIDFD_CHILD,
    id::IO_URING_TIMEOUT,
    id::EVENTFD,
    id::INOTIFY,
    id::MEMFD_SEAL,
    id::SOCKETPAIR,
    id::SCM_RIGHTS,
    id::MMAP_FIXED_NOREPLACE,
    id::SDL_VERSION,
    id::SDL_AUDIO_PIPEWIRE,
];

/// The profiles of M9. `console` needs no display and no audio (D220).
pub const PROFILES: &[Profile] = &[
    Profile { name: "linux-core", purpose: "kernel facilities every M9 host needs (D216, D218)", checks: LINUX_CORE },
    Profile { name: "console", purpose: "console-only runs: no display, no audio (D220)", checks: LINUX_CORE },
    Profile { name: "gui-wayland", purpose: "native Wayland windows through SDL3 (D217)", checks: GUI_CHECKS },
    Profile { name: "audio-pipewire", purpose: "audio through SDL3 PipeWire (D217)", checks: AUDIO_CHECKS },
];

/// The classified result of a profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileResult {
    pub name: &'static str,
    pub purpose: &'static str,
    pub supported: bool,
    /// `id: outcome detail` for every check that is not available.
    pub missing: Vec<String>,
}

/// The classified host report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub kernel_release: Option<String>,
    pub kernel_version: Option<Version>,
    pub checks: Vec<Check>,
    pub profiles: Vec<ProfileResult>,
    pub sdl: SdlReport,
}

/// The SDL summary of a report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdlReport {
    pub version: String,
    pub pinned: &'static str,
}

impl Report {
    /// Whether the required host profile passes. `doctor` exits with this.
    pub fn linux_core_supported(&self) -> bool {
        self.profile("linux-core").is_some_and(|p| p.supported)
    }

    pub fn profile(&self, name: &str) -> Option<&ProfileResult> {
        self.profiles.iter().find(|p| p.name == name)
    }

    pub fn check(&self, id: &str) -> Option<&Check> {
        self.checks.iter().find(|c| c.id == id)
    }
}

fn check(id: &'static str, layer: Layer, requirement: Requirement, outcome: Outcome) -> Check {
    Check { id, layer, requirement, outcome }
}

fn from_probe(id: &'static str, layer: Layer, outcome: &Outcome) -> Check {
    check(id, layer, Requirement::Required, outcome.clone())
}

/// Classify facts into checks, profiles and the SDL summary. Pure: the same
/// facts always give the same report.
pub fn evaluate(facts: &HostFacts) -> Report {
    let kernel_version = facts.kernel_release.as_deref().and_then(Version::parse);
    let kernel_outcome = match (&facts.kernel_release, kernel_version) {
        (None, _) => Outcome::Missing("kernel release is unreadable from /proc/sys/kernel/osrelease".into()),
        (Some(r), None) => Outcome::Failed(format!("kernel release {r:?} has no version")),
        (Some(_), Some(v)) if v < MINIMUM_KERNEL => {
            Outcome::Missing(format!("kernel {v} is below the {MINIMUM_KERNEL} minimum (D216)"))
        }
        (Some(_), Some(_)) => Outcome::Available,
    };

    let mut checks = vec![check(id::KERNEL_VERSION, Layer::KernelAbi, Requirement::Required, kernel_outcome)];

    let setup = &facts.io_uring_setup;
    let setup_detail = match facts.io_uring_disabled_sysctl {
        Some(v) if !setup.is_available() => format!("{} (kernel.io_uring_disabled = {v})", setup.detail()),
        _ => setup.detail().to_owned(),
    };
    let setup_outcome = match setup {
        Outcome::Available => Outcome::Available,
        Outcome::Missing(_) => Outcome::Missing(setup_detail),
        Outcome::Denied(_) => Outcome::Denied(setup_detail),
        Outcome::Failed(_) => Outcome::Failed(setup_detail),
        Outcome::NotRun(_) => Outcome::NotRun(setup_detail),
    };
    checks.push(from_probe(id::IO_URING_SETUP, Layer::KernelAbi, &setup_outcome));

    for (name, check_id) in REQUIRED_OPCODES {
        let outcome = if !setup.is_available() {
            Outcome::NotRun("io_uring_setup did not succeed".into())
        } else {
            match facts.io_uring_opcodes.iter().find(|(n, _)| *n == name) {
                Some((_, true)) => Outcome::Available,
                Some((_, false)) => {
                    Outcome::Missing(format!("kernel does not implement IORING_OP_{}", name.to_uppercase()))
                }
                None => Outcome::NotRun("opcode probe did not run".into()),
            }
        };
        checks.push(check(check_id, Layer::KernelAbi, Requirement::Required, outcome));
    }
    let timeout = if setup.is_available() {
        facts.io_uring_timeout.clone()
    } else {
        Outcome::NotRun("io_uring_setup did not succeed".into())
    };
    checks.push(check(id::IO_URING_TIMEOUT, Layer::KernelAbi, Requirement::Required, timeout));

    checks.push(from_probe(id::PIDFD_OPEN, Layer::KernelAbi, &facts.pidfd_open));
    checks.push(from_probe(id::CLONE3, Layer::KernelAbi, &facts.clone3));
    checks.push(from_probe(id::PIDFD_CHILD, Layer::KernelAbi, &facts.pidfd_child));
    checks.push(from_probe(id::EVENTFD, Layer::KernelAbi, &facts.eventfd));
    checks.push(from_probe(id::INOTIFY, Layer::KernelAbi, &facts.inotify));
    checks.push(from_probe(id::MEMFD_SEAL, Layer::KernelAbi, &facts.memfd_seal));
    checks.push(from_probe(id::SOCKETPAIR, Layer::KernelAbi, &facts.socketpair));
    checks.push(from_probe(id::SCM_RIGHTS, Layer::KernelAbi, &facts.scm_rights));
    checks.push(from_probe(id::MMAP_FIXED_NOREPLACE, Layer::KernelAbi, &facts.mmap_fixed_noreplace));
    checks.push(check(
        id::SYSCALL_USER_DISPATCH,
        Layer::KernelAbi,
        Requirement::Optional,
        facts.syscall_user_dispatch.clone(),
    ));
    checks.push(check(id::TPM_DEVICE, Layer::DeviceAccess, Requirement::Optional, facts.tpm.clone()));
    checks.push(check(id::WAYLAND_SOCKET, Layer::Compositor, Requirement::Required, facts.wayland_socket.clone()));

    let version_outcome = if facts.sdl.version == PINNED_SDL {
        Outcome::Available
    } else {
        Outcome::Failed(format!("SDL {} is built; the pin is {PINNED_SDL}", facts.sdl.version))
    };
    let video_outcome = if facts.requested.display {
        facts.sdl.video_wayland.clone()
    } else {
        Outcome::NotRun("display probe not requested (--probe-display)".into())
    };
    let audio_outcome = if facts.requested.audio {
        facts.sdl.audio_pipewire.clone()
    } else {
        Outcome::NotRun("audio probe not requested (--probe-audio)".into())
    };
    checks.push(check(id::SDL_VERSION, Layer::LibraryVersion, Requirement::Required, version_outcome));
    checks.push(check(id::SDL_VIDEO_WAYLAND, Layer::Backend, Requirement::Required, video_outcome));
    checks.push(check(id::SDL_AUDIO_PIPEWIRE, Layer::Backend, Requirement::Required, audio_outcome));

    let profiles = PROFILES
        .iter()
        .map(|p| {
            let mut missing = Vec::new();
            for cid in p.checks {
                let c = checks.iter().find(|c| c.id == *cid).expect("every profile check is defined");
                if !c.outcome.is_available() {
                    missing
                        .push(format!("{}: {} {}", c.id, c.outcome.label(), c.outcome.detail()).trim_end().to_owned());
                }
            }
            ProfileResult { name: p.name, purpose: p.purpose, supported: missing.is_empty(), missing }
        })
        .collect();

    Report {
        kernel_release: facts.kernel_release.clone(),
        kernel_version,
        checks,
        profiles,
        sdl: SdlReport { version: facts.sdl.version.clone(), pinned: PINNED_SDL },
    }
}

/// Facts for a host where everything the M9 core needs is present, with the
/// pinned SDL and both backends available. Used by the tests and as a reference
/// point.
#[cfg(test)]
pub(crate) fn healthy_facts() -> HostFacts {
    HostFacts {
        kernel_release: Some("7.3.1-1-cachyos".into()),
        io_uring_setup: Outcome::Available,
        io_uring_opcodes: REQUIRED_OPCODES.iter().map(|(n, _)| (*n, true)).collect(),
        io_uring_disabled_sysctl: Some(0),
        pidfd_open: Outcome::Available,
        clone3: Outcome::Available,
        io_uring_timeout: Outcome::Available,
        eventfd: Outcome::Available,
        inotify: Outcome::Available,
        memfd_seal: Outcome::Available,
        socketpair: Outcome::Available,
        pidfd_child: Outcome::Available,
        scm_rights: Outcome::Available,
        mmap_fixed_noreplace: Outcome::Available,
        syscall_user_dispatch: Outcome::Available,
        tpm: Outcome::Available,
        wayland_socket: Outcome::Available,
        sdl: SdlFacts {
            version: PINNED_SDL.into(),
            video_wayland: Outcome::Available,
            audio_pipewire: Outcome::Available,
        },
        requested: ProbeRequest { display: true, audio: true },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile<'a>(r: &'a Report, name: &str) -> &'a ProfileResult {
        r.profile(name).expect("profile exists")
    }

    #[test]
    fn version_parses_distribution_release_strings() {
        assert_eq!(Version::parse("7.3.1-1-cachyos"), Some(Version { major: 7, minor: 3, patch: 1 }));
        assert_eq!(Version::parse("6.8.0"), Some(Version { major: 6, minor: 8, patch: 0 }));
        assert_eq!(Version::parse("7.3"), Some(Version { major: 7, minor: 3, patch: 0 }));
        assert_eq!(Version::parse("garbage"), None);
        assert!(Version::parse("7.2.15").unwrap() < MINIMUM_KERNEL);
    }

    #[test]
    fn a_healthy_host_supports_core_console_and_gui_and_audio() {
        let r = evaluate(&healthy_facts());
        assert!(r.linux_core_supported());
        assert!(profile(&r, "console").supported, "console needs no display (D220)");
        assert!(profile(&r, "gui-wayland").supported);
        assert!(profile(&r, "audio-pipewire").supported);
        assert_eq!(r.sdl.version, PINNED_SDL);
    }

    #[test]
    fn a_host_that_did_not_probe_display_or_audio_claims_neither_profile() {
        let mut f = healthy_facts();
        f.requested = ProbeRequest::default();
        let r = evaluate(&f);
        assert!(r.linux_core_supported());
        let gui = profile(&r, "gui-wayland");
        assert!(!gui.supported, "no display probe, so no GUI claim");
        assert!(gui.missing.iter().any(|m| m.starts_with("sdl.video.wayland: not_run")));
        assert!(profile(&r, "audio-pipewire").missing.iter().any(|m| m.starts_with("sdl.audio.pipewire: not_run")));
    }

    #[test]
    fn an_unavailable_io_uring_module_fails_linux_core_with_a_precise_reason() {
        let mut f = healthy_facts();
        f.io_uring_setup = Outcome::Missing("io_uring_setup: kernel does not implement the call (ENOSYS)".into());
        f.io_uring_opcodes.clear();
        f.io_uring_disabled_sysctl = None;
        let r = evaluate(&f);
        assert!(!r.linux_core_supported());
        let core = profile(&r, "linux-core");
        assert!(core.missing.iter().any(|m| m.starts_with("io_uring.setup: missing") && m.contains("ENOSYS")));
        assert!(core.missing.iter().any(|m| m.starts_with("io_uring.op.read: not_run")));
    }

    #[test]
    fn io_uring_disabled_by_sysctl_names_the_sysctl() {
        let mut f = healthy_facts();
        f.io_uring_setup = Outcome::Denied("io_uring_setup: access denied (EPERM)".into());
        f.io_uring_opcodes.clear();
        f.io_uring_disabled_sysctl = Some(2);
        let r = evaluate(&f);
        let setup = r.check(id::IO_URING_SETUP).unwrap();
        assert_eq!(setup.outcome.label(), "denied");
        assert!(setup.outcome.detail().contains("kernel.io_uring_disabled = 2"), "{}", setup.outcome.detail());
        assert!(!r.linux_core_supported());
    }

    #[test]
    fn a_kernel_below_the_minimum_is_unsupported() {
        let mut f = healthy_facts();
        f.kernel_release = Some("7.2.15".into());
        let r = evaluate(&f);
        assert_eq!(r.check(id::KERNEL_VERSION).unwrap().outcome.label(), "missing");
        assert!(!r.linux_core_supported());
    }

    #[test]
    fn a_missing_opcode_fails_the_reactor_profile_and_names_it() {
        let mut f = healthy_facts();
        for entry in f.io_uring_opcodes.iter_mut() {
            if entry.0 == "write" {
                entry.1 = false;
            }
        }
        let r = evaluate(&f);
        assert!(!r.linux_core_supported());
        assert!(profile(&r, "linux-core").missing.iter().any(|m| m.starts_with("io_uring.op.write: missing")));
    }

    #[test]
    fn absent_display_leaves_console_supported_and_gui_unsupported() {
        let mut f = healthy_facts();
        f.wayland_socket = Outcome::Missing("WAYLAND_DISPLAY is not set".into());
        f.sdl = SdlFacts {
            version: PINNED_SDL.into(),
            video_wayland: Outcome::Missing("no Wayland compositor reachable".into()),
            audio_pipewire: Outcome::Available,
        };
        let r = evaluate(&f);
        assert!(r.linux_core_supported());
        assert!(profile(&r, "console").supported);
        let gui = profile(&r, "gui-wayland");
        assert!(!gui.supported);
        assert!(gui.missing.iter().any(|m| m.starts_with("wayland.socket: missing")));
        assert!(gui.missing.iter().any(|m| m.starts_with("sdl.video.wayland: missing")));
    }

    #[test]
    fn absent_audio_leaves_core_supported_and_audio_unsupported() {
        let mut f = healthy_facts();
        f.sdl = SdlFacts {
            version: PINNED_SDL.into(),
            video_wayland: Outcome::Available,
            audio_pipewire: Outcome::Missing("PipeWire is not loadable".into()),
        };
        let r = evaluate(&f);
        assert!(r.linux_core_supported());
        let audio = profile(&r, "audio-pipewire");
        assert!(!audio.supported);
        assert!(audio.missing.iter().any(|m| m.starts_with("sdl.audio.pipewire: missing")));
    }

    #[test]
    fn a_pinned_sdl_with_both_backends_supports_the_gui_and_audio_profiles() {
        let mut f = healthy_facts();
        f.sdl = SdlFacts {
            version: PINNED_SDL.into(),
            video_wayland: Outcome::Available,
            audio_pipewire: Outcome::Available,
        };
        let r = evaluate(&f);
        assert!(profile(&r, "gui-wayland").supported);
        assert!(profile(&r, "audio-pipewire").supported);
    }

    #[test]
    fn a_different_sdl_build_fails_the_pin() {
        let mut f = healthy_facts();
        f.sdl = SdlFacts {
            version: "3.4.18".into(),
            video_wayland: Outcome::Available,
            audio_pipewire: Outcome::Available,
        };
        let r = evaluate(&f);
        assert_eq!(r.check(id::SDL_VERSION).unwrap().outcome.label(), "failed");
        assert!(!profile(&r, "gui-wayland").supported);
    }

    #[test]
    fn each_new_kernel_probe_is_required_by_linux_core() {
        type Breaker = fn(&mut HostFacts);
        let cases: [(&str, Breaker); 4] = [
            (id::PIDFD_CHILD, |f| f.pidfd_child = Outcome::Failed("waitid(P_PIDFD) reported 1".into())),
            (id::IO_URING_TIMEOUT, |f| {
                f.io_uring_timeout = Outcome::Failed("an io_uring timeout completed with -22 instead of -ETIME".into())
            }),
            (id::SCM_RIGHTS, |f| f.scm_rights = Outcome::Failed("received a different file".into())),
            (id::MMAP_FIXED_NOREPLACE, |f| {
                f.mmap_fixed_noreplace = Outcome::Failed("kernel accepted MAP_FIXED_NOREPLACE".into())
            }),
        ];
        for (check_id, break_it) in cases {
            let mut f = healthy_facts();
            break_it(&mut f);
            let r = evaluate(&f);
            assert!(!r.linux_core_supported(), "{check_id} must fail linux-core");
            assert!(
                profile(&r, "linux-core").missing.iter().any(|m| m.starts_with(check_id)),
                "{check_id} is named in the missing list"
            );
        }
    }

    #[test]
    fn a_ring_without_futex_wait_fails_every_profile_and_names_the_opcode() {
        // D728: a host whose ring lacks IORING_OP_FUTEX_WAIT is unsupported.
        let mut f = healthy_facts();
        for entry in f.io_uring_opcodes.iter_mut() {
            if entry.0 == "futex_wait" {
                entry.1 = false;
            }
        }
        let r = evaluate(&f);
        assert!(!r.linux_core_supported());
        let check = r.check("io_uring.op.futex_wait").expect("the opcode has a check");
        assert_eq!(check.requirement, Requirement::Required);
        assert_eq!(check.outcome, Outcome::Missing("kernel does not implement IORING_OP_FUTEX_WAIT".into()));
        for p in PROFILES {
            assert!(
                profile(&r, p.name).missing.iter().any(|m| m.starts_with("io_uring.op.futex_wait: missing")),
                "{} names the opcode",
                p.name
            );
        }
    }

    #[test]
    fn no_usable_tpm_is_reported_but_needed_by_no_profile() {
        // D955: programs then see a PC without a TPM, which is normal.
        let mut f = healthy_facts();
        f.tpm = Outcome::Denied("/dev/tpmrm0: Permission denied (os error 13); programs see a PC without a TPM".into());
        let r = evaluate(&f);
        let check = r.check(id::TPM_DEVICE).expect("the probe has a check");
        assert_eq!((check.requirement, check.layer), (Requirement::Optional, Layer::DeviceAccess));
        for p in PROFILES {
            assert!(profile(&r, p.name).missing.iter().all(|m| !m.starts_with(id::TPM_DEVICE)), "{}", p.name);
        }
        assert!(r.linux_core_supported());
    }

    #[test]
    fn no_syscall_user_dispatch_is_reported_but_needed_by_no_profile() {
        // D953: raw syscalls then go to Linux, as before; the host is still
        // supported.
        let mut f = healthy_facts();
        f.syscall_user_dispatch = Outcome::Missing("prctl(PR_SET_SYSCALL_USER_DISPATCH): Invalid argument".into());
        let r = evaluate(&f);
        let check = r.check(id::SYSCALL_USER_DISPATCH).expect("the probe has a check");
        assert_eq!(check.requirement, Requirement::Optional);
        assert_eq!(check.outcome.label(), "missing");
        for p in PROFILES {
            assert!(
                profile(&r, p.name).missing.iter().all(|m| !m.starts_with(id::SYSCALL_USER_DISPATCH)),
                "{}",
                p.name
            );
        }
        assert!(r.linux_core_supported());
    }

    #[test]
    fn the_futex_waitv_probe_is_gone() {
        // D728: nothing uses futex_waitv (D727 row 17), so doctor does not report it.
        let r = evaluate(&healthy_facts());
        assert!(r.checks.iter().all(|c| !c.id.contains("futex_waitv")));
    }

    #[test]
    fn a_not_requested_display_probe_is_not_run_rather_than_passed() {
        let mut f = healthy_facts();
        f.requested = ProbeRequest::default();
        f.sdl = SdlFacts {
            version: PINNED_SDL.into(),
            video_wayland: Outcome::Available,
            audio_pipewire: Outcome::Available,
        };
        let r = evaluate(&f);
        assert_eq!(r.check(id::SDL_VIDEO_WAYLAND).unwrap().outcome.label(), "not_run");
        assert!(!profile(&r, "gui-wayland").supported);
    }
}
