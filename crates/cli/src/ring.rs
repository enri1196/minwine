//! `--gateway=ring`: the process split (plan §5 M5, D63 to D67).
//!
//! The broker side ([`run_broker`]) builds the broker and the ring, forks
//! and execs `minwine __guest`, serves the child's calls and turns how it
//! ended into an exit code. The child side ([`guest_main`]) maps the ring
//! from fd 3 and runs the guest process behind `RingGateway`.

use std::os::fd::OwnedFd;
use std::sync::Arc;

use gateway::InProcessGateway;
use gateway::ring::{Bootstrap, Outcome, RingGateways, RingServer, Verdict};
use guest_mem::ProcessVmMemory;
use nt_abi::Limits;
use nt_types::NtStatus;
use nt_types::layout::{GUEST_END, GUEST_START};
use sys::ring::process::{self, ChildStatus};
use sys::ring::{ExitRecord, Ring, exit_kind};

/// The child's argv: fixed, so nothing of the broker reaches it (D63).
const GUEST_ARGV: [&std::ffi::CStr; 2] = [c"minwine", c"__guest"];

/// Exit status of a child that has no usable ring: it cannot report
/// anything else.
const EXIT_NO_RING: i32 = 2;

/// Check that this host lets the broker read the child's memory (D65).
pub fn check_ptrace_scope() -> Result<(), String> {
    match process::ptrace_scope() {
        Some(n @ (2 | 3)) => Err(format!(
            "Yama ptrace_scope is {n}, so the broker cannot access the guest's memory (process_vm_readv); \
             the split gateway needs 0 or 1 (/proc/sys/kernel/yama/ptrace_scope), or run with --gateway=inproc"
        )),
        _ => Ok(()),
    }
}

/// Run `cfg` in a guest child. `exe` is this binary, opened at startup.
/// Returns the exit code, after printing why the child ended if it did
/// not exit through the broker.
pub fn run_broker(cfg: &runtime::RunConfig, exe: &OwnedFd) -> Result<i32, String> {
    check_ptrace_scope()?;
    let nproc = runtime::number_of_processors();
    let nt_layer = runtime::nt_layer(cfg, nproc).map_err(|e| e.to_string())?;
    let boot = runtime::bootstrap(cfg, &nt_layer, nproc);
    let ring = Arc::new(Ring::create(&boot.encode()).map_err(|e| format!("creating the ring: {e}"))?);
    let child = process::spawn_guest(exe, &ring, &GUEST_ARGV).map_err(|e| format!("starting the guest: {e}"))?;
    // Guest memory is the child's, and only its guest range (D65).
    let mem = Arc::new(ProcessVmMemory::restricted(child.pid(), std::iter::once(GUEST_START..GUEST_END)));
    let core = Arc::new(InProcessGateway::new(nt_layer, mem, Limits::default()));
    let outcome = RingServer::new(ring, core, boot.process_id, boot.main_thread_id).serve(child);
    Ok(exit_code(&outcome))
}

fn signal_name(sig: i32) -> String {
    let name = match sig {
        1 => "SIGHUP",
        2 => "SIGINT",
        3 => "SIGQUIT",
        4 => "SIGILL",
        5 => "SIGTRAP",
        6 => "SIGABRT",
        7 => "SIGBUS",
        8 => "SIGFPE",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        13 => "SIGPIPE",
        14 => "SIGALRM",
        15 => "SIGTERM",
        31 => "SIGSYS",
        _ => return format!("signal {sig}"),
    };
    name.into()
}

/// The guest's text in an exit record, as a `minwine[guest]:` line.
fn print_record_message(r: &ExitRecord) {
    if !r.message.is_empty() {
        eprintln!("{}{}", nt_layer::diag::PREFIX, nt_layer::diag::sanitize(&r.message));
    }
}

/// The exit code, in the order of D66: the broker's own verdict, the
/// status the broker recorded, the exit record, the child's plain exit,
/// then a signal death as 128 + signal.
pub fn exit_code(o: &Outcome) -> i32 {
    if let Some(r) = o.record.as_ref().filter(|r| r.kind != exit_kind::FAULT) {
        print_record_message(r);
    }
    match &o.verdict {
        Some(Verdict::ProtocolViolation { slot }) => {
            eprintln!(
                "minwine: the guest corrupted its ring slot {slot} (protocol violation); terminating with 0xC0000602"
            );
            return NtStatus::FAIL_FAST_EXCEPTION.to_raw() as i32;
        }
        Some(Verdict::BrokerPanic(m)) => {
            eprintln!("minwine: internal error: a panic in the broker terminates the guest with 0xC00000E5: {m}");
            return NtStatus::INTERNAL_ERROR.to_raw() as i32;
        }
        None => {}
    }
    if let Some(s) = o.exit_status {
        return s as i32;
    }
    if let Some(r) = &o.record {
        match r.kind {
            exit_kind::FAULT => {
                eprint!("{}", sys::signals::fault_line_text(r.signal as i32, r.code, r.rip, r.addr, &r.message))
            }
            exit_kind::RUNTIME_ERROR | exit_kind::PANIC => {}
            other => eprintln!("minwine: the guest wrote an exit record of unknown kind {other}"),
        }
        return r.code as i32;
    }
    match o.child {
        ChildStatus::Exited(code) => {
            eprintln!("minwine: the guest exited without reporting a status (exit code {code})");
            code
        }
        ChildStatus::Signaled(sig) => {
            eprintln!("minwine: guest killed by {}", signal_name(sig));
            128 + sig
        }
    }
}

/// `minwine __guest`: the guest child. Never returns.
pub fn guest_main() -> ! {
    std::process::exit(guest())
}

fn guest() -> i32 {
    // Without a valid ring there is nobody to report to (D63).
    let Ok(fd) = process::take_ring_fd() else { return EXIT_NO_RING };
    let Ok(ring) = Ring::from_fd(fd) else { return EXIT_NO_RING };
    // The ring lives until the process exits: the fault handler and the
    // panic hook write its exit record (D66).
    let ring: &'static Arc<Ring> = Box::leak(Box::new(Arc::new(ring)));
    Ring::install_fault_record(ring);
    std::panic::set_hook(Box::new(move |info| {
        let message = format!("internal error: {info}; terminating with 0xC00000E5");
        let code = NtStatus::INTERNAL_ERROR.to_raw();
        ring.write_exit_record(&ExitRecord {
            kind: exit_kind::PANIC,
            code,
            signal: 0,
            rip: 0,
            addr: 0,
            message: message.into_bytes(),
        });
    }));
    let fail = |message: String| {
        let rec = ExitRecord {
            kind: exit_kind::RUNTIME_ERROR,
            code: 1,
            signal: 0,
            rip: 0,
            addr: 0,
            message: message.into_bytes(),
        };
        ring.write_exit_record(&rec);
        1
    };
    let boot = match Bootstrap::decode(&ring.bootstrap()) {
        Ok(b) => b,
        Err(e) => return fail(format!("the bootstrap data: {e}")),
    };
    let gw = Arc::new(RingGateways(ring.clone()));
    let r = std::panic::catch_unwind(|| runtime::claim_guest_range().and_then(|vm| runtime::run_guest(&boot, vm, gw)));
    match r {
        // The broker has recorded the exit (D66).
        Ok(Ok(code)) => code as i32,
        Ok(Err(e)) => fail(format!("{}: {e}", boot.file_name)),
        // The hook has written the record.
        Err(_) => NtStatus::INTERNAL_ERROR.to_raw() as i32,
    }
}
