//! vulkan-1.dll's direct calls (D827; from 32-bit code D1169): the only
//! `unsafe` of this DLL.
//!
//! A command whose first parameter is a device, a queue or a command buffer
//! may call the host's driver function itself, without the gate, when the
//! host has published that function in its directory (`nt_types::vulkan::
//! FastDevices`): every command the gate would forward unchanged, those
//! with a `pAllocator` only when it is NULL (the thunk passes a NULL handle
//! here otherwise). The object's first word is its device's dispatch key
//! (the Vulkan loader's pointer to the device's dispatch table, which the
//! loader-driver interface puts there); the key leads to the device's
//! table of host functions. The call is a System V call made from this
//! Win64 code: the compiler saves what Win64 keeps and System V does not
//! (RDI, RSI, XMM6 to XMM15).
//!
//! The driver runs on the guest thread's stack, as a Windows driver runs
//! on the application's. While it runs, the thread's TEB block says which
//! command (`TebBlock::vulkan_call`): the host's park handler then defers a
//! park to the call's end, and its fault handler names the command.

pub use guest_common::ptr::*;

#[cfg(not(target_arch = "x86"))]
pub(crate) use direct::{direct, direct_call};

/// Command `index` with `args`, a slot for each of its parameters, run by the
/// host's driver without the gate (D1169): 32-bit code cannot call the driver
/// itself, but the transition page's Vulkan entry can. `None` when the host
/// leaves the call to the gate; then nothing ran.
#[cfg(target_arch = "x86")]
#[inline(always)]
pub(crate) fn direct(index: u16, args: &[u64]) -> Option<u64> {
    use nt_types::layout::{VULKAN_ENTRY32, VULKAN32_DONE, VULKAN32_STOP};
    // SAFETY: the runtime maps the transition page (read-only) before any
    // 32-bit code runs, with the entry's address in this word.
    let entry = unsafe { (VULKAN_ENTRY32 as u32 as *const u32).read_volatile() };
    let (low, high, flags): (u32, u32, u32);
    // SAFETY: the entry takes the address of live slots in ECX and the
    // command in EDX, and answers in EDX:EAX and ECX; it keeps what the C
    // convention keeps.
    unsafe {
        core::arch::asm!(
            "call eax",
            inlateout("eax") entry => low,
            inlateout("ecx") args.as_ptr() => flags,
            inlateout("edx") u32::from(index) => high,
            clobber_abi("C"),
        );
    }
    if flags & VULKAN32_STOP != 0 {
        // Any gate call stops on its way out when that was asked for.
        gate_call(&nt_types::RawCall::new(nt_types::Sysno::NtYieldExecution, &[]));
    }
    (flags & VULKAN32_DONE != 0).then_some(u64::from(high) << 32 | u64::from(low))
}

#[cfg(not(target_arch = "x86"))]
mod direct {
    use core::mem::offset_of;
    use core::sync::atomic::{AtomicU64, Ordering};

    use nt_types::abi::TebBlock;
    use nt_types::vulkan::{FAST_DEVICES, FAST_SLOTS, FastDevices};
    use nt_types::{RawCall, Sysno};

    use super::gate_call;

    /// The host's directory: 0 before the first look, 1 when the host has none.
    static DIRECTORY: AtomicU64 = AtomicU64::new(0);

    /// The directory's address, asked of the host once.
    #[inline(always)]
    fn directory() -> u64 {
        match DIRECTORY.load(Ordering::Relaxed) {
            0 => {
                let d = crate::call(FAST_DEVICES, &[]);
                let d = if d == 0 { 1 } else { d };
                DIRECTORY.store(d, Ordering::Relaxed);
                d
            }
            d => d,
        }
    }

    /// The host function of command `index` for the device, queue or command
    /// buffer `handle`, or 0 when the call takes the gate (a NULL `handle`
    /// always does).
    #[inline(always)]
    pub(crate) fn direct(handle: u64, index: u16) -> u64 {
        if handle == 0 {
            return 0;
        }
        let d = directory();
        if d == 1 {
            return 0;
        }
        // SAFETY: a device, queue or command buffer is a pointer to its driver
        // object, whose first word is the loader's; an invalid handle faults
        // here, in guest code, as it does in Windows' loader (D827; inferred
        // from the loader's trampolines, not observed). The directory is
        // the host's static `FastDevices`, alive for the process's life.
        let (key, dir) = unsafe { ((handle as *const u64).read_volatile(), &*(d as *const FastDevices)) };
        for i in 0..FAST_SLOTS {
            if dir.keys[i].load(Ordering::Acquire) == key && key != 0 {
                let table = dir.tables[i].load(Ordering::Relaxed);
                // SAFETY: a published table has a word per command of the
                // table the decoder checks `index` against; the host keeps it
                // for the process's life.
                return unsafe { (*(table as *const AtomicU64).add(usize::from(index))).load(Ordering::Relaxed) };
            }
        }
        0
    }

    const CALL: usize = offset_of!(TebBlock, vulkan_call);
    const PARK: usize = offset_of!(TebBlock, vulkan_park);

    /// Run command `index`'s host function `f`, as `go` calls it: `F` is the
    /// function's System V type, which the generated thunk names from the
    /// command's parameters. The TEB block names the command for the host
    /// while it runs; a park the host asked for meanwhile happens at a gate
    /// call right after.
    #[inline(always)]
    pub(crate) fn direct_call<F: Copy, R>(index: u16, f: u64, go: impl FnOnce(F) -> R) -> R {
        const { assert!(size_of::<F>() == size_of::<u64>()) };
        // SAFETY: `f` is the host function the host published for command
        // `index` (`direct`), and `F` is `extern "sysv64" fn` of that command's
        // parameters and result as vk.xml gives them: `vk-gen` writes both the
        // thunk's call and this type from the same table entry. Vulkan's types
        // have the same layout on Windows and Linux x86-64 (D754); the System V
        // call itself is the compiler's, which saves what Win64 keeps and
        // System V does not (RDI, RSI, XMM6 to XMM15).
        let g = unsafe { core::mem::transmute_copy::<u64, F>(&f) };
        // SAFETY: gs is this thread's TEB, in its two-page block; the word is
        // minwine's (past Windows' TEB) and only this thread and its signal
        // handlers touch it.
        unsafe {
            core::arch::asm!("mov qword ptr gs:[{c}], {v}", c = const CALL, v = in(reg) u64::from(index) + 1,
                options(nostack, preserves_flags));
        }
        let r = go(g);
        // Plain accesses (no locked instruction, which would wait for the
        // driver's write-combined command stores): the host's park handler
        // interrupts this thread, so it sees `vulkan_call` either before this
        // store, and sets `vulkan_park` for the load after it, or after, and
        // parks at once.
        let park: u64;
        // SAFETY: as above.
        unsafe {
            core::arch::asm!(
                "mov qword ptr gs:[{c}], 0",
                "mov {p}, qword ptr gs:[{k}]",
                c = const CALL, k = const PARK, p = out(reg) park,
                options(nostack, preserves_flags),
            );
        }
        if park != 0 {
            // SAFETY: as above.
            unsafe {
                core::arch::asm!("mov qword ptr gs:[{k}], 0", k = const PARK, options(nostack, preserves_flags));
            }
            // Any gate call parks on its way out when a park was asked for.
            gate_call(&RawCall::new(Sysno::NtYieldExecution, &[]));
        }
        r
    }
}
