//! The gateway: the only way into the broker (plan §4).
//!
//! Only a [`RawCall`] crosses it. The implementation decodes the call
//! against guest memory (copy-in), runs policy and the handler, and copies
//! the reply out. [`InProcessGateway`] does this with a function call;
//! `RingGateway` (M5) does the same across a process boundary, with the
//! `RawCall` copied out of a shared ring slot before any field is read.

use std::sync::{Arc, Mutex};

use broker::Broker;
use guest_mem::GuestMemory;
use nt_abi::{Limits, NtReply};
use nt_types::{NtStatus, RawCall};

pub use broker::CallCtx;

/// What the guest runtime must do after a call.
///
/// Refines plan §4.1 (`-> NtStatus`): process exit has to be carried out by
/// the guest runtime (it owns the threads), so the gateway reports it
/// explicitly instead of encoding it in a status value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    /// Return this status to the guest in RAX.
    Return(NtStatus),
    /// Exit the guest process with this code. Never returns to guest code.
    ExitProcess(u32),
}

/// The security boundary. Adding a call never changes this trait.
pub trait NtGateway: Send + Sync {
    /// `ctx` comes from the channel the call arrived on, never from guest data.
    fn call(&self, ctx: CallCtx, call: &RawCall) -> Completion;
}

/// Phase 1: the broker runs in the same process, on the calling thread's
/// host stack (plan §4.3, concurrency model).
pub struct InProcessGateway {
    // One lock for the whole broker is enough until M6 adds blocking waits.
    broker: Mutex<Broker>,
    mem: Arc<dyn GuestMemory>,
    limits: Limits,
}

impl std::fmt::Debug for InProcessGateway {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InProcessGateway").field("limits", &self.limits).finish_non_exhaustive()
    }
}

impl InProcessGateway {
    pub fn new(broker: Broker, mem: Arc<dyn GuestMemory>, limits: Limits) -> Self {
        Self { broker: Mutex::new(broker), mem, limits }
    }
}

impl NtGateway for InProcessGateway {
    fn call(&self, ctx: CallCtx, call: &RawCall) -> Completion {
        let req = match nt_abi::decode(call, &*self.mem, &self.limits) {
            Ok(r) => r,
            Err(s) => return Completion::Return(s),
        };
        // A poisoned lock means a handler panicked earlier; the gate has
        // already terminated the guest in that case (plan §4.2), so failing
        // closed here is only a backstop.
        let reply = match self.broker.lock() {
            Ok(mut b) => b.handle(&ctx, req),
            Err(_) => return Completion::Return(NtStatus::INTERNAL_ERROR),
        };
        match reply {
            NtReply::ExitProcess { exit_status } => Completion::ExitProcess(exit_status),
            other => Completion::Return(nt_abi::complete(&other, &*self.mem)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use broker::{AllowAll, STD_OUTPUT, Streams};
    use guest_mem::{GuestMemoryExt, VecMemory};
    use nt_types::{Handle, Sysno};
    use std::io::Write;

    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<u8>>>);
    impl Write for Capture {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    const BUF: u64 = 0x40_0000;
    const IOSB: u64 = 0x50_0000;

    fn setup() -> (InProcessGateway, Arc<VecMemory>, Capture) {
        let out = Capture::default();
        let broker = Broker::new(
            Box::new(AllowAll),
            Streams { stdout: Box::new(out.clone()), stderr: Box::new(std::io::sink()) },
        );
        let mem = Arc::new(VecMemory::new());
        mem.map_bytes(BUF, b"hello from the guest\n");
        mem.map(IOSB, 16);
        let gw = InProcessGateway::new(broker, mem.clone(), Limits::default());
        (gw, mem, out)
    }

    const CTX: CallCtx = CallCtx { pid: 1, tid: 1 };

    #[test]
    fn write_then_exit_end_to_end() {
        let (gw, mem, out) = setup();
        let w = RawCall::new(Sysno::NtWriteFile, &[STD_OUTPUT.0, 0, 0, 0, IOSB, BUF, 21, 0, 0]);
        assert_eq!(gw.call(CTX, &w), Completion::Return(NtStatus::SUCCESS));
        assert_eq!(&*out.0.lock().unwrap(), b"hello from the guest\n");
        assert_eq!(mem.read_u64(IOSB + 8).unwrap(), 21, "IO_STATUS_BLOCK.Information");

        let t = RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, 42]);
        assert_eq!(gw.call(CTX, &t), Completion::ExitProcess(42));
    }

    #[test]
    fn decode_errors_reach_the_guest() {
        let (gw, _, out) = setup();
        let w = RawCall::new(Sysno::NtWriteFile, &[STD_OUTPUT.0, 0, 0, 0, IOSB, 0xdead_0000, 4, 0, 0]);
        assert_eq!(gw.call(CTX, &w), Completion::Return(NtStatus::ACCESS_VIOLATION));
        assert!(out.0.lock().unwrap().is_empty(), "nothing written on a decode failure");
    }
}
