//! Starting and ending guest threads (M6, D71, D75).
//!
//! `NtCreateThreadEx` is a `Local` call: typed NT-layer registration returns
//! an id and handle (D93); the runtime builds the stack and TEB and spawns
//! the host thread. It gets a host gate stack, an alternate signal stack,
//! GS, its park state and the shared gateway, passes its typed start gate,
//! then runs the thread
//! notifications under the loader lock, and enters
//! `ntdll!RtlUserThreadStart(start, argument)`. When its guest code ends
//! the thread (`NtTerminateThread`), it frees the stack and TEB. Only the
//! temporary legacy ring branch uses private calls and a slot-release token.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use gateway::{CallCtx, Completion, Gateways, NtGateway};
use nt_abi::local::CreateThread;
use nt_abi::{NtReply, Output};
use nt_types::sync::thread as th;
use nt_types::{Handle, NtStatus, RawCall, Sysno};
use sys::entry::GuestReturn;
use sys::gate::GateResult;

use crate::dispatch::{InitError, Runtime, SysCaller, completion, lock, status};
use crate::modules::{DLL_THREAD_ATTACH, DLL_THREAD_DETACH};
use crate::process::{self, ThreadMemory};
use crate::threads::{self, Current, ThreadInfo};
use crate::vm::Host;
use crate::{HOST_GATE_STACK_SIZE, RunError};

/// Host stack of a guest thread's host thread, for the runtime code that
/// runs outside the gate (the gate has its own stack).
const HOST_THREAD_STACK: usize = 1 << 20;

/// How a guest thread's run ended, for its host thread.
enum Ended {
    /// The thread ended; the process goes on.
    Thread,
    /// The process ends with this code.
    Process(u32),
}

impl<H: Host> Runtime<H> {
    /// `NtCreateThreadEx`.
    pub(crate) fn create_thread(&self, ct: CreateThread) -> GateResult {
        self.create_thread_with(ct, |rt, job| {
            std::thread::Builder::new()
                .name(format!("guest-thread-{}", job.info.tid))
                .stack_size(HOST_THREAD_STACK)
                .spawn(move || rt.host_thread(|| rt.thread_main(job)))
        })
    }

