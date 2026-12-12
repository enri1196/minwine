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

use rtl::stackwalk::{self, Process};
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
