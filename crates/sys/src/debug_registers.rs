//! A guest thread's debug registers (D1656): `Dr0` to `Dr3`, `Dr6` and `Dr7`
//! as its `CONTEXT` has them, and the host's hardware breakpoints that stand
//! for the processor's.
//!
//! The processor's own registers are the kernel's. Each enabled slot is a perf
//! event of type `PERF_TYPE_BREAKPOINT` with `sigtrap`, on that thread alone and
//! for user-mode accesses only: the thread gets a `SIGTRAP` with the code
//! [`TRAP_PERF`] before an instruction it was to run, and after one that
//! accessed the watched bytes. What the kernel itself reads or writes for the
//! thread raises nothing, as on Windows. This needs no privilege up to
//! `kernel.perf_event_paranoid` 2.
//!
//! Any thread of the process may set them, the signal handler of their own
//! thread reads them: the values are atomics, and the events are under a lock
//! that no handler takes.

use std::io;
use std::os::fd::{FromRawFd, OwnedFd};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use core::mem::size_of;

use nt_types::NtStatus;

/// `si_code` of a perf event's `SIGTRAP` (`asm-generic/siginfo.h`).
pub(crate) const TRAP_PERF: i32 = 6;
/// `si_perf_flags`: the signal was blocked when the event happened, so the
/// thread may be anywhere by now.
pub(crate) const TRAP_PERF_FLAG_ASYNC: u32 = 1;

/// `Dr6`: the trap flag raised the exception (`BS`).
pub const SINGLE_STEP: u64 = 0x4000;

/// Where `Dr6` and `Dr7` are in the six values.
pub(crate) const DR6: usize = 4;
const DR7: usize = 5;

/// What a slot watches for, as `HW_BREAKPOINT_*` (`linux/hw_breakpoint.h`).
const WRITE: u32 = 2;
const READ_WRITE: u32 = 3;
const EXECUTE: u32 = 4;

const PERF_TYPE_BREAKPOINT: u32 = 5;
const PERF_FLAG_FD_CLOEXEC: libc::c_ulong = 8;
/// Bits of `perf_event_attr`'s word of flags.
const DISABLED: u64 = 1;
const EXCLUDE_KERNEL: u64 = 1 << 5;
const EXCLUDE_HV: u64 = 1 << 6;
/// The kernel wants it together with [`SIGTRAP`].
const REMOVE_ON_EXEC: u64 = 1 << 36;
const SIGTRAP: u64 = 1 << 37;

/// Addresses a program may have code or data at end here: Linux' user space
/// with four-level page tables (`TASK_SIZE_MAX`). The kernel takes no
/// breakpoint past it.
const USER_END: u64 = 0x7FFF_FFFF_F000;

nt_types::abi_struct! {
    #[layout(size = 128, no_padding)]
    /// `struct perf_event_attr` (`linux/perf_event.h`) up to `sig_data`
    /// (`PERF_ATTR_SIZE_VER7`, Linux 5.13), which the `libc` crate lacks.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct PerfEventAttr {
        kind: u32 = 0,
        size: u32 = 4,
        config: u64 = 8,
        sample_period: u64 = 16,
        sample_type: u64 = 24,
        read_format: u64 = 32,
        flags: u64 = 40,
        wakeup_events: u32 = 48,
        bp_type: u32 = 52,
        bp_addr: u64 = 56,
        bp_len: u64 = 64,
        rest: [u64; 6] = 72,
        sig_data: u64 = 120,
    }
}

/// What an enabled slot watches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Watch {
    kind: u32,
    address: u64,
    len: u64,
}

impl Watch {
    /// Slot `n` of the registers `dr` (Intel SDM volume 3, section 19.2.4), if
    /// it is enabled and the host can watch for it. An I/O breakpoint and an
    /// address no program has anything at are no error and never fire.
    fn of(dr: &[u64; 6], n: usize) -> Option<Watch> {
        let control = dr[DR7];
        if control >> (2 * n) & 3 == 0 {
            return None;
        }
        let kind = match control >> (16 + 4 * n) & 3 {
            0 => EXECUTE,
            1 => WRITE,
            3 => READ_WRITE,
            _ => return None,
        };
        // The kernel wants `sizeof(long)` of an execute breakpoint.
        let len = match control >> (18 + 4 * n) & 3 {
            _ if kind == EXECUTE => 8,
            0 => 1,
            1 => 2,
            2 => 8,
            _ => 4,
        };
        // The processor leaves the low bits of a data address out.
        let address = if kind == EXECUTE { dr[n] } else { dr[n] & !(len - 1) };
        (address < USER_END - len).then_some(Watch { kind, address, len })
    }

