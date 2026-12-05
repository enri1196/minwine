//! Translation from validated private envelopes to the safe platform service.
//! No runtime/NT/loader/VM lock survives a round trip.
use crate::{
    Runtime,
    dispatch::{blocked, reply, status},
    vm::Host,
};
use nt_types::abi::Plain;
use nt_types::{
    NtStatus,
    platform::{self as wire, PlatformCompletion},
};
use platform::service::{Command, Error};
use sys::gate::GateResult;

impl<H: Host> Runtime<H> {
    pub(crate) fn platform_request(&self, r: nt_abi::platform::Request) -> GateResult {
        let Some(client) = self.platform.get() else { return status(NtStatus::NOT_SUPPORTED) };
        // Probe writeability before side effects using guarded copies, without
        // retaining a guest buffer or reading the request a second time.
        let original = match guest_mem::GuestMemoryExt::read_vec(&*self.mem, r.output.addr(), r.capacity) {
            Ok(b) => b,
            Err(e) => return status(e.into()),
        };
        if let Err(e) = self.mem.write(r.output.addr(), &original) {
            return status(e.into());
        }
        let generation =
            if r.generation == 0 && r.operation == wire::IDENTITY { client.generation() } else { r.generation };
        let command = match r.operation {
            wire::IDENTITY => Command::Identity(r.payload),
            wire::INITIALIZE_VIDEO => Command::InitializeVideo,
            _ => return status(NtStatus::NOT_IMPLEMENTED),
        };
        let pending = match client.submit(generation, command) {
            Ok(p) => p,
            Err(e) => return self.platform_error(e),
        };
        let result = blocked(|| pending.wait(std::time::Duration::from_millis(r.timeout_ms as u64)));
        let c = match result {
            Ok(c) => c,
            Err(e) => return self.platform_error(e),
        };
        let length = PlatformCompletion::SIZE + c.payload.len();
        if length > r.capacity {
            return status(NtStatus::BUFFER_TOO_SMALL);
        }
        let header = PlatformCompletion {
            version: wire::VERSION,
            status: 0,
            length: c.payload.len() as u32,
            _reserved0: 0,
            generation: c.id.generation,
            sequence: c.id.sequence,
            request_id: r.request_id,
            owner_tid: c.owner_tid,
            guest_tid: self.tid(),
            pumps: c.pumps,
            worker_tid: sys::thread::gettid(),
            _reserved1: 0,
        };
        let mut b = vec![0; length];
        header.write_to(&mut b);
        b[PlatformCompletion::SIZE..].copy_from_slice(&c.payload);
        reply(
            nt_abi::NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![nt_abi::Output::new(r.output.addr(), b)] },
            &*self.mem,
        )
    }
    fn platform_error(&self, e: Error) -> GateResult {
        status(match e {
            Error::Timeout => NtStatus::TIMEOUT,
            Error::Stopping => NtStatus::PROCESS_IS_TERMINATING,
            Error::QueueFull | Error::IdExhausted => NtStatus::INSUFFICIENT_RESOURCES,
            Error::PayloadTooLarge | Error::StaleGeneration => NtStatus::INVALID_PARAMETER,
            Error::Native(message) => {
                self.log(&format!("SDL platform: {message}"));
                NtStatus::NOT_SUPPORTED
            }
        })
    }
}
