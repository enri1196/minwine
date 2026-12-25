//! The registers in a signal frame, read and written as a `CONTEXT`
//! (D1106): what the park handler publishes of a thread it stops, and what
//! `NtSetContextThread` changes in it. `sigreturn` restores the frame.

use core::mem::offset_of;

use nt_types::abi::{Context, Context32, Plain, XmmSaveArea32};

use super::{FP_SW_BYTES, FP_XSTATE_MAGIC1, FXSAVE_SIZE, FpxSwBytes, GPR, XStateHead, context_of, reg};

/// The kernel's `ucontext_t` of the signal being handled on this thread.
/// Every access is through raw pointers, as in [`super::on_fault`]: nothing
/// else knows the frame's address until `sigreturn`.
pub(crate) struct SignalFrame {
    gregs: *mut [libc::greg_t; reg::COUNT],
    /// The 512-byte FXSAVE image, NULL if the kernel gave none.
    fpstate: *mut u8,
}

impl SignalFrame {
    /// # Safety
    ///
    /// `uc` is the `ucontext_t` the kernel handed the signal handler this
    /// thread is running, and the value does not outlive that handler.
    pub(crate) unsafe fn new(uc: *mut core::ffi::c_void) -> SignalFrame {
        let uc = uc.cast::<libc::ucontext_t>();
        // SAFETY: the projection stays inside the live `ucontext_t` (the
        // caller's contract) and forms no reference.
        let gregs = unsafe { &raw mut (*uc).uc_mcontext.gregs };
        // SAFETY: as for `gregs`.
        let fpregs = unsafe { &raw const (*uc).uc_mcontext.fpregs };
        // SAFETY: the kernel wrote the pointer before the handler ran.
        let fpstate = unsafe { fpregs.read_unaligned() }.cast::<u8>();
        SignalFrame { gregs, fpstate }
    }

    fn general(&self) -> [u64; reg::COUNT] {
        // SAFETY: the kernel wrote the general registers before the handler
        // ran (`new`'s contract).
        unsafe { self.gregs.read_unaligned() }.map(|r| r as u64)
    }

    fn set(&mut self, r: usize, v: u64) {
        // SAFETY: `gregs` is the kernel's register array in the live frame,
        // which `sigreturn` restores; `r < COUNT`.
        unsafe { self.gregs.cast::<u64>().wrapping_add(r).write_unaligned(v) }
    }

    pub(crate) fn rip(&self) -> u64 {
        self.general()[reg::RIP]
    }

    /// The interrupted code's FXSAVE image.
    pub(crate) fn fx(&self) -> Option<[u8; FXSAVE_SIZE]> {
        if self.fpstate.is_null() {
            return None;
        }
        // SAFETY: a non-null fpstate is the kernel's 512-byte FXSAVE image
        // in this live signal frame.
        Some(unsafe { self.fpstate.cast::<[u8; FXSAVE_SIZE]>().read_unaligned() })
    }

    /// Was 32-bit code interrupted (D1125)?
    pub(crate) fn is_32(&self) -> bool {
        self.general()[reg::CSGSFS] & 0xFFFF == u64::from(Context32::USER_CS)
    }

    /// Every register of the interrupted code, 32-bit code's as
    /// [`Context::X86`] has them (D1190).
    pub(crate) fn context(&self) -> Context {
        let c = context_of(&self.general(), self.fx().as_ref());
        if self.is_32() { c.as_x86() } else { c }
    }

    /// The interrupted code goes on with `c`'s general registers, RIP,
    /// flags, x87 and SSE state. The segment and debug registers stay, and
    /// R8 to R15 of 32-bit code, which has none.
    pub(crate) fn set_context(&mut self, c: &Context) {
        let count = if self.is_32() { 8 } else { GPR.len() };
        for (n, r) in GPR.into_iter().enumerate().take(count) {
            self.set(r, c.reg(n));
        }
        self.set(reg::RIP, c.rip);
        self.set(reg::EFL, u64::from(c.eflags));
        let mut save = c.flt_save;
        save.mx_csr = c.mx_csr;
        self.set_fx(&save);
    }

    /// The interrupted code goes on at `rip` with `rdi` as its argument, in
    /// host code: no trap or direction flag, and a clean floating-point
    /// environment.
    pub(crate) fn redirect(&mut self, rip: u64, rdi: u64) {
        let flags = self.general()[reg::EFL];
        self.set(reg::EFL, flags & !u64::from(Context::EFLAGS_TF | Context::EFLAGS_DF));
        self.set(reg::RDI, rdi);
        self.set(reg::RIP, rip);
        self.set_fx(&XmmSaveArea32 {
            control_word: Context::DEFAULT_FPU_CW,
            mx_csr: Context::DEFAULT_MXCSR,
            ..XmmSaveArea32::default()
        });
    }

    /// [`SignalFrame::redirect`] from 32-bit code (D1154): the host's code
    /// selector too. DS, ES and SS are flat already.
    pub(crate) fn redirect_from_32(&mut self, rip: u64, rdi: u64) {
        let selectors = self.general()[reg::CSGSFS];
        self.set(reg::CSGSFS, selectors & !0xFFFF | u64::from(Context::USER_CS));
        self.redirect(rip, rdi);
    }

    fn set_fx(&mut self, save: &XmmSaveArea32) {
        let Some(old) = self.fx() else { return };
        let old = XmmSaveArea32::read_from(&old).unwrap_or_default();
        // A reserved MXCSR bit would make the kernel's restore fault, which
        // ends the process: the CPU's own mask decides what is one (0 means
        // the first SSE processors' mask, SDM volume 1 §11.6.6). The last
        // 96 bytes are the kernel's.
        let mask = if old.mx_csr_mask == 0 { 0xFFBF } else { old.mx_csr_mask };
        let new = XmmSaveArea32 {
            mx_csr: save.mx_csr & mask,
            mx_csr_mask: old.mx_csr_mask,
            reserved4: old.reserved4,
            ..*save
        };
        let mut image = [0u8; FXSAVE_SIZE];
        new.write_to(&mut image);
        // SAFETY: the FXSAVE image is writable kernel signal-frame memory
        // that `sigreturn` restores from.
        unsafe { self.fpstate.cast::<[u8; FXSAVE_SIZE]>().write_unaligned(image) };
        let magic = self.fpstate.wrapping_add(FP_SW_BYTES + offset_of!(FpxSwBytes, magic1)).cast::<u32>();
        // SAFETY: the software area is the image's last 48 bytes.
        if unsafe { magic.read_unaligned() } == FP_XSTATE_MAGIC1 {
            // An XSAVE header follows: make XRSTOR load the x87 and SSE
            // state just written rather than their init state.
            let bv = self.fpstate.wrapping_add(offset_of!(XStateHead, xfeatures)).cast::<u64>();
            // SAFETY: the magic says the XSAVE header follows the 512 bytes,
            // in the same signal frame.
            let v = unsafe { bv.read_unaligned() } | 3;
            // SAFETY: as for the read.
            unsafe { bv.write_unaligned(v) };
        }
    }
}