    /// Did what raised `self` certainly meet `other` as well?
    fn meets(&self, other: &Watch) -> bool {
        if self.kind == EXECUTE || other.kind == EXECUTE {
            return self == other;
        }
        let inside = other.address <= self.address && self.address + self.len <= other.address + other.len;
        inside && (other.kind == READ_WRITE || self.kind == WRITE)
    }

    /// Watch in thread `tid` (0: the calling one), as `slot`.
    fn open(&self, tid: u32, slot: usize, flags: u64) -> io::Result<OwnedFd> {
        let attr = PerfEventAttr {
            kind: PERF_TYPE_BREAKPOINT,
            size: size_of::<PerfEventAttr>() as u32,
            config: 0,
            sample_period: 1,
            sample_type: 0,
            read_format: 0,
            flags: flags | EXCLUDE_KERNEL | EXCLUDE_HV | REMOVE_ON_EXEC | SIGTRAP,
            wakeup_events: 0,
            bp_type: self.kind,
            bp_addr: self.address,
            bp_len: self.len,
            rest: [0; 6],
            sig_data: slot as u64,
        };
        let (any_cpu, no_group): (libc::c_int, libc::c_int) = (-1, -1);
        // SAFETY: `attr` is a whole `perf_event_attr` of the size it says,
        // which the call reads; the result is a new descriptor or -1.
        let fd = unsafe {
            libc::syscall(
                libc::SYS_perf_event_open,
                &raw const attr,
                tid as libc::pid_t,
                any_cpu,
                no_group,
                PERF_FLAG_FD_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the descriptor is new and nobody else's.
        Ok(unsafe { OwnedFd::from_raw_fd(fd as i32) })
    }
}

/// Why a thread's debug registers were not set. They are as before then.
#[derive(Debug)]
pub enum SetError {
    /// The thread has ended.
    Gone,
    /// The host gives no hardware breakpoint.
    Host(io::Error),
}

impl SetError {
    /// The status, and what a log is to say: why the host refused.
    pub fn report(&self) -> (NtStatus, Option<String>) {
        let SetError::Host(e) = self else { return (NtStatus::THREAD_IS_TERMINATING, None) };
        let hint = match e.raw_os_error() {
            Some(libc::EPERM | libc::EACCES) => {
                "; the host refuses perf_event_open: kernel.perf_event_paranoid must be 2 or lower, \
                 and a container must allow the call"
            }
            Some(libc::ENOSYS) => "; the host has no perf_event_open, or a seccomp filter hides it",
            Some(libc::ENOSPC) => "; something else on the host uses the thread's debug registers",
            Some(libc::E2BIG | libc::EINVAL) => "; the host's kernel is older than Linux 5.13",
            _ => "",
        };
        (NtStatus::NOT_SUPPORTED, Some(format!("a hardware breakpoint could not be set: {e}{hint} (D1656)")))
    }
}

/// A slot the host watches for.
#[derive(Debug)]
struct Armed {
    watch: Watch,
    _event: OwnedFd,
}

#[derive(Debug, Default)]
struct Host {
    /// The thread, 0 before [`DebugRegisters::attach`].
    tid: u32,
    gone: bool,
    /// `TebBlock.debug_registers` of the thread.
    flag: Option<&'static AtomicU64>,
    slots: [Option<Armed>; 4],
}

impl Host {
    /// Watch for what `dr` says, and for nothing else.
    fn arm(&mut self, dr: &[u64; 6]) -> io::Result<()> {
        let wanted: [Option<Watch>; 4] = std::array::from_fn(|n| Watch::of(dr, n));
        // All that goes first: there are four for a thread.
        for (slot, want) in self.slots.iter_mut().zip(&wanted) {
            if slot.as_ref().map(|s| s.watch) != *want {
                *slot = None;
            }
        }
        for (n, want) in wanted.into_iter().enumerate() {
            if let (None, Some(watch)) = (&self.slots[n], want) {
                self.slots[n] = Some(Armed { watch, _event: watch.open(self.tid, n, 0)? });
            }
        }
        Ok(())
    }

    fn show(&self, dr: &[u64; 6]) {
        if let Some(flag) = self.flag {
            flag.store(dr.iter().any(|&d| d != 0).into(), Ordering::Release);
        }
    }
}

/// A thread's debug registers, all 0 at first.
#[derive(Debug, Default)]
pub struct DebugRegisters {
    values: [AtomicU64; 6],
    host: Mutex<Host>,
}

impl DebugRegisters {
    /// `Dr0` to `Dr3`, `Dr6` and `Dr7`. Async-signal-safe.
    pub fn get(&self) -> [u64; 6] {
        std::array::from_fn(|n| self.values[n].load(Ordering::Acquire))
    }

    fn store(&self, dr: &[u64; 6]) {
        for (to, from) in self.values.iter().zip(dr) {
            to.store(*from, Ordering::Release);
        }
    }

    /// Set them, whatever the thread does now. If the host refuses a breakpoint
    /// they stay as they were.
    pub fn set(&self, dr: [u64; 6]) -> Result<(), SetError> {
        let mut host = self.host.lock().unwrap_or_else(|p| p.into_inner());
        if host.gone {
            return Err(SetError::Gone);
        }
        let old = self.get();
        if dr == old {
            return Ok(());
        }
        if host.tid == 0 {
            // No thread to ask for yet, so ask for the calling one. One whose
            // own slots are all in use is told that the host can.
            for (n, watch) in (0..4).filter_map(|n| Some((n, Watch::of(&dr, n)?))) {
                match watch.open(0, n, DISABLED) {
                    Err(e) if e.raw_os_error() != Some(libc::ENOSPC) => return Err(SetError::Host(e)),
                    _ => {}
                }
            }
            self.store(&dr);
            return Ok(());
        }
        // First the values: a hit of a slot they do not have is ignored.
        self.store(&dr);
        let armed = host.arm(&dr);
        let now = if armed.is_ok() { dr } else { old };
        if armed.is_err() {
            self.store(&old);
            // Its slots were free a moment ago.
            let _ = host.arm(&old);
        }
        host.show(&now);
        armed.map_err(SetError::Host)
    }

    /// The calling thread, of host thread id `tid`, is the one they belong to.
    /// `flag` says in its TEB block that one of them is not 0. If the host
    /// refuses now what it allowed before, they are all 0.
    pub(crate) fn attach(&self, tid: u32, flag: Option<&'static AtomicU64>) -> Result<(), SetError> {
        let mut host = self.host.lock().unwrap_or_else(|p| p.into_inner());
        (host.tid, host.flag) = (tid, flag);
        let mut dr = self.get();
        let armed = host.arm(&dr);
        if armed.is_err() {
            dr = [0; 6];
            self.store(&dr);
            let _ = host.arm(&dr);
        }
        host.show(&dr);
        armed.map_err(SetError::Host)
    }

    /// The thread runs no more guest code, and its TEB goes away.
    pub(crate) fn detach(&self) {
        let mut host = self.host.lock().unwrap_or_else(|p| p.into_inner());
        *host = Host { gone: true, ..Host::default() };
    }

    /// The host says that slot `slot`, which watches `address`, was hit: what
    /// the exception has as `Dr6`, which is the thread's from now on. `None`:
    /// the slot watches something else by now. Async-signal-safe, for the
    /// thread's own handler.
    pub(crate) fn hit(&self, slot: u64, address: u64) -> Option<u64> {
        let dr = self.get();
        let slot = usize::try_from(slot).ok().filter(|n| *n < 4)?;
        let watch = Watch::of(&dr, slot).filter(|w| w.address == address)?;
        // Two slots that one instruction hits raise one signal.
        let meets = |n: &usize| *n == slot || Watch::of(&dr, *n).is_some_and(|w| watch.meets(&w));
        let dr6 = (0..4).filter(meets).fold(0, |bits, n| bits | 1 << n);
        self.values[DR6].store(dr6, Ordering::Release);
        Some(dr6)
    }

    /// The trap flag raised the exception. Only a thread that uses its debug
    /// registers keeps that: one that only steps pays nothing for them.
    /// Async-signal-safe.
    pub(crate) fn stepped(&self) -> u64 {
        if self.get().iter().any(|&d| d != 0) {
            self.values[DR6].store(SINGLE_STEP, Ordering::Release);
        }
        SINGLE_STEP
    }

    /// The host's descriptors, for a test that they go.
    #[cfg(test)]
    fn events(&self) -> Vec<i32> {
        let host = self.host.lock().unwrap();
        host.slots.iter().flatten().map(|a| std::os::fd::AsRawFd::as_raw_fd(&a._event)).collect()
    }
}

#[cfg(test)]
mod tests;