    /// Keep host spawning injectable so failure rollback is tested without
    /// exhausting the host's real thread resources.
    fn create_thread_with(
        &self,
        ct: CreateThread,
        spawn: impl FnOnce(Arc<Self>, ThreadJob) -> std::io::Result<std::thread::JoinHandle<()>>,
    ) -> GateResult {
        match ct.process {
            Handle::CURRENT_PROCESS => {}
            Handle::NULL => return status(NtStatus::INVALID_HANDLE),
            // Threads in other processes are a non-goal (plan §1).
            _ => return status(NtStatus::NOT_IMPLEMENTED),
        }
        if ct.flags & !th::CREATE_FLAGS_VALID != 0 {
            return status(NtStatus::INVALID_PARAMETER);
        }
        if let Err(s) = crate::local::zero_bits_limit(ct.zero_bits) {
            return status(s);
        }
        let Some(rt) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return status(NtStatus::NOT_SUPPORTED);
        };
        let legacy_gateways = lock(&self.gateways).clone();
        if self.in_process.is_none() && legacy_gateways.is_none() {
            return status(NtStatus::NOT_SUPPORTED);
        }
        let start_at = self.thread_start.load(Ordering::Relaxed);
        if start_at == 0 {
            return status(NtStatus::NOT_SUPPORTED);
        }
        let reserve = match (ct.max_stack_size, ct.stack_size) {
            (0, 0) => self.default_stack.load(Ordering::Relaxed),
            (max, commit) => max.max(commit),
        };
        let (registration, gateway, legacy_release) = if let Some(gateway) = &self.in_process {
            let registered =
                gateway.with_nt_layer(|nt| nt.register_thread(ct.access, ct.attributes, ct.flags, ct.start));
            match registered {
                Ok(r) => (r, self.main_gateway(), None),
                Err(s) => return status(s),
            }
        } else {
            let gateways = legacy_gateways.expect("checked above");
            match self.with_client(|c| c.create_thread(ct.access, ct.attributes, ct.flags, ct.start)) {
                Ok((handle, tid, slot)) => {
                    (nt_layer::ThreadRegistration { handle, tid }, gateways.for_slot(slot), Some((gateways, slot)))
                }
                Err(s) => return status(s),
            }
        };
        let nt_layer::ThreadRegistration { handle, tid } = registration;
        // The direct path rolls back typed identity/handle ownership even if
        // the requested guest handle does not include THREAD_TERMINATE.
        let undo = |s: NtStatus| {
            self.abort_registration(registration, s);
            status(s)
        };
        let (pid, peb) = (self.ctx.pid as u64, *lock(&self.peb));
        let mem = match self.with_vm(|vm| process::build_thread(vm, peb, pid, tid as u64, reserve)) {
            Ok(m) => m,
            Err(RunError::StackTooLarge(_)) => return undo(NtStatus::INVALID_PARAMETER),
            Err(_) => return undo(NtStatus::NO_MEMORY),
        };
        let mut outputs = vec![Output::u64(ct.handle_out, handle.0)];
        if let Some(p) = ct.client_id_out {
            let mut cid = pid.to_le_bytes().to_vec();
            cid.extend((tid as u64).to_le_bytes());
            outputs.push(Output::new(p.addr(), cid));
        }
        if let Some(p) = ct.teb_out {
            outputs.push(Output::u64(p, mem.teb));
        }
        let out = nt_abi::complete(&NtReply::Out { status: NtStatus::SUCCESS, outputs }, &*self.mem);
        if !out.status.is_success() {
            self.with_vm(|vm| process::free_thread(vm, &mem));
            return undo(out.status);
        }
        let info = ThreadInfo::new(tid, mem.teb);
        self.threads.add(info.clone());
        let ctx = CallCtx { pid: self.ctx.pid, tid };
        let job = ThreadJob {
            info: info.clone(),
            ctx,
            mem,
            start_at,
            start: ct.start,
            argument: ct.argument,
            flags: ct.flags,
            gateway,
            legacy_release,
            registration,
        };
        let spawned = spawn(rt, job);
        if spawned.is_err() {
            self.threads.remove(tid);
            self.with_vm(|vm| process::free_thread(vm, &mem));
            return undo(NtStatus::INSUFFICIENT_RESOURCES);
        }
        status(NtStatus::SUCCESS)
    }

    /// The body of a new guest thread's host thread.
    fn thread_main(self: &Arc<Self>, job: ThreadJob) {
        // Keep copy recovery installed through module/TLS teardown too.
        let _alt = match sys::signals::install_fault_handlers() {
            Ok(alt) => alt,
            Err(e) => {
                self.threads.remove(job.info.tid);
                self.with_vm(|vm| process::free_thread(vm, &job.mem));
                self.abort_registration(job.registration, NtStatus::INTERNAL_ERROR);
                self.process_failed(RunError::Host { what: "fault handlers", err: e.to_string() });
                return;
            }
        };
        let ended = self.run_thread(&job);
        self.threads.remove(job.info.tid);
        self.with_modules(|m, env| m.remove_thread(env, job.info.teb));
        self.with_vm(|vm| process::free_thread(vm, &job.mem));
        match ended {
            Ok(Ended::Thread) => {
                if let Some((gateways, slot)) = job.legacy_release {
                    gateways.release(slot);
                }
            }
            Ok(Ended::Process(code)) => self.process_exit(code),
            Err(e) => {
                self.log(&format!("thread {}: {e}", job.info.tid));
                self.process_failed(e);
            }
        }
    }

    fn abort_registration(&self, registration: nt_layer::ThreadRegistration, status: NtStatus) {
        if let Some(gateway) = &self.in_process {
            let _ = gateway.with_nt_layer(|nt| nt.abort_thread(registration, status.to_raw()));
        } else {
            let _ = self.with_client(|c| {
                let _ = c.terminate_thread(registration.handle, status);
                c.close(registration.handle)
            });
        }
    }

    fn run_thread(self: &Arc<Self>, job: &ThreadJob) -> Result<Ended, RunError> {
        let host_err = |what: &'static str| move |e: std::io::Error| RunError::Host { what, err: e.to_string() };
        let stack = sys::mm::HostStack::new(HOST_GATE_STACK_SIZE).map_err(host_err("host gate stack"))?;
        let d = self.clone();
        let _gate = sys::gate::install(&stack, Rc::new(move |call| d.dispatch(call)));
        let _armed = self.arm_faults(job.mem.deallocation_stack);
        sys::thread::set_gs_base(job.info.teb).map_err(host_err("setting the GS base"))?;
        let _park = sys::park::register(job.info.park.clone());
        job.info.set_host_tid(sys::thread::gettid());
        let _current = threads::enter(Current {
            gw: job.gateway.clone(),
            ctx: job.ctx,
            caller: Arc::new(SysCaller { stack_top: job.mem.stack_base }),
            info: job.info.clone(),
        });
        // The start gate (D75).
        match self.thread_started(job.info.teb) {
            Completion::Return(s) if s.is_success() => {}
            Completion::ExitProcess(code) => return Ok(Ended::Process(code)),
            Completion::Park => sys::park::park_now(),
            // Terminated before it ran, or refused.
            _ => return Ok(Ended::Thread),
        }
        match self.thread_attach(job.info.teb, job.flags & th::SKIP_THREAD_ATTACH == 0) {
            Ok(()) => {}
            Err(InitError::Exit(code)) => return Ok(Ended::Process(code)),
            Err(InitError::ThreadExit(_)) => return Ok(Ended::Thread),
            Err(InitError::Host(e)) => return Err(e),
            Err(InitError::Failed(_)) => {}
        }
        let r = sys::entry::enter_guest(job.start_at, job.mem.stack_base, [job.start, job.argument, 0])
            .map_err(|e| RunError::Host { what: "entering a thread", err: e.to_string() })?;
        Ok(match r {
            GuestReturn::ThreadExited(_) => Ended::Thread,
            GuestReturn::Exited(code) => Ended::Process(code),
            // RtlUserThreadStart never returns; if it did, end the thread
            // as RtlExitUserThread would.
            GuestReturn::Returned(code) => match self.exit_thread(code) {
                GateResult::Exit(code) => Ended::Process(code),
                _ => Ended::Thread,
            },
        })
    }

    /// A thread starts: its static TLS, then (unless skipped) every
    /// module's `DLL_THREAD_ATTACH` in initialization order, under the
    /// loader lock (D73).
    pub(crate) fn thread_attach(&self, teb: u64, notify: bool) -> Result<(), InitError> {
        let _loader = self.loader.guard(self.tid());
        self.with_modules(|m, env| m.add_thread(env, teb)).map_err(InitError::Host)?;
        if !notify {
            return Ok(());
        }
        let steps = lock(&self.modules).thread_steps(true);
        for s in steps {
            for &cb in &s.callbacks {
                self.call_step(cb, [s.base, DLL_THREAD_ATTACH, 0])?;
            }
            if let Some(entry) = s.entry {
                self.call_step(entry, [s.base, DLL_THREAD_ATTACH, 0])?;
            }
        }
        Ok(())
    }

    /// `LdrShutdownThread`: every module's `DLL_THREAD_DETACH`, in reverse
    /// initialization order, under the loader lock; then the thread's TLS
    /// blocks go.
    pub(crate) fn shutdown_thread(&self) -> GateResult {
        let Some(cur) = threads::current() else { return status(NtStatus::SUCCESS) };
        let _loader = self.loader.guard(cur.ctx.tid);
        let steps = lock(&self.modules).thread_steps(false);
        match self.run_detach_thread(steps) {
            Ok(()) | Err(InitError::Failed(_)) => {}
            Err(InitError::Exit(code)) => return GateResult::Exit(code),
            Err(InitError::ThreadExit(code)) => return GateResult::ExitThread(code),
            Err(InitError::Host(e)) => {
                self.log(&format!("thread shutdown: {e}"));
                return status(NtStatus::INTERNAL_ERROR);
            }
        }
        self.with_modules(|m, env| m.remove_thread(env, cur.info.teb));
        status(NtStatus::SUCCESS)
    }

    fn run_detach_thread(&self, steps: Vec<crate::modules::InitStep>) -> Result<(), InitError> {
        for s in steps {
            for &cb in &s.callbacks {
                self.call_step(cb, [s.base, DLL_THREAD_DETACH, 0])?;
            }
            if let Some(entry) = s.entry {
                self.call_step(entry, [s.base, DLL_THREAD_DETACH, 0])?;
            }
        }
        Ok(())
    }

    /// End the calling thread with `code` from host code, as
    /// `RtlExitUserThread` does: thread shutdown, then
    /// `NtTerminateThread(-2)`, which ends the process for the last thread.
    pub(crate) fn exit_thread(&self, code: u32) -> GateResult {
        match self.shutdown_thread() {
            GateResult::Return(_) => {}
            other => return other,
        }
        let r =
            completion(self.gw_call(&RawCall::new(Sysno::NtTerminateThread, &[Handle::CURRENT_THREAD.0, code as u64])));
        match r {
            GateResult::Return(_) => GateResult::ExitThread(code),
            other => other,
        }
    }
}

