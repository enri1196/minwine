//! CPU time in nanoseconds (M11, D1107), for the cycle-time queries: the CPU
//! clocks of a thread and of this process, and what each processor spent
//! idle and in interrupts.

use std::io;

use rustix::time::{ClockId, Timespec, clock_gettime};

/// The kernel's per-thread CPU clock of a thread id: `CPUCLOCK_SCHED` (2)
/// with `CPUCLOCK_PERTHREAD_MASK` (4), below the id's complement
/// (`linux/posix-timers_types.h`).
const THREAD_CPU_CLOCK: i32 = 6;

fn ns(s: i64, n: i64) -> u64 {
    u64::try_from(s).map_or(0, |s| s.saturating_mul(1_000_000_000).saturating_add(n as u64))
}

fn read(clock: ClockId) -> u64 {
    let Timespec { tv_sec, tv_nsec } = clock_gettime(clock);
    ns(tv_sec, tv_nsec)
}

/// The calling thread's CPU time (`CLOCK_THREAD_CPUTIME_ID`).
pub fn this_thread_ns() -> u64 {
    read(ClockId::ThreadCPUTime)
}

/// This process's CPU time, every thread's (`CLOCK_PROCESS_CPUTIME_ID`).
pub fn process_ns() -> u64 {
    read(ClockId::ProcessCPUTime)
}

/// The CPU time of host thread `tid` of this process, or the error if there
/// is no such thread. The clock id holds 28 bits of the id under its sign
/// bit, and 0 there is the caller; Linux's ids stay below 2^22.
pub fn thread_ns(tid: u32) -> io::Result<u64> {
    if tid == 0 || tid >= 1 << 28 {
        return Err(io::Error::from_raw_os_error(libc::ESRCH));
    }
    let clock = ((!tid as i32) << 3) | THREAD_CPU_CLOCK;
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: clock_gettime writes the live `t`; an unknown clock is an
    // error, not undefined. rustix names no clock of another thread.
    if unsafe { libc::clock_gettime(clock, &mut t) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(ns(t.tv_sec, t.tv_nsec))
}

/// What Linux CPU `cpu` has spent since boot, in nanoseconds (from clock
/// ticks, usually 10 ms).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Processor {
    pub cpu: u32,
    /// Idle, waiting for I/O or not.
    pub idle_ns: u64,
    /// In hardware interrupts and softirqs.
    pub interrupt_ns: u64,
}

/// Each online CPU's times, from `/proc/stat`, in its order.
pub fn processors() -> io::Result<Vec<Processor>> {
    let per_tick = 1_000_000_000 / crate::process::clock_ticks().max(1);
    Ok(parse(&std::fs::read_to_string("/proc/stat")?, per_tick))
}

/// The `cpuN` lines of `/proc/stat`: user, nice, system, idle, iowait, irq
/// and softirq ticks (proc_stat(5)), then more.
fn parse(stat: &str, per_tick: u64) -> Vec<Processor> {
    let line = |l: &str| {
        let mut f = l.split_ascii_whitespace();
        let cpu = f.next()?.strip_prefix("cpu")?.parse().ok()?;
        let t: Vec<u64> = f.map_while(|v| v.parse().ok()).collect();
        let sum = |a: usize, b: usize| Some(t.get(a)?.saturating_add(*t.get(b)?).saturating_mul(per_tick));
        Some(Processor { cpu, idle_ns: sum(3, 4)?, interrupt_ns: sum(5, 6)? })
    };
    stat.lines().filter_map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_clocks_advance_with_work_and_agree() {
        let before = this_thread_ns();
        let mut x = 0u64;
        while this_thread_ns() < before + 2_000_000 {
            x = std::hint::black_box(x.wrapping_mul(31).wrapping_add(1));
        }
        let by_id = thread_ns(crate::thread::gettid()).unwrap();
        assert!(by_id >= before + 2_000_000 && by_id <= this_thread_ns());
        assert!(process_ns() >= by_id);
        for none in [0, 0x0FFF_FFFF, 0x1FFF_FFFF, 0x3FFF_FFFF] {
            assert!(thread_ns(none).is_err(), "no such thread");
        }
    }

    #[test]
    fn proc_stat_gives_each_cpus_idle_and_interrupt_time() {
        let stat =
            "cpu  9 9 9 9 9 9 9 0 0 0\ncpu0 1 2 3 40 5 6 7 0 0 0\ncpu12 1 2 3 4 5 6\nintr 1 2\ncpu3 0 0 0 1 0 0 2 0\n";
        let p = |cpu, idle_ns, interrupt_ns| Processor { cpu, idle_ns, interrupt_ns };
        assert_eq!(parse(stat, 10), [p(0, 450, 130), p(3, 10, 20)], "the total and a short line are left out");
        assert!(!processors().unwrap().is_empty());
    }
}
