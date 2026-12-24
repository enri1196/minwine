//! Audited x86-64/SSE2 floating-point instruction boundary (D123).
//! No algorithms or libm calls. The guest has the same small instruction
//! provider in its permitted guest-common intrinsic file.

use nt_types::abi::XmmSaveArea32;

/// Read this thread's MXCSR without changing it.
pub fn mxcsr() -> u32 {
    let mut value = 0u32;
    // SAFETY: STMXCSR writes exactly four bytes to a live aligned local.
    unsafe { core::arch::asm!("stmxcsr [{}]", in(reg) &mut value, options(nostack, preserves_flags)) };
    value
}

/// This thread's x87 and SSE state (`FXSAVE`), unchanged.
pub(crate) fn save() -> XmmSaveArea32 {
    let mut save = XmmSaveArea32::default();
    // SAFETY: FXSAVE is part of the x86-64 baseline and writes exactly 512
    // bytes (`XMM_SAVE_AREA32`, 16-byte aligned, any bytes a value) to this
    // live local without modifying FP state.
    unsafe { core::arch::asm!("fxsave [{}]", in(reg) &raw mut save, options(nostack, preserves_flags)) };
    save
}

fn load_mxcsr(value: u32) {
    // SAFETY: private callers use captured MXCSR values or the baseline
    // control word with only architectural rounding/status fields changed.
    unsafe { core::arch::asm!("ldmxcsr [{}]", in(reg) &value, options(nostack, preserves_flags)) };
}

/// SSE2 square root in the requested mode (0 nearest, 1 down, 2 up, 3 zero),
/// with gradual underflow and masked exceptions. Restore the caller exactly.
pub fn sqrt(bits: u64, single: bool, rounding: u32) -> (u64, u32) {
    let old = mxcsr();
    load_mxcsr(0x1f80 | ((rounding & 3) << 13));
    let result = if single {
        let mut value = f32::from_bits(bits as u32);
        // SAFETY: SSE2 is the x86-64 baseline; the operand is a register.
        // Deliberately not `pure`: MXCSR rounding/status are observable.
        unsafe { core::arch::asm!("sqrtss {v}, {v}", v = inout(xmm_reg) value, options(nostack, preserves_flags)) };
        u64::from(value.to_bits())
    } else {
        let mut value = f64::from_bits(bits);
        // SAFETY: as above, binary64 precision without excess intermediates.
        unsafe { core::arch::asm!("sqrtsd {v}, {v}", v = inout(xmm_reg) value, options(nostack, preserves_flags)) };
        value.to_bits()
    };
    let flags = mxcsr() & 0x3f;
    load_mxcsr(old);
    (result, flags)
}

/// Publish only the requested architectural exception bits. Preserve every
/// control bit and old sticky flag. Generate an actual SSE exception when
/// the caller has unmasked one of the requested exceptions.
pub fn publish(flags: u32) {
    let flags = flags & 0x3f;
    if flags == 0 {
        return;
    }
    let old = mxcsr();
    load_mxcsr(old | flags);
    let pending = flags & !(old >> 7);
    if pending == 0 {
        return;
    }
    let (a, b, multiply) = if pending & 1 != 0 {
        (0, 0, false)
    } else if pending & 4 != 0 {
        (0x3ff0_0000_0000_0000, 0, false)
    } else if pending & 2 != 0 {
        (1, 0x3ff0_0000_0000_0000, true)
    } else if pending & 8 != 0 {
        (0x7fef_ffff_ffff_ffff, 0x7fef_ffff_ffff_ffff, true)
    } else if pending & 16 != 0 {
        (0x0010_0000_0000_0000, 0x0010_0000_0000_0000, true)
    } else {
        (0x4000_0000_0000_0000, 0x4008_0000_0000_0000, false)
    };
    let mut left = f64::from_bits(a);
    let right = f64::from_bits(b);
    if multiply {
        // SAFETY: register-only SSE2 operation; the caller explicitly
        // unmasked the exception that this instruction must deliver.
        unsafe {
            core::arch::asm!("mulsd {a}, {b}", a = inout(xmm_reg) left, b = in(xmm_reg) right, options(nostack, preserves_flags))
        };
    } else {
        // SAFETY: as above. No Rust division or optimizer-controlled flags.
        unsafe {
            core::arch::asm!("divsd {a}, {b}", a = inout(xmm_reg) left, b = in(xmm_reg) right, options(nostack, preserves_flags))
        };
    }
    core::hint::black_box(left);
}

