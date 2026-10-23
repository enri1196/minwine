//! The gateway: the only way into the broker (plan §4).
//!
//! Only a [`RawCall`] crosses it. The implementation decodes the call
//! against guest memory (copy-in), runs policy and the handler, and copies
//! the reply out. [`InProcessGateway`] does this with a function call;
//! [`ring::RingGateway`] (M5) does the same across a process boundary, with
//! the `RawCall` copied out of a shared ring slot before any field is read,
//! and [`ring::RingServer`] serves it in the broker with the same code.

use std::sync::{Arc, Mutex};

use broker::Broker;
use guest_mem::GuestMemory;
use nt_abi::{Limits, NtReply};
use nt_types::{NtStatus, RawCall};

pub use broker::CallCtx;

pub mod ring;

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

    /// The broker itself, for the broker side only (the exit status after
    /// the guest is gone, tests). The runtime never reaches it: setup data
    /// travels in the bootstrap and `MinwineProcessStarted` (D65).
    pub fn with_broker<R>(&self, f: impl FnOnce(&mut Broker) -> R) -> R {
        let mut b = self.broker.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut b)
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
        let Ok(mut broker) = self.broker.lock() else {
            return Completion::Return(NtStatus::INTERNAL_ERROR);
        };
        let reply = broker.handle(&ctx, req);
        if let NtReply::ExitProcess { exit_status } = reply {
            return Completion::ExitProcess(exit_status);
        }
        let done = nt_abi::complete(&reply, &*self.mem);
        if let Some(h) = done.orphan {
            // The guest never received the handle.
            broker.close_orphan(h);
        }
        Completion::Return(done.status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use broker::{AllowAll, Roots, STD_OUTPUT, Streams, SystemInfo, Vfs};
    use guest_mem::{GuestMemoryExt, VecMemory};
    use nt_types::layout::object_attributes as oa;
    use nt_types::{Handle, Sysno};
    use std::io::Write;
    use std::path::PathBuf;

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
    const OA: u64 = 0x60_0000;

    fn setup(name: &str) -> (InProcessGateway, Arc<VecMemory>, Capture, PathBuf) {
        let dir = std::env::temp_dir().join(format!("minwine-gateway-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let vfs = Vfs::new(&Roots { system32: &dir, app: &dir, work: &dir }).unwrap();
        let out = Capture::default();
        let broker = Broker::new(
            Box::new(AllowAll),
            Streams::new(Box::new(std::io::empty()), Box::new(out.clone()), Box::new(std::io::sink())),
            vfs,
            SystemInfo { number_of_processors: 1, physical_pages: 1 },
        );
        let mem = Arc::new(VecMemory::new());
        mem.map_bytes(BUF, b"hello from the guest\n");
        mem.map(IOSB, 16);
        mem.map(OA, 0x200);
        let gw = InProcessGateway::new(broker, mem.clone(), Limits::default());
        (gw, mem, out, dir)
    }

    const CTX: CallCtx = CallCtx { pid: 1, tid: 1 };

    #[test]
    fn write_then_exit_end_to_end() {
        let (gw, mem, out, dir) = setup("write");
        let w = RawCall::new(Sysno::NtWriteFile, &[STD_OUTPUT.0, 0, 0, 0, IOSB, BUF, 21, 0, 0]);
        assert_eq!(gw.call(CTX, &w), Completion::Return(NtStatus::SUCCESS));
        assert_eq!(&*out.0.lock().unwrap(), b"hello from the guest\n");
        assert_eq!(mem.read_u64(IOSB + 8).unwrap(), 21, "IO_STATUS_BLOCK.Information");

        let t = RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, 42]);
        assert_eq!(gw.call(CTX, &t), Completion::ExitProcess(42));
        assert_eq!(gw.with_broker(|b| b.exit_status()), Some(42));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn decode_errors_reach_the_guest() {
        let (gw, _, out, dir) = setup("decode");
        let w = RawCall::new(Sysno::NtWriteFile, &[STD_OUTPUT.0, 0, 0, 0, IOSB, 0xdead_0000, 4, 0, 0]);
        assert_eq!(gw.call(CTX, &w), Completion::Return(NtStatus::ACCESS_VIOLATION));
        assert!(out.0.lock().unwrap().is_empty(), "nothing written on a decode failure");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_undeliverable_handle_is_closed() {
        let (gw, mem, _, dir) = setup("orphan");
        let name: Vec<u8> = "\\??\\C:\\work\\f".encode_utf16().flat_map(u16::to_le_bytes).collect();
        mem.write_u32(OA, oa::SIZE as u32).unwrap();
        mem.write_u64(OA + oa::OBJECT_NAME as u64, OA + 0x80).unwrap();
        mem.write(OA + 0x80, &(name.len() as u16).to_le_bytes()).unwrap();
        mem.write(OA + 0x82, &(name.len() as u16).to_le_bytes()).unwrap();
        mem.write_u64(OA + 0x88, OA + 0x100).unwrap();
        mem.write(OA + 0x100, &name).unwrap();
        // The handle output lies in a page the guest cannot write.
        let c = RawCall::new(Sysno::NtCreateFile, &[0x7000_0000, 0xC010_0000, OA, IOSB, 0, 0, 0, 3, 0x20, 0, 0]);
        assert_eq!(gw.call(CTX, &c), Completion::Return(NtStatus::ACCESS_VIOLATION));
        assert_eq!(gw.with_broker(|b| b.handles().len()), 3, "only the std handles remain");
        assert!(dir.join("f").is_file(), "the file itself was created, as on Windows");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn setup_reads_the_client_ids() {
        let (gw, _, _, dir) = setup("ids");
        assert_eq!(gw.with_broker(|b| (b.process_id(), b.main_thread_id())), (8, 12));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