/// What a new thread's host thread needs.
struct ThreadJob {
    info: Arc<ThreadInfo>,
    ctx: CallCtx,
    mem: ThreadMemory,
    /// `RtlUserThreadStart`.
    start_at: u64,
    start: u64,
    argument: u64,
    flags: u32,
    gateway: Arc<dyn NtGateway>,
    /// Temporary legacy transport cleanup, never present on the direct path.
    legacy_release: Option<(Arc<dyn Gateways>, u32)>,
    registration: nt_layer::ThreadRegistration,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{MockHost, VmMemory};
    use crate::vm::{MemType, Protect, Vm};
    use guest_mem::{GuestMemory, GuestPtr};
    use nt_layer::{AllowAll, NtLayer, Roots, Streams, SystemInfo, Vfs};
    use std::sync::Mutex;

    #[test]
    fn direct_startup_shares_memory_and_creation_failures_roll_back() {
        let dir = std::env::temp_dir().join(format!("minwine-typed-spawn-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let vfs = Vfs::new(&Roots { app: &dir, system32: &dir, work: &dir }).unwrap();
        let nt = NtLayer::new(
            Box::new(AllowAll),
            Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink())),
            vfs,
            SystemInfo { number_of_processors: 1, physical_pages: 1 },
        );
        let ctx = nt.startup_info().main_thread;
        let vm = Arc::new(Mutex::new(Vm::new(MockHost::default(), 0x1_0000, 0x4000_0000)));
        let mem: Arc<dyn GuestMemory> = Arc::new(VmMemory(vm.clone()));
        let gateway = Arc::new(gateway::InProcessGateway::new(nt, mem.clone(), nt_abi::Limits::default()));
        let rt = Runtime::new_in_process(vm, gateway.clone(), ctx);
        assert!(Arc::ptr_eq(&rt.mem, &mem));
        assert!(Arc::ptr_eq(&rt.mem, &gateway.memory()));
        assert!(lock(&rt.gateways).is_none(), "no slot factory");
        assert_eq!(rt.process_started(0x50000), Ok(()));
        assert_eq!(gateway.with_nt_layer(|nt| nt.peb()), 0x50000);
        rt.thread_start.store(0x10000, Ordering::Relaxed);
        rt.default_stack.store(0x10000, Ordering::Relaxed);
        let out = rt.with_vm(|vm| {
            let b = vm.reserve(None, 0x10000, MemType::Private, Protect::ReadWrite).unwrap();
            vm.commit(b, 0x10000, Protect::ReadWrite).unwrap();
            b
        });
        let ct = CreateThread {
            handle_out: GuestPtr::new(out),
            access: 0,
            attributes: 0,
            process: Handle::CURRENT_PROCESS,
            start: 0x10000,
            argument: 0,
            flags: th::CREATE_SUSPENDED,
            zero_bits: 0,
            stack_size: 0,
            max_stack_size: 0,
            client_id_out: None,
            teb_out: None,
        };
        let before = rt.with_vm(|vm| vm.host().pages.len());
        let check_rollback = || {
            assert_eq!(gateway.with_nt_layer(|nt| nt.handles().len()), 3);
            assert_eq!(gateway.with_nt_layer(|nt| nt.threads_mut().live()), 1);
            assert_eq!(rt.with_vm(|vm| vm.host().pages.len()), before);
            assert!(rt.threads.get(16).is_none());
            assert!(rt.threads.get(20).is_none());
            assert!(rt.threads.get(24).is_none());
        };
        let mut oversized = ct.clone();
        oversized.max_stack_size = crate::process::MAX_STACK_RESERVE + 1;
        assert_eq!(
            rt.create_thread_with(oversized, |_, _| panic!("must not spawn")),
            status(NtStatus::INVALID_PARAMETER)
        );
        check_rollback();
        let mut bad_out = ct.clone();
        bad_out.teb_out = Some(GuestPtr::new(0x7000_0000));
        assert_eq!(rt.create_thread_with(bad_out, |_, _| panic!("must not spawn")), status(NtStatus::ACCESS_VIOLATION));
        check_rollback();
        assert_eq!(
            rt.create_thread_with(ct, |_, job| {
                assert!(job.legacy_release.is_none());
                Err(std::io::Error::other("injected host spawn failure"))
            }),
            status(NtStatus::INSUFFICIENT_RESOURCES)
        );
        check_rollback();

        // Holding the NT lock must not prevent an out-of-gate panic from
        // waking the main waiter with the full internal-error status.
        gateway.with_nt_layer(|_| rt.host_thread(|| panic!("injected startup/teardown panic")));
        assert_eq!(rt.wait_for_end().unwrap(), NtStatus::INTERNAL_ERROR.to_raw());
        drop(rt);
        drop(gateway);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