/// A thread-bound masked test environment. Dropping restores the original
/// MXCSR and full x87 environment, including exception status. Not Send/Sync.
#[derive(Debug)]
pub struct TestEnvironment {
    mxcsr: u32,
    x87: [u8; 28],
    thread_bound: core::marker::PhantomData<*mut ()>,
}

pub fn supports_daz() -> bool {
    save().mx_csr_mask & 0x40 != 0
}

impl TestEnvironment {
    pub fn new(rounding: u32, daz: bool, ftz: bool, flags: u32) -> Self {
        assert!(!daz || supports_daz(), "DAZ unsupported by this processor's MXCSR_MASK");
        let mut out = Self { mxcsr: mxcsr(), x87: [0; 28], thread_bound: core::marker::PhantomData };
        // SAFETY: FNSTENV writes the architectural 28-byte x87 environment;
        // the live array has that capacity. It masks x87 exceptions, which
        // are configured below and fully restored on drop.
        unsafe { core::arch::asm!("fnstenv [{}]", in(reg) out.x87.as_mut_ptr(), options(nostack, preserves_flags)) };
        let old_cw = u16::from_le_bytes([out.x87[0], out.x87[1]]);
        let cw = (old_cw & !0x0c00) | 0x3f | (((rounding & 3) as u16) << 10);
        // SAFETY: CW preserves reserved bits and masks traps, changing only
        // the architectural rounding field.
        unsafe { core::arch::asm!("fnclex", "fldcw [{}]", in(reg) &cw, options(nostack, preserves_flags)) };
        // All x86-64 SSE2 processors support FTZ; DAZ availability is checked
        // by the test preflight before a DAZ case is requested.
        load_mxcsr(0x1f80 | ((rounding & 3) << 13) | (u32::from(daz) << 6) | (u32::from(ftz) << 15) | (flags & 0x3f));
        out
    }
}

impl Drop for TestEnvironment {
    fn drop(&mut self) {
        load_mxcsr(self.mxcsr);
        // SAFETY: this is the unmodified environment captured by FNSTENV on
        // this same thread; no pointer or control bits came from the guest.
        unsafe { core::arch::asm!("fldenv [{}]", in(reg) self.x87.as_ptr(), options(nostack, preserves_flags)) };
    }
}

/// The x87 control word.
pub(crate) fn x87_control() -> u16 {
    let mut cw = 0u16;
    // SAFETY: FNSTCW stores two bytes, the live local's.
    unsafe { core::arch::asm!("fnstcw [{}]", in(reg) &raw mut cw, options(nostack, preserves_flags)) };
    cw
}

/// Set the x87 control word, one that masks every exception.
pub(crate) fn load_x87_control(cw: u16) {
    debug_assert_eq!(cw & 0x3F, 0x3F);
    // SAFETY: FLDCW reads the live local; with every exception masked no
    // pending one is raised by it or by a later x87 instruction.
    unsafe { core::arch::asm!("fldcw [{}]", in(reg) &raw const cw, options(nostack, preserves_flags)) };
}

pub fn x87_status() -> u16 {
    let status: u16;
    // SAFETY: FNSTSW only observes the x87 status word into AX.
    unsafe { core::arch::asm!("fnstsw ax", out("ax") status, options(nostack, preserves_flags)) };
    status
}
