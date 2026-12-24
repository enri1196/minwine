//! The guest call stack of a fatal fault (D843): the report `sys`'s fault
//! handler runs, after the fault's own line, when a fault in guest code
//! ends the process (`__fastfail`, a stack overflow, a stack an exception
//! frame does not fit on). It names each frame `module+offset`, as
//! `rtl::stackwalk` builds the lines.
//!
//! It runs inside the signal handler, on the faulting thread, which was
//! running guest code and so holds none of the runtime's locks: it takes
//! none, allocates nothing, and reads guest memory only through guarded
//! copies, the modules from `PEB.Ldr`'s list and their exception
//! directories (the runtime's own module list sits behind a lock). Its
//! lines go where the fault's line goes (`sys::signals::fatal_line`), not
//! through `MinwineLog`, which would need a broker call from the handler.
//!
//! The exit report of D853 runs in ntdll; the runtime only tells it, through
//! the `KUSER_SHARED_DATA` page's minwine flags, whether the host variable
//! `MINWINE_EXIT_STACK` asks for it ([`minwine_flags`]).

use std::ffi::OsStr;

use nt_types::abi::KuserSharedDataPage;
use rtl::stackwalk::{self, Process, x86};
use rtl::unwind::{Context, Memory};
use sys::guest_copy::GuestAccess;

/// Guest memory through guarded copies: an unmapped page is a failed read.
struct Guest(GuestAccess);

impl Memory for Guest {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        self.0.read(addr, buf).is_ok()
    }

    fn write(&mut self, _addr: u64, _buf: &[u8]) -> bool {
        false
    }
}

/// Make [`report`] the fault handler's fatal report.
pub(crate) fn install() {
    sys::signals::set_fatal_report(report);
}

/// The report of the fault whose registers are `f`.
fn report(f: &sys::signals::FatalContext) {
    let Ok(access) = GuestAccess::new() else { return };
    let m = Guest(access);
    if f.code32 && f.teb != 0 {
        let teb32 = f.teb + u64::from(loader::process::x86::TEB32_OFFSET);
        let (stack_base, ldr) = x86::thread_of(&m, teb32);
        let gpr = std::array::from_fn(|n| f.gpr[n] as u32);
        let regs = x86::Regs { gpr, eip: f.rip as u32, eflags: f.eflags as u32 };
        let module = |addr: u64| x86::module_at(&m, ldr, addr);
        return x86::report(&m, &module, stack_base, &regs, &mut |line| sys::signals::fatal_line(line));
    }
    let (stack_base, ldr) = stackwalk::thread_of(&m, f.teb);
    let mut ctx = Context { rip: f.rip, eflags: f.eflags as u32, ..Context::default() };
    for (n, &v) in f.gpr.iter().enumerate() {
        ctx.set_reg(n, v);
    }
    let lookup = |pc: u64| stackwalk::lookup(&m, ldr, pc);
    let module = |addr: u64| stackwalk::module_at(&m, ldr, addr);
    let p = Process { mem: &m, lookup: &lookup, module: &module, stack_base };
    stackwalk::report(&p, &ctx, &mut |line| sys::signals::fatal_line(line));
}

/// The host variable that turns on the exit report (D853).
pub(crate) const EXIT_STACK_VAR: &str = "MINWINE_EXIT_STACK";

/// The `KUSER_SHARED_DATA` page's minwine flags for the value of
/// [`EXIT_STACK_VAR`]: [`KuserSharedDataPage::EXIT_STACK`] for `1`, none
/// otherwise (unset, `0`, anything else). Off by default (D853).
pub(crate) fn minwine_flags(exit_stack: Option<&OsStr>) -> u32 {
    if exit_stack == Some(OsStr::new("1")) { KuserSharedDataPage::EXIT_STACK } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_minwine_exit_stack_1_sets_the_exit_stack_flag() {
        assert_eq!(minwine_flags(Some(OsStr::new("1"))), KuserSharedDataPage::EXIT_STACK);
        for off in [None, Some(""), Some("0"), Some("yes"), Some(" 1"), Some("11")] {
            assert_eq!(minwine_flags(off.map(OsStr::new)), 0, "{off:?}");
        }
    }
}
