//! The dispatcher behind the gate (plan §4.2).
//!
//! `sys::gate` calls [`Runtime::dispatch`] on the host gate stack with the
//! guest address of a `RawCall`. The record is copied out of guest memory
//! once, then routed by the syscall table: `Local` calls run here, `Broker`
//! calls go through the gateway, and unknown numbers return
//! `STATUS_NOT_IMPLEMENTED`.
//!
//! Module initialization (M4) calls guest code: `DllMain` and TLS
//! callbacks, at process start on the main guest stack and from
//! `LdrLoadDll`, `LdrUnloadDll` and `LdrShutdownProcess` nested inside the
//! gate call ([`GuestCaller`]). The module lock is never held while guest
//! code runs, so that code can call the loader again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use gateway::{CallCtx, Completion, NtGateway};
use guest_mem::GuestMemory;
use nt_abi::local::LocalRequest;
use nt_abi::{NtReply, Output};
use nt_types::file::access;
use nt_types::layout::peb;
use nt_types::{Class, Handle, NtStatus, RawCall, Sysno};
use pe::{Image, Symbol};
use sys::entry::GuestReturn;
use sys::gate::GateResult;

use crate::client::{Client, SCRATCH_SIZE};
use crate::clock::TimeBase;
use crate::modules::{self, DLL_PROCESS_ATTACH, DLL_PROCESS_DETACH, InitStep, ModuleEnv, Modules, Search};
use crate::vm::{Host, MemType, Protect, Vm};
use crate::{RunError, local};

/// How the runtime calls guest code: `extern "win64" fn(a1, a2, a3) -> u32`.
pub trait GuestCaller {
    fn call(&self, entry: u64, args: [u64; 3]) -> Result<GuestReturn, RunError>;
}

/// The caller before the process can run guest code: refuses.
#[derive(Debug)]
struct NoGuest;

impl GuestCaller for NoGuest {
    fn call(&self, entry: u64, _: [u64; 3]) -> Result<GuestReturn, RunError> {
        Err(RunError::Host { what: "calling guest code", err: format!("no guest thread to call {entry:#x} on") })
    }
}

/// The production caller: on the main guest stack at process start, nested
/// inside the gate call from the dispatcher (`sys::gate::call_nested`).
#[derive(Debug)]
pub struct SysCaller {
    /// Top of the main thread's guest stack.
    pub stack_top: u64,
}

impl GuestCaller for SysCaller {
    fn call(&self, entry: u64, args: [u64; 3]) -> Result<GuestReturn, RunError> {
        if sys::gate::in_gate_call() {
            sys::gate::call_nested(entry, args)
                .map_err(|e| RunError::Host { what: "calling guest code from a gate call", err: e.to_string() })
        } else {
            sys::entry::enter_guest(entry, self.stack_top, args)
                .map_err(|e| RunError::Host { what: "entering the guest", err: e.to_string() })
        }
    }
}

/// Why initialization stopped.
#[derive(Debug)]
pub enum InitError {
    /// The guest exited the process from inside a callback.
    Exit(u32),
    /// This module's `DllMain(PROCESS_ATTACH)` returned FALSE.
    Failed(String),
    Host(RunError),
}

/// The guest process's runtime state: what the dispatcher needs.
pub struct Runtime<H> {
    vm: Arc<Mutex<Vm<H>>>,
    gw: Arc<dyn NtGateway>,
    mem: Arc<dyn GuestMemory>,
    /// The identity of the calling thread for the in-process gateway: the
    /// synthetic ids of the bootstrap (D65). The ring gateway ignores it
    /// and the broker takes the identity from the slot.
    ctx: CallCtx,
    /// The broker has recorded the process's exit (it answered a call with
    /// `ExitProcess`).
    exit_recorded: AtomicBool,
    modules: Mutex<Modules>,
    time: TimeBase,
    caller: Mutex<Arc<dyn GuestCaller>>,
    /// The PEB, once built: passed as `lpReserved` for static loads.
    peb: Mutex<u64>,
}

