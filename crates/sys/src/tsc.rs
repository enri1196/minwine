//! The time-stamp counter (D109): whether it is usable as a time source,
//! and an ordered read.

/// Is the TSC invariant: does it run at a constant rate in every P-, C- and
/// T-state (`CPUID.80000007H:EDX[8]`)? The kernel's `nonstop_tsc` flag.
pub fn invariant() -> bool {
    let max = core::arch::x86_64::__cpuid(0x8000_0000).eax;
    max >= 0x8000_0007 && core::arch::x86_64::__cpuid(0x8000_0007).edx & (1 << 8) != 0
}

/// Is the kernel's clocksource the TSC? Then the kernel has checked that
/// the TSCs of all CPUs are synchronized and keeps `CLOCK_MONOTONIC` on it.
/// Asked once per process, so every clock of it gets the same answer.
pub fn is_clocksource() -> bool {
    static TSC: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TSC.get_or_init(|| {
        std::fs::read_to_string("/sys/devices/system/clocksource/clocksource0/current_clocksource")
            .is_ok_and(|s| s.trim() == "tsc")
    })
}

/// The TSC, read after every earlier instruction has completed (`lfence;
/// rdtsc`, as the kernel's `rdtsc_ordered`), so reads on any CPU are
/// ordered with the loads and stores around them.
#[inline]
pub fn read_ordered() -> u64 {
    let (lo, hi): (u32, u32);
    // SAFETY: `lfence` and `rdtsc` touch only EAX and EDX, which are
    // declared outputs; neither accesses memory or the stack. Without
    // `nomem` the compiler keeps memory accesses on either side of it, as
    // the counter's switch to the TSC needs (D109).
    unsafe { core::arch::asm!("lfence", "rdtsc", out("eax") lo, out("edx") hi, options(nostack, preserves_flags)) };
    (hi as u64) << 32 | lo as u64
}
