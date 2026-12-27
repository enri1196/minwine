//! Starting and ending guest threads (M6, D71, D75).
//!
//! `NtCreateThreadEx` is a `Local` call: typed NT-layer registration returns
//! an id and handle (D93); the runtime builds the stack and TEB and spawns
//! the host thread. It gets a host gate stack, an alternate signal stack,
//! GS, its park state and the shared gateway, passes its typed start gate,
//! then runs the thread
//! notifications under the loader lock, and enters
//! `ntdll!RtlUserThreadStart(start, argument)`. When its guest code ends
//! the thread (`NtTerminateThread`), it frees the stack and TEB.

use std::mem::offset_of;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use gateway::{CallCtx, Completion, NtGateway};
use nt_abi::local::CreateThread;
use nt_abi::{NtReply, Output};
use nt_types::abi::{ClientId, Context, TebBlock, WaitNode};
use nt_types::sync::thread as th;
use nt_types::{Handle, NtStatus, RawCall, Sysno};
use sys::entry::{GuestReturn, StartReturn};
use sys::gate::GateResult;

use crate::dispatch::{GuestCaller, InitError, Runtime, SysCaller, completion, lock, status};
use crate::modules::{DLL_THREAD_ATTACH, DLL_THREAD_DETACH};
use crate::process::{self, ThreadMemory};
use crate::threads::{self, Current, ThreadInfo};
use crate::vm::Host;
use crate::{HOST_GATE_STACK_GUARD, HOST_GATE_STACK_SIZE, RunError};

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
        self.create_thread_with(ct, |rt, job| spawn_host_thread(rt, job, || {}))
    }

    /// Keep host spawning injectable so failure rollback is tested without
    /// exhausting the host's real thread resources.
    fn create_thread_with(
        &self,
        ct: CreateThread,
        spawn: impl FnOnce(Arc<Self>, ThreadJob) -> std::io::Result<std::thread::JoinHandle<()>>,
    ) -> GateResult {
        status(match self.start_thread_with(ct, true, spawn) {
            Ok(_) => NtStatus::SUCCESS,
            Err(s) => s,
        })
    }

    /// A new guest thread at `start` with `argument`, made by the runtime
    /// itself (a console control event's `CtrlRoutine` thread, D654 item
    /// 4): `NtCreateThreadEx`'s path, the handle closed once the thread is
    /// on its way. `spawn` makes its host thread.
    pub(crate) fn start_host_thread_with(
        &self,
        start: u64,
        argument: u64,
        spawn: impl FnOnce(Arc<Self>, ThreadJob) -> std::io::Result<std::thread::JoinHandle<()>>,
    ) -> Result<(), NtStatus> {
        let handle = self.start_thread_with(CreateThread::of(start, argument), false, spawn)?;
        if let Some(gateway) = &self.in_process {
            let _ = gateway.with_nt_layer(|nt| nt.close_handle(handle));
        }
        Ok(())
    }

    /// `NtCreateThreadEx` of this process's debugger (D1326): the new thread's
    /// id and TEB.
    pub(crate) fn start_thread_for_debugger(&self, ct: CreateThread) -> Result<(u32, u64), NtStatus> {
        let handle = self.start_thread_with(ct, false, |rt, job| spawn_host_thread(rt, job, || {}))?;
        let gateway = self.in_process.as_ref().ok_or(NtStatus::NOT_SUPPORTED)?;
        let tid = gateway.with_nt_layer(|nt| {
            let tid = nt.thread_id_of(&self.ctx, handle);
            let _ = nt.close_handle(handle);
            tid
        });
        let tid = tid.ok_or(NtStatus::UNSUCCESSFUL)?;
        Ok((tid, self.threads.get(tid).map_or(0, |t| t.teb)))
    }

    /// `NtCreateThreadEx`'s work: the new thread's handle. With `publish`
    /// its handle, client id and TEB go to the guest's outputs.
    fn start_thread_with(
        &self,
        ct: CreateThread,
        publish: bool,
        spawn: impl FnOnce(Arc<Self>, ThreadJob) -> std::io::Result<std::thread::JoinHandle<()>>,
    ) -> Result<Handle, NtStatus> {
        match ct.process {
            Handle::CURRENT_PROCESS => {}
            Handle::NULL => return Err(NtStatus::INVALID_HANDLE),
            // Threads in other processes are a non-goal (plan §1).
            _ => return Err(NtStatus::NOT_IMPLEMENTED),
        }
        if ct.flags & !th::CREATE_FLAGS_VALID != 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        crate::local::zero_bits_limit(ct.zero_bits)?;
        let Some(rt) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return Err(NtStatus::NOT_SUPPORTED);
        };
        let Some(gateway) = &self.in_process else {
            return Err(NtStatus::NOT_SUPPORTED);
        };
        let start_at = self.thread_start.load(Ordering::Relaxed);
        if start_at == 0 {
            return Err(NtStatus::NOT_SUPPORTED);
        }
        let reserve = thread_reserve(
            ct.stack_size,
            ct.max_stack_size,
            self.default_commit.load(Ordering::Relaxed),
            self.default_stack.load(Ordering::Relaxed),
        );
        let registration =
            gateway.with_nt_layer(|nt| nt.register_thread(ct.access, ct.attributes, ct.flags, ct.start))?;
        let gateway = self.main_gateway();
        let nt_layer::ThreadRegistration { handle, tid } = registration;
        // The direct path rolls back typed identity/handle ownership even if
        // the requested guest handle does not include THREAD_TERMINATE.
        let undo = |s: NtStatus| {
            self.abort_registration(registration, s);
            Err(s)
        };
        let (pid, peb) = (self.ctx.pid as u64, *lock(&self.peb));
        // A WoW64 thread's TEB block holds its TEB32 (D1125) and its
        // call-thunk area (D1132).
        let wow64 = self.wow64_process.get().copied();
        let build = |vm: &mut crate::vm::Vm<H>| {
            let teb_len =
                if wow64.is_some() { loader::process::x86::TEB_BLOCK_SIZE } else { nt_types::abi::Teb::ALLOC_SIZE };
            let mem = process::build_thread(vm, peb, pid, tid as u64, reserve, teb_len)?;
            if let Some(w) = wow64 {
                let stack = crate::wow64::Stack32 {
                    base: mem.stack_base,
                    limit: mem.deallocation_stack + nt_types::layout::PAGE_SIZE,
                    deallocation: mem.deallocation_stack,
                };
                if let Err(e) =
                    crate::wow64::write_teb32(vm, mem.teb, w.peb32 as u32, stack, (pid as u32, tid), w.transition)
                {
                    process::free_thread(vm, &mem);
                    return Err(e);
                }
            }
            Ok(mem)
        };
        let mem = match self.with_vm(build) {
            Ok(m) => m,
            Err(RunError::StackTooLarge(_)) => return undo(NtStatus::INVALID_PARAMETER),
            Err(_) => return undo(NtStatus::NO_MEMORY),
        };
        let info = ThreadInfo::new(tid, mem.teb);
        // What NtGetContextThread reports until the thread starts (D792),
        // and how other threads stop it afterwards (D1106).
        if let Some(g) = &self.in_process {
            let context = if wow64.is_some() {
                initial_context32(start_at, ct.start, ct.argument, mem.stack_base)
            } else {
                initial_context(start_at, ct.start, ct.argument, mem.stack_base - START_GAP)
            };
            info.park.set_start(&context);
            g.with_nt_layer(|nt| {
                nt.set_start_context(tid, &context);
                nt.set_thread_park(tid, mem.teb, info.park.clone());
            });
        }
        if publish {
            let mut outputs = vec![Output::u64(ct.handle_out, handle.0)];
            if let Some(p) = ct.client_id_out {
                outputs.push(Output::of(p, &ClientId { unique_process: pid, unique_thread: tid as u64 }));
            }
            if let Some(p) = ct.teb_out {
                outputs.push(Output::u64(p, mem.teb));
            }
            let out = nt_abi::complete(&NtReply::Out { status: NtStatus::SUCCESS, outputs }, &*self.mem);
            if !out.status.is_success() {
                self.with_vm(|vm| process::free_thread(vm, &mem));
                return undo(out.status);
            }
        }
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
            registration,
        };
        let spawned = spawn(rt, job);
        if spawned.is_err() {
            self.threads.remove(tid);
            self.with_vm(|vm| process::free_thread(vm, &mem));
            return undo(NtStatus::INSUFFICIENT_RESOURCES);
        }
        Ok(handle)
    }

    /// The body of a new guest thread's host thread.
    pub(crate) fn thread_main(self: &Arc<Self>, job: ThreadJob) {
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
        if let Ok(Ended::Process(code)) = &ended {
            self.debug_process_ended(job.info.tid, *code);
        }
        self.threads.remove(job.info.tid);
        self.with_modules(|m, env| m.remove_thread(env, job.info.teb));
        if let Some(g) = &self.in_process {
            // Another thread ended it in a call whose request goes on (D1415).
            g.with_nt_layer(|nt| nt.memory_gone(job.mem.deallocation_stack..job.mem.stack_base));
        }
        self.with_vm(|vm| process::free_thread(vm, &job.mem));
        match ended {
            Ok(Ended::Thread) => {}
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
        }
    }

    fn run_thread(self: &Arc<Self>, job: &ThreadJob) -> Result<Ended, RunError> {
        let host_err = |what: &'static str| move |e: std::io::Error| RunError::Host { what, err: e.to_string() };
        let stack = sys::mm::HostStack::with_guard(HOST_GATE_STACK_SIZE, HOST_GATE_STACK_GUARD)
            .map_err(host_err("host gate stack"))?;
        let d = self.clone();
        let _gate = sys::gate::install(&stack, Rc::new(move |call| d.dispatch(call)));
        let _armed = self.arm_faults(job.mem.deallocation_stack);
        sys::thread::set_gs_base(job.info.teb).map_err(host_err("setting the GS base"))?;
        // A WoW64 thread's FS for 32-bit code: an LDT entry on its TEB32,
        // the host's own FS base saved in its TEB64 for the way back (D1125).
        let wow64 = self.wow64_process.get().is_some();
        let _ldt = if wow64 {
            let teb32 = job.info.teb + u64::from(loader::process::x86::TEB32_OFFSET);
            let e = sys::wow64::LdtEntry::new(teb32 as u32, nt_types::abi::Teb::ALLOC_SIZE as u32)
                .map_err(host_err("the TEB32's LDT entry"))?;
            e.use_on_this_thread();
            let fs = sys::wow64::host_fs_base().map_err(host_err("reading the host FS base"))?;
            let at = job.info.teb + std::mem::offset_of!(nt_types::abi::TebBlock, wow64_host_fs) as u64;
            self.with_vm(|vm| vm.write(at, &fs.to_le_bytes())).map_err(|err| RunError::Vm { what: "TEB64", err })?;
            Some(e)
        } else {
            None
        };
        let _park = sys::park::register(job.info.park.clone());
        job.info.set_host_tid(sys::thread::gettid());
        let caller: Arc<dyn GuestCaller> = if wow64 {
            Arc::new(crate::wow64::Sys32Caller::new(job.mem.stack_base))
        } else {
            Arc::new(SysCaller::new(job.mem.stack_base))
        };
        let _current = threads::enter(Current {
            gw: job.gateway.clone(),
            ctx: job.ctx,
            caller: caller.clone(),
            info: job.info.clone(),
        });
        // The start gate (D75).
        match self.thread_started(job.info.teb) {
            Completion::Return(s) if s.is_success() => {}
            Completion::ExitProcess(code) => return Ok(Ended::Process(code)),
            Completion::Park => {
                sys::park::killed_or_park();
            }
            // Terminated before it ran, or refused.
            _ => return Ok(Ended::Thread),
        }
        self.debug_thread_started(job.start);
        let ended = if sys::park::killed().is_some() { Ok(Ended::Thread) } else { self.run_started(job, &*caller) };
        // Another thread ended it (D1106).
        match self.finish_killed_thread(job.ctx.tid) {
            Some(code) => Ok(Ended::Process(code)),
            None => ended,
        }
    }

    /// The thread's run once it has passed its start gate.
    fn run_started(&self, job: &ThreadJob, caller: &dyn GuestCaller) -> Result<Ended, RunError> {
        // A context NtSetContextThread gave before the thread passed its
        // gate (D792): it goes on the stack below its RSP, and the
        // thread's start calls (DLL_THREAD_ATTACH, APCs) run below it, as
        // LdrInitializeThunk runs below the initial context on Windows
        // (inferred); then RtlRestoreContext loads it. A 32-bit thread's
        // needs no place: the host loads it (D1191).
        let wow64 = self.wow64_process.get().is_some();
        let restore =
            match self.in_process.as_ref().and_then(|g| g.with_nt_layer(|nt| nt.take_start_context(job.ctx.tid))) {
                Some(c) => {
                    job.info.park.set_start(&c);
                    let at = if wow64 { self.start_stack32(&c) } else { self.place_start_context(&c) };
                    let Some(at) = at else { return Ok(Ended::Thread) };
                    caller.set_stack_top(at);
                    Some(c)
                }
                None => None,
            };
        match self.thread_attach(job.info.teb, job.flags & th::SKIP_THREAD_ATTACH == 0) {
            Ok(()) => {}
            Err(InitError::Exit(code)) => return Ok(Ended::Process(code)),
            Err(InitError::ThreadExit(_)) => return Ok(Ended::Thread),
            Err(InitError::Host(e)) => return Err(e),
            Err(InitError::Failed(_)) => {}
        }
        // APCs queued before the thread ran: it begins by calling them
        // (QueueUserAPC's documentation, D245).
        match self.deliver_user_apcs() {
            Ok(_) => {}
            Err(GateResult::Exit(code)) => return Ok(Ended::Process(code)),
            Err(_) => return Ok(Ended::Thread),
        }
        let start = if wow64 {
            initial_context32(job.start_at, job.start, job.argument, job.mem.stack_base)
        } else {
            initial_context(job.start_at, job.start, job.argument, job.mem.stack_base - START_GAP)
        };
        let r = self
            .enter_start(start, restore)
            .map_err(|e| RunError::Host { what: "entering a thread", err: e.to_string() })?;
        Ok(match r {
            // Its context could not be placed.
            None => Ended::Thread,
            Some(GuestReturn::ThreadExited(_)) => Ended::Thread,
            Some(GuestReturn::Exited(code)) => Ended::Process(code),
            // RtlUserThreadStart never returns; if it did, end the thread
            // as RtlExitUserThread would.
            Some(GuestReturn::Returned(code)) => match self.exit_thread(sys::entry::IntegerReturn(code).u32()) {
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
            self.call_tls_callbacks(&s, DLL_THREAD_ATTACH)?;
            // Under a frame of NULL (D687); TLS callbacks are not observed.
            if let Some(entry) = s.entry {
                self.call_thread_attach(entry, [s.base, DLL_THREAD_ATTACH, 0])?;
            }
        }
        Ok(())
    }

    /// `LdrShutdownThread`: every module's `DLL_THREAD_DETACH`, in reverse
    /// initialization order, under the loader lock; then the thread's TLS
    /// blocks go.
    pub(crate) fn shutdown_thread(&self) -> GateResult {
        if let Err(g) = self.shutdown_windows() {
            return g;
        }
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
            self.call_tls_callbacks(&s, DLL_THREAD_DETACH)?;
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

/// Start the host thread of a new guest thread; `ended` runs on it once
/// the guest thread is done (D654 item 4: a `CtrlRoutine` thread's end).
pub(crate) fn spawn_host_thread<H: Host>(
    rt: Arc<Runtime<H>>,
    job: ThreadJob,
    ended: impl FnOnce() + Send + 'static,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new().name(format!("guest-thread-{}", job.info.tid)).stack_size(HOST_THREAD_STACK).spawn(
        move || {
            rt.host_thread(|| rt.thread_main(job));
            ended();
        },
    )
}

/// How far below the stack's top `sys::entry::enter_guest` enters a new
/// thread's `RtlUserThreadStart` with three arguments: their 32-byte home
/// area, then the return address (D792).
const START_RSP_BELOW_TOP: u64 = 40;

/// What a new thread's stack holds above that frame when it starts
/// (D799): Windows' initial RSP for a new thread was 0x798 below its
/// `StackBase` (native run 48656215886, once, on a windows-2025 runner;
/// whether it varies with the processor's extended state size is not
/// observed), so the frame starts 0x770 below the top. What Windows keeps
/// there (the initial context record, inferred) is not reproduced.
const START_GAP: u64 = 0x798 - START_RSP_BELOW_TOP;

/// A new thread's context as it will start (D792): `RtlUserThreadStart`
/// with the start routine in RCX and its argument in RDX, the RSP it is
/// entered with, the user selectors and the default MXCSR and x87 control
/// word (as `RtlInitializeContext` gives). Windows' RIP, RCX and RDX for a
/// suspended thread are as widely described; its RSP, 0x798 below the
/// stack base, was observed (D799).
pub(crate) fn initial_context(start_at: u64, start: u64, argument: u64, stack_top: u64) -> Context {
    let mut c = Context {
        context_flags: Context::FULL | Context::SEGMENTS,
        rip: start_at,
        rcx: start,
        rdx: argument,
        rsp: stack_top - START_RSP_BELOW_TOP,
        eflags: 0x202,
        seg_cs: Context::USER_CS,
        seg_ss: Context::USER_SS,
        seg_ds: Context::USER_SS,
        seg_es: Context::USER_SS,
        seg_gs: Context::USER_SS,
        seg_fs: 0x53,
        mx_csr: Context::DEFAULT_MXCSR,
        ..Context::default()
    };
    c.flt_save.mx_csr = Context::DEFAULT_MXCSR;
    c.flt_save.control_word = Context::DEFAULT_FPU_CW;
    c
}

/// How far below its `StackBase` a 32-bit thread's initial ESP is (D1191):
/// the outermost frame of a 32-bit thread, `_RtlUserThreadStart`'s, has its
/// saved EBP at `StackBase - 0x14` in published debugger listings of Windows.
/// Windows varies it: native run 51756426351 found 124 and 520 bytes (D1250).
const START_ESP_BELOW_BASE: u64 = 0x10;

/// [`initial_context`] of a 32-bit thread (D1191): the 32-bit
/// `RtlUserThreadStart` with the start routine in EAX and its argument in
/// EBX, as widely described for Windows, and EBP 0, which ends a walk of the
/// frames.
pub(crate) fn initial_context32(start_at: u64, start: u64, argument: u64, stack_base: u64) -> Context {
    let mut c = Context {
        rip: start_at,
        rax: start,
        rbx: argument,
        rsp: stack_base - START_ESP_BELOW_BASE,
        eflags: 0x202,
        mx_csr: Context::DEFAULT_MXCSR,
        ..Context::default()
    };
    c.flt_save.mx_csr = Context::DEFAULT_MXCSR;
    // Native run 51756426351 reads it so (D1250).
    c.flt_save.mx_csr_mask = 0xFFFF;
    c.flt_save.control_word = Context::DEFAULT_FPU_CW;
    c.as_x86()
}

impl<H: Host> Runtime<H> {
    /// The top of the stack below the ESP of a 32-bit start context `c`, for
    /// the thread's start calls: `None`, logged, if nothing can be pushed
    /// there: the thread ends, as [`Runtime::place_start_context`] has it.
    fn start_stack32(&self, c: &Context) -> Option<u64> {
        const PUSHED: u64 = 64;
        let top = c.rsp & 0xFFFF_FFF0;
        let usable = top >= PUSHED && self.mem.write(top - PUSHED, &[0; PUSHED as usize]).is_ok();
        if !usable {
            let tid = self.tid();
            self.log(&format!("thread {tid}: no stack below its start context's ESP {:#x}; the thread ends", c.rsp));
        }
        usable.then_some(top)
    }

    /// [`Runtime::enter_start`] in 32-bit code with the registers `c`.
    fn enter_start32(&self, mut c: Context) -> Result<Option<GuestReturn>, sys::entry::EntryError> {
        loop {
            if self.start_stack32(&c).is_none() {
                return Ok(None);
            }
            match sys::wow64::enter_start32(&c)? {
                StartReturn::Ended(r) => return Ok(Some(r)),
                StartReturn::Changed(new, flags) => c.copy_parts(&new, flags),
            }
        }
    }

    /// Write a start context `c` on the guest stack below its RSP, 64-byte
    /// aligned (D792): its address, or `None`, logged, if it cannot be
    /// written or ntdll has no `RtlRestoreContext`: the thread ends.
    fn place_start_context(&self, c: &Context) -> Option<u64> {
        let place = || {
            if self.context_restore.load(Ordering::Relaxed) == 0 {
                return None;
            }
            let at = c.rsp.checked_sub(core::mem::size_of::<Context>() as u64)? & !63;
            self.mem.write(at, &guest_mem::to_bytes(c)).ok()?;
            Some(at)
        };
        let at = place();
        if at.is_none() {
            let (tid, rsp) = (self.tid(), c.rsp);
            self.log(&format!("thread {tid}: its start context (RSP {rsp:#x}) cannot be placed; the thread ends"));
        }
        at
    }

    /// The calling thread enters guest code as `start` says, or with the
    /// registers `restore` if `NtSetContextThread` gave it some, before it
    /// ran (D792) or up to this very moment (D1106). `None`: they could not
    /// be placed.
    pub(crate) fn enter_start(
        &self,
        start: Context,
        mut restore: Option<Context>,
    ) -> Result<Option<GuestReturn>, sys::entry::EntryError> {
        if Context::is_x86(start.context_flags) {
            return self.enter_start32(restore.unwrap_or(start));
        }
        loop {
            let r = match &restore {
                Some(c) => {
                    let Some(at) = self.place_start_context(c) else { return Ok(None) };
                    sys::entry::enter_start(self.context_restore.load(Ordering::Relaxed), at, [at, 0, 0])?
                }
                None => {
                    let top = start.rsp + START_RSP_BELOW_TOP;
                    sys::entry::enter_start(start.rip, top, [start.rcx, start.rdx, 0])?
                }
            };
            match r {
                StartReturn::Ended(r) => return Ok(Some(r)),
                StartReturn::Changed(c, flags) => restore.get_or_insert(start).copy_parts(&c, flags),
            }
        }
    }

    /// The calling thread `tid`, past its start gate, has left guest code
    /// for good. If another thread ended it (D1106), it gives back what it
    /// holds here, as one that calls `NtTerminateThread` itself keeps
    /// nothing: the loader lock and its windows. No `DLL_THREAD_DETACH` and
    /// no TLS callback runs (`TerminateThread`'s documentation). Then its
    /// NT object is signaled. The process's exit code if it was the last.
    pub(crate) fn finish_killed_thread(&self, tid: u32) -> Option<u32> {
        self.end_wait_node(tid);
        sys::park::killed()?;
        let gateway = self.in_process.as_ref()?;
        self.loader.release_all(tid);
        let _ = self.shutdown_windows();
        match gateway.with_nt_layer(|nt| nt.finish_killed_thread(tid))? {
            NtReply::ExitProcess { exit_status } => {
                self.note_exit_recorded();
                Some(exit_status)
            }
            _ => {
                self.debug_thread_ended(tid, sys::park::killed().unwrap_or(0));
                None
            }
        }
    }
}

impl<H: Host> Runtime<H> {
    /// Thread `tid` has left guest code for good: mark its node in ntdll's
    /// wait table (D1218), which may still be linked, so that no wake-up goes
    /// to it and another thread may have it.
    fn end_wait_node(&self, tid: u32) {
        let Some(t) = self.threads.get(tid) else { return };
        let word = if self.wow64_process.get().is_some() {
            u64::from(loader::process::x86::TEB32_OFFSET) + TebBlock::x86_offset("wait_node") as u64
        } else {
            offset_of!(TebBlock, wait_node) as u64
        };
        let mut node = [0u8; 8];
        if self.mem.read(t.teb + word, &mut node).is_ok() && node != [0; 8] {
            let at = u64::from_le_bytes(node).wrapping_add(offset_of!(WaitNode, ended) as u64);
            let _ = self.mem.write(at, &1u32.to_le_bytes());
        }
    }
}

/// What a new thread's host thread needs.
pub(crate) struct ThreadJob {
    info: Arc<ThreadInfo>,
    ctx: CallCtx,
    mem: ThreadMemory,
    /// `RtlUserThreadStart`.
    start_at: u64,
    pub(crate) start: u64,
    pub(crate) argument: u64,
    flags: u32,
    gateway: Arc<dyn NtGateway>,
    /// Registration retained for failure rollback.
    registration: nt_layer::ThreadRegistration,
}

/// A new thread's stack reservation for `NtCreateThreadEx`'s `StackSize`
/// (the commit) and `MaximumStackSize` (the reserve), D805: 0 takes the
/// image's `SizeOfStackCommit` or `SizeOfStackReserve`, and a commit at
/// least the reserve makes the reserve the commit rounded up to 1 MB
/// (Learn, "Thread Stack Size"; `rtl::fiber::stack_sizes`). A commit below
/// the reserve leaves the reserve alone: `CreateThread(dwStackSize = 64
/// KiB)` gets the image's reserve, not 64 KiB. A size that overflows is
/// `u64::MAX`, which [`process::build_thread`] refuses.
fn thread_reserve(commit: u64, reserve: u64, image_commit: u64, image_reserve: u64) -> u64 {
    rtl::fiber::stack_sizes(commit, reserve, image_commit, image_reserve).map_or(u64::MAX, |s| s.reserve)
}

#[cfg(test)]
mod tests {

    /// D805: a target program's `CreateThread(dwStackSize = 64 KiB)`
    /// threads get the image's 4 MiB reserve, not 64 KiB; an explicit
    /// reserve is kept, and a commit at least the reserve rounds it to 1 MB.
    #[test]
    fn a_commit_below_the_reserve_keeps_the_images_reserve() {
        const MB: u64 = 0x10_0000;
        assert_eq!(thread_reserve(0x1_0000, 0, 0x1000, 4 * MB), 4 * MB);
        assert_eq!(thread_reserve(0x3_0000, 0, 0x1000, 4 * MB), 4 * MB);
        assert_eq!(thread_reserve(0, MB, 0x1000, 4 * MB), MB);
        assert_eq!(thread_reserve(0, 0, 0x1000, 4 * MB), 4 * MB);
        assert_eq!(thread_reserve(5 * MB, 0, 0x1000, 4 * MB), 5 * MB);
        assert_eq!(thread_reserve(0x48_1000, 0, 0x1000, 4 * MB), 5 * MB);
        assert_eq!(thread_reserve(0x2_0000, 0x1_0000, 0x1000, 4 * MB), MB);
        assert_eq!(thread_reserve(u64::MAX, 0, 0x1000, MB), u64::MAX);
    }
    /// D1191: what a 32-bit thread's registers are before it runs.
    #[test]
    fn a_32_bit_thread_starts_with_its_routine_in_eax() {
        use nt_types::abi::Context32;
        let c = initial_context32(0x7000_1000, 0x40_1000, 0x1234, 0x20_0000);
        assert!(Context::is_x86(c.context_flags));
        let c = Context32::from_wide(&c);
        assert_eq!((c.eip, c.eax, c.ebx), (0x7000_1000, 0x40_1000, 0x1234));
        assert_eq!((c.esp, c.ebp, c.eflags), (0x1F_FFF0, 0, 0x202));
        assert_eq!((c.seg_cs, c.seg_fs, c.seg_ss), (Context32::USER_CS, Context32::USER_FS, Context32::USER_DS));
        assert_eq!((c.float_save.control_word, c.float_save.tag_word), (0x027F, 0xFFFF));
        assert_eq!(c.extended_registers[0][24..32], [0x80, 0x1F, 0, 0, 0xFF, 0xFF, 0, 0], "MXCSR and its mask");
    }

    use super::*;
    use crate::testing::{MockHost, VmMemory};
    use crate::vm::{MemType, Protect, Vm};
    use guest_mem::{GuestMemory, GuestPtr};
    use nt_layer::{NtLayer, Roots, Streams, SystemInfo, Vfs};
    use std::sync::Mutex;

    #[test]
    fn direct_startup_shares_memory_and_creation_failures_roll_back() {
        let dir = std::env::temp_dir().join(format!("minwine-typed-spawn-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let vfs = Vfs::new(&Roots { drive_c: &dir, system32: Some(&dir), work: Some(&dir) }).unwrap();
        let nt = NtLayer::new(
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
            rt.create_thread_with(ct, |_, _| Err(std::io::Error::other("injected host spawn failure"))),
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