impl<H> std::fmt::Debug for Runtime<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runtime").field("ctx", &self.ctx).finish_non_exhaustive()
    }
}

/// [`ModuleEnv`] over the runtime: image bytes through the broker, the VA
/// manager behind its lock.
struct Env<'a, H> {
    rt: &'a Runtime<H>,
}

impl<H: Host> ModuleEnv for Env<'_, H> {
    type H = H;
    fn read_file(&mut self, nt_path: &str) -> Result<Vec<u8>, NtStatus> {
        self.rt.read_file(nt_path)
    }
    fn log(&mut self, msg: &str) {
        self.rt.log(msg);
    }
    fn vm<R>(&mut self, f: impl FnOnce(&mut Vm<H>) -> R) -> R {
        f(&mut self.rt.lock_vm())
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A poisoned lock means a panic in the gate, which terminated the
    // guest (plan §4.2); the state is only read on the way out.
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Copy a reply out and return its status to the guest.
fn reply(r: NtReply, mem: &dyn GuestMemory) -> GateResult {
    GateResult::Return(nt_abi::complete(&r, mem).status.to_raw())
}

fn status(s: NtStatus) -> GateResult {
    GateResult::Return(s.to_raw())
}

impl<H: Host> Runtime<H> {
    pub fn new(vm: Arc<Mutex<Vm<H>>>, gw: Arc<dyn NtGateway>, mem: Arc<dyn GuestMemory>, ctx: CallCtx) -> Self {
        Runtime {
            vm,
            gw,
            mem,
            ctx,
            exit_recorded: AtomicBool::new(false),
            modules: Mutex::new(Modules::new()),
            time: TimeBase::new(),
            caller: Mutex::new(Arc::new(NoGuest)),
            peb: Mutex::new(0),
        }
    }

    fn lock_vm(&self) -> MutexGuard<'_, Vm<H>> {
        lock(&self.vm)
    }

    /// Run `f` on the VA manager.
    pub fn with_vm<R>(&self, f: impl FnOnce(&mut Vm<H>) -> R) -> R {
        f(&mut self.lock_vm())
    }

    /// Run `f` on the module table.
    fn with_modules<R>(&self, f: impl FnOnce(&mut Modules, &mut Env<'_, H>) -> R) -> R {
        let mut m = lock(&self.modules);
        f(&mut m, &mut Env { rt: self })
    }

    /// The process's time base.
    pub fn time(&self) -> TimeBase {
        self.time
    }

    /// How guest code is called from now on.
    pub fn set_caller(&self, caller: Arc<dyn GuestCaller>) {
        *lock(&self.caller) = caller;
    }

    fn call_guest(&self, entry: u64, args: [u64; 3]) -> Result<GuestReturn, RunError> {
        let caller = lock(&self.caller).clone();
        caller.call(entry, args)
    }

    /// Run `f` with a broker client whose scratch region is a fresh
    /// read-write reservation, released afterwards. The VA manager is not
    /// locked while `f` runs: guest memory accesses consult it.
    fn with_client<R>(&self, f: impl FnOnce(&Client<'_>) -> Result<R, NtStatus>) -> Result<R, NtStatus> {
        let scratch = self
            .with_vm(|vm| {
                let b = vm.reserve(None, SCRATCH_SIZE, MemType::Private, Protect::ReadWrite)?;
                vm.commit(b, SCRATCH_SIZE, Protect::ReadWrite).map(|()| b)
            })
            .map_err(|_| NtStatus::NO_MEMORY)?;
        let client = Client { gw: self.gw.as_ref(), mem: &*self.mem, ctx: self.ctx, scratch };
        let r = f(&client);
        let _ = self.with_vm(|vm| vm.release(scratch));
        r
    }

    /// A broker call of the runtime's own; notes an exit the broker
    /// recorded.
    fn gw_call(&self, call: &RawCall) -> Completion {
        let c = self.gw.call(self.ctx, call);
        if matches!(c, Completion::ExitProcess(_)) {
            self.exit_recorded.store(true, Ordering::Release);
        }
        c
    }

    /// A diagnostic line through `MinwineLog`, which the broker prints as
    /// `minwine[guest]: ...` (D66). Best effort: without guest memory for
    /// the message, it is dropped.
    pub fn log(&self, msg: &str) {
        let _ = self.with_client(|c| c.log(msg));
    }

    /// Tell the broker where the PEB is (`MinwineProcessStarted`, D65).
    pub fn process_started(&self, peb_addr: u64) -> Result<(), NtStatus> {
        match self.gw_call(&RawCall::new(Sysno::MinwineProcessStarted, &[peb_addr])) {
            Completion::Return(s) if s.is_success() => Ok(()),
            Completion::Return(s) => Err(s),
            Completion::ExitProcess(_) => Err(NtStatus::INTERNAL_ERROR),
        }
    }

    /// The process ends with `code`. Every orderly exit goes through the
    /// broker (D66): unless the broker recorded the exit already, it gets
    /// `NtTerminateProcess(-1, code)` now. Returns the exit code the broker
    /// recorded.
    pub fn finish(&self, code: u32) -> u32 {
        if self.exit_recorded.load(Ordering::Acquire) {
            return code;
        }
        match self.gw_call(&RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, code as u64])) {
            Completion::ExitProcess(c) => c,
            Completion::Return(_) => code,
        }
    }

    /// Read a whole file through the broker.
    pub fn read_file(&self, nt_path: &str) -> Result<Vec<u8>, NtStatus> {
        self.with_client(|c| c.read_file(nt_path))
    }

    /// Open a directory through the broker; the handle stays open.
    pub fn open_directory(&self, dos_path: &str) -> Result<Handle, NtStatus> {
        self.with_client(|c| {
            c.open(&format!(r"\??\{dos_path}"), access::FILE_TRAVERSE, nt_types::file::options::FILE_DIRECTORY_FILE)
        })
    }

    /// Load ntdll, then the exe from `bytes` with its imports. Returns the
    /// exe's image and base.
    pub fn load_process_modules(&self, file_name: &str, bytes: &[u8]) -> Result<(Image, u64), RunError> {
        self.with_modules(|m, env| {
            m.load_dll(env, "ntdll.dll", "")?;
            m.load_exe(env, file_name, bytes)
        })
    }

    /// ntdll's base and entry point.
    pub fn ntdll_entry(&self) -> Option<(u64, u64)> {
        let m = lock(&self.modules);
        let ntdll = m.get("ntdll.dll")?;
        Some((ntdll.base, ntdll.entry?))
    }

    /// The PEB is built: point `PEB.Ldr` at the loader data.
    pub fn set_peb(&self, peb_addr: u64) -> Result<(), RunError> {
        *lock(&self.peb) = peb_addr;
        let ldr = lock(&self.modules).ldr_data().unwrap_or(0);
        self.with_vm(|vm| vm.write(peb_addr + peb::LDR as u64, &ldr.to_le_bytes()))
            .map_err(|err| RunError::Vm { what: "PEB", err })
    }

    /// The main thread's TEB is built: lay out its static TLS.
    pub fn set_main_teb(&self, teb: u64) -> Result<(), RunError> {
        self.with_modules(|m, env| m.set_main_teb(env, teb))
    }

    /// Process start, after ntdll's own initialization: initialize every
    /// DLL in dependency order, then run the exe's TLS callbacks. Returns
    /// the exit code if the process must end instead of entering the exe.
    pub fn start_process(&self, exe: &str) -> Result<Option<u32>, RunError> {
        self.with_modules(|m, env| {
            m.begin_init(env, "ntdll.dll");
            m.end_init(env, "ntdll.dll");
        });
        let steps = lock(&self.modules).init_steps(exe);
        let peb_addr = *lock(&self.peb);
        let r = self.run_init(steps, peb_addr);
        lock(&self.modules).end_process_start();
        match r {
            Ok(()) => Ok(None),
            Err(InitError::Exit(code)) => Ok(Some(code)),
            Err(InitError::Failed(name)) => {
                self.log(&format!("{name}: DllMain failed during process initialization"));
                Ok(Some(NtStatus::DLL_INIT_FAILED.to_raw()))
            }
            Err(InitError::Host(e)) => Err(e),
        }
    }

    /// The exe's entry point returned: detach every DLL. Returns a new exit
    /// code if a callback exited the process.
    pub fn end_process(&self) -> Result<Option<u32>, RunError> {
        let steps = self.with_modules(|m, env| m.shutdown_steps(env));
        let peb_addr = *lock(&self.peb);
        match self.run_detach(steps, peb_addr) {
            Ok(()) => Ok(None),
            Err(InitError::Exit(code)) => Ok(Some(code)),
            Err(InitError::Host(e)) => Err(e),
            Err(InitError::Failed(_)) => Ok(None),
        }
    }

    fn call_step(&self, entry: u64, args: [u64; 3]) -> Result<u32, InitError> {
        match self.call_guest(entry, args).map_err(InitError::Host)? {
            GuestReturn::Returned(v) => Ok(v),
            GuestReturn::Exited(code) => Err(InitError::Exit(code)),
        }
    }

    /// Initialize modules: for each, its TLS callbacks (with a NULL
    /// reserved argument, as on Windows), then its `DllMain` with
    /// `DLL_PROCESS_ATTACH`. A `DllMain` that returns FALSE gets
    /// `DLL_PROCESS_DETACH` at once, as Windows documents, and stops the
    /// initialization.
    fn run_init(&self, steps: Vec<InitStep>, reserved: u64) -> Result<(), InitError> {
        for s in steps {
            self.with_modules(|m, env| m.begin_init(env, &s.name));
            for &cb in &s.callbacks {
                self.call_step(cb, [s.base, DLL_PROCESS_ATTACH, 0])?;
            }
            if let Some(entry) = s.entry
                && self.call_step(entry, [s.base, DLL_PROCESS_ATTACH, reserved])? == 0
            {
                self.call_step(entry, [s.base, DLL_PROCESS_DETACH, reserved])?;
                return Err(InitError::Failed(s.name));
            }
            self.with_modules(|m, env| m.end_init(env, &s.name));
        }
        Ok(())
    }

    /// Detach modules: their TLS callbacks, then `DllMain` with
    /// `DLL_PROCESS_DETACH`.
    fn run_detach(&self, steps: Vec<InitStep>, reserved: u64) -> Result<(), InitError> {
        for s in steps {
            for &cb in &s.callbacks {
                self.call_step(cb, [s.base, DLL_PROCESS_DETACH, 0])?;
            }
            if let Some(entry) = s.entry {
                self.call_step(entry, [s.base, DLL_PROCESS_DETACH, reserved])?;
            }
        }
        Ok(())
    }

    /// Handle the call whose `RawCall` is at guest address `call`.
    pub fn dispatch(&self, call: u64) -> GateResult {
        let mut raw = [0u8; RawCall::SIZE];
        if self.mem.read(call, &mut raw).is_err() {
            return status(NtStatus::ACCESS_VIOLATION);
        }
        // Copied once; nothing below reads the guest's record again.
        let call = RawCall::from_bytes(&raw);
        let Some(nr) = Sysno::from_raw(call.nr) else {
            return status(NtStatus::NOT_IMPLEMENTED);
        };
        match nr.desc().class {
            Class::Broker => match self.gw_call(&call) {
                Completion::Return(s) => status(s),
                Completion::ExitProcess(code) => GateResult::Exit(code),
            },
            Class::Local => self.local(&call),
        }
    }

    fn local(&self, call: &RawCall) -> GateResult {
        let req = match nt_abi::local::decode(call, &*self.mem) {
            Ok(r) => r,
            Err(s) => return status(s),
        };
        let mem = &*self.mem;
        match req {
            LocalRequest::LoadDll { search_flags, characteristics, name, handle_out } => {
                self.load_dll(search_flags, characteristics, &name, handle_out)
            }
            LocalRequest::GetDllHandle { name, handle_out } => {
                let name = String::from_utf16(&name).map_err(|_| NtStatus::DLL_NOT_FOUND);
                reply(pointer_reply(name.and_then(|n| lock(&self.modules).dll_handle(&n)), handle_out), mem)
            }
            LocalRequest::GetProcedureAddress { module, name, ordinal, address_out } => {
                self.procedure(module, name, ordinal, address_out)
            }
            LocalRequest::UnloadDll { base } => self.unload_dll(base),
            LocalRequest::ShutdownProcess => match self.end_process() {
                Ok(None) => status(NtStatus::SUCCESS),
                Ok(Some(code)) => GateResult::Exit(code),
                Err(e) => {
                    self.log(&format!("process shutdown: {e}"));
                    status(NtStatus::INTERNAL_ERROR)
                }
            },
            LocalRequest::AddRefDll { flags, base } => {
                status(lock(&self.modules).add_ref(flags, base).err().unwrap_or(NtStatus::SUCCESS))
            }
            LocalRequest::DisableThreadCallouts { base } => {
                status(self.with_modules(|m, env| m.disable_thread_calls(env, base)).err().unwrap_or(NtStatus::SUCCESS))
            }
            LocalRequest::FailClosedThunk { id } => {
                let name = lock(&self.modules).thunk_name(id).map(str::to_string);
                let name = name.unwrap_or_else(|| format!("unknown import thunk {id}"));
                self.log(&format!("{name} is not implemented: terminating with STATUS_NOT_IMPLEMENTED"));
                self.terminate(NtStatus::NOT_IMPLEMENTED)
            }
            LocalRequest::QuerySystemTime { time_out } => {
                let t = self.time.system_time();
                reply(NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::u64(time_out, t)] }, mem)
            }
            LocalRequest::QueryPerformanceCounter { counter_out, frequency_out } => {
                let mut outputs = vec![Output::u64(counter_out, self.time.interrupt_time())];
                if let Some(f) = frequency_out {
                    outputs.push(Output::u64(f, nt_types::layout::kuser_shared_data::QPC_FREQUENCY_VALUE));
                }
                reply(NtReply::Out { status: NtStatus::SUCCESS, outputs }, mem)
            }
            LocalRequest::FlushInstructionCache { process } => {
                // x86 keeps instruction caches coherent: nothing to flush.
                status(if process == Handle::CURRENT_PROCESS { NtStatus::SUCCESS } else { NtStatus::INVALID_HANDLE })
            }
            // The VA manager is unlocked again before copy-out, which
            // consults it.
            other => {
                let r = local::handle(&mut self.lock_vm(), other);
                reply(r, mem)
            }
        }
    }

    /// End the process with `code`, recorded by the broker as
    /// `NtTerminateProcess(-1, code)` would.
    fn terminate(&self, code: NtStatus) -> GateResult {
        let call = RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, code.to_raw() as u64]);
        match self.gw_call(&call) {
            Completion::ExitProcess(c) => GateResult::Exit(c),
            Completion::Return(_) => GateResult::Exit(code.to_raw()),
        }
    }

    /// `LdrLoadDll`: load, then initialize what was added. A failed
    /// `DllMain` unloads the whole load again.
    fn load_dll(
        &self,
        search_flags: Option<u32>,
        characteristics: u32,
        name: &[u16],
        handle_out: guest_mem::GuestPtr<u64>,
    ) -> GateResult {
        // IMAGE_FILE_EXECUTABLE_IMAGE: DONT_RESOLVE_DLL_REFERENCES, a load
        // without imports or DllMain, is not supported.
        if characteristics & 2 != 0 {
            return status(NtStatus::NOT_SUPPORTED);
        }
        let Ok(name) = String::from_utf16(name) else { return status(NtStatus::DLL_NOT_FOUND) };
        let req = match modules::parse_request(&name) {
            Ok(r) => r,
            Err(e) => return status(modules::status_of(&RunError::Load(e))),
        };
        let search = search_flags.map_or(Search::DEFAULT, Search::from_flags);
        let loaded = match self.with_modules(|m, env| m.load_dynamic(env, &req, search)) {
            Ok(l) => l,
            Err(e) => return status(modules::status_of(&e)),
        };
        match self.run_init(loaded.steps, 0) {
            Ok(()) => reply(pointer_reply(Ok(loaded.base), handle_out), &*self.mem),
            Err(InitError::Exit(code)) => GateResult::Exit(code),
            Err(InitError::Failed(_)) => match self.unload(loaded.base) {
                Ok(()) => status(NtStatus::DLL_INIT_FAILED),
                Err(r) => r,
            },
            Err(InitError::Host(e)) => {
                self.log(&e.to_string());
                status(NtStatus::INTERNAL_ERROR)
            }
        }
    }

    /// Drop a reference and unload what that frees, after its detach calls.
    /// `Err` carries the gate result if the guest exited or the call
    /// failed.
    fn unload(&self, base: u64) -> Result<(), GateResult> {
        let (steps, names) = lock(&self.modules).release(base).map_err(status)?;
        let r = self.run_detach(steps, 0);
        self.with_modules(|m, env| m.finish_unload(env, &names));
        match r {
            Ok(()) | Err(InitError::Failed(_)) => Ok(()),
            Err(InitError::Exit(code)) => Err(GateResult::Exit(code)),
            Err(InitError::Host(e)) => {
                self.log(&e.to_string());
                Err(status(NtStatus::INTERNAL_ERROR))
            }
        }
    }

    fn unload_dll(&self, base: u64) -> GateResult {
        match self.unload(base) {
            Ok(()) => status(NtStatus::SUCCESS),
            Err(r) => r,
        }
    }

    /// `LdrGetProcedureAddress`, initializing a forwarder's target it had
    /// to load.
    fn procedure(
        &self,
        module: u64,
        name: Option<Vec<u8>>,
        ordinal: u32,
        address_out: guest_mem::GuestPtr<u64>,
    ) -> GateResult {
        let symbol = match name {
            Some(n) => String::from_utf8(n).map(Symbol::Name).map_err(|_| NtStatus::PROCEDURE_NOT_FOUND),
            None => u16::try_from(ordinal).map(Symbol::Ordinal).map_err(|_| NtStatus::ORDINAL_NOT_FOUND),
        };
        let r = symbol.and_then(|s| self.with_modules(|m, env| m.procedure(env, module, &s)));
        let (addr, steps) = match r {
            Ok(v) => v,
            Err(s) => return status(s),
        };
        match self.run_init(steps, 0) {
            Ok(()) => reply(pointer_reply(Ok(addr), address_out), &*self.mem),
            Err(InitError::Exit(code)) => GateResult::Exit(code),
            Err(InitError::Failed(_)) => status(NtStatus::DLL_INIT_FAILED),
            Err(InitError::Host(e)) => {
                self.log(&e.to_string());
                status(NtStatus::INTERNAL_ERROR)
            }
        }
    }
}

fn pointer_reply(r: Result<u64, NtStatus>, out: guest_mem::GuestPtr<u64>) -> NtReply {
    match r {
        Ok(v) => NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::u64(out, v)] },
        Err(s) => NtReply::Status(s),
    }
}

#[cfg(test)]
mod tests;
