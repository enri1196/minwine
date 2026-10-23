//! The dispatcher behind the gate (plan §4.2).
//!
//! `sys::gate` calls [`Runtime::dispatch`] on the host gate stack with the
//! guest address of a `RawCall`. The record is copied out of guest memory
//! once, then routed by the syscall table: `Local` calls run here, `Broker`
//! calls go through the gateway, and unknown numbers return
//! `STATUS_NOT_IMPLEMENTED`.

use std::sync::{Arc, Mutex, MutexGuard};

use gateway::{CallCtx, Completion, InProcessGateway, NtGateway};
use guest_mem::GuestMemory;
use loader::module_key;
use nt_abi::local::LocalRequest;
use nt_abi::{NtReply, Output};
use nt_types::file::access;
use nt_types::{Class, Handle, NtStatus, RawCall, Sysno};
use pe::{Image, Symbol};
use sys::gate::GateResult;

use crate::client::{Client, SCRATCH_SIZE};
use crate::modules::{self, ModuleEnv, Modules, SYSTEM32};
use crate::vm::{Host, MemType, Protect, Vm};
use crate::{RunError, local};

/// The guest process's runtime state: what the dispatcher needs.
pub struct Runtime<H> {
    vm: Arc<Mutex<Vm<H>>>,
    gw: Arc<InProcessGateway>,
    mem: Arc<dyn GuestMemory>,
    /// The identity of the calling thread, from the channel (the host
    /// thread itself in phase 1), never from guest data.
    ctx: CallCtx,
    modules: Mutex<Modules>,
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
    fn read_system32(&mut self, name: &str) -> Result<Vec<u8>, NtStatus> {
        self.rt.read_file(&format!("{SYSTEM32}{name}"))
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

impl<H: Host> Runtime<H> {
    pub fn new(vm: Arc<Mutex<Vm<H>>>, gw: Arc<InProcessGateway>, mem: Arc<dyn GuestMemory>, ctx: CallCtx) -> Self {
        Runtime { vm, gw, mem, ctx, modules: Mutex::new(Modules::new()) }
    }

    fn lock_vm(&self) -> MutexGuard<'_, Vm<H>> {
        lock(&self.vm)
    }

    /// Run `f` on the VA manager.
    pub fn with_vm<R>(&self, f: impl FnOnce(&mut Vm<H>) -> R) -> R {
        f(&mut self.lock_vm())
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
        let client = Client { gw: &*self.gw, mem: &*self.mem, ctx: self.ctx, scratch };
        let r = f(&client);
        let _ = self.with_vm(|vm| vm.release(scratch));
        r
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
        let mut m = lock(&self.modules);
        let mut env = Env { rt: self };
        m.load_dll(&mut env, "ntdll.dll", "")?;
        m.load_exe(&mut env, file_name, bytes)
    }

    /// ntdll's base and entry point.
    pub fn ntdll_entry(&self) -> Option<(u64, u64)> {
        let m = lock(&self.modules);
        let ntdll = m.get("ntdll.dll")?;
        Some((ntdll.base, ntdll.entry?))
    }

    /// Handle the call whose `RawCall` is at guest address `call`.
    pub fn dispatch(&self, call: u64) -> GateResult {
        let mut raw = [0u8; RawCall::SIZE];
        if self.mem.read(call, &mut raw).is_err() {
            return GateResult::Return(NtStatus::ACCESS_VIOLATION.to_raw());
        }
        // Copied once; nothing below reads the guest's record again.
        let call = RawCall::from_bytes(&raw);
        let Some(nr) = Sysno::from_raw(call.nr) else {
            return GateResult::Return(NtStatus::NOT_IMPLEMENTED.to_raw());
        };
        match nr.desc().class {
            Class::Broker => match self.gw.call(self.ctx, &call) {
                Completion::Return(s) => GateResult::Return(s.to_raw()),
                Completion::ExitProcess(code) => GateResult::Exit(code),
            },
            Class::Local => GateResult::Return(self.local(&call).to_raw()),
        }
    }

    fn local(&self, call: &RawCall) -> NtStatus {
        let req = match nt_abi::local::decode(call, &*self.mem) {
            Ok(r) => r,
            Err(s) => return s,
        };
        let reply = match req {
            LocalRequest::LoadDll { name, handle_out } => pointer_reply(self.load_dll(&name), handle_out),
            LocalRequest::GetDllHandle { name, handle_out } => {
                let name = String::from_utf16(&name).map_err(|_| NtStatus::DLL_NOT_FOUND);
                pointer_reply(name.and_then(|n| lock(&self.modules).dll_handle(&n)), handle_out)
            }
            LocalRequest::GetProcedureAddress { module, name, ordinal, address_out } => {
                let symbol = match name {
                    Some(n) => String::from_utf8(n).map(Symbol::Name).map_err(|_| NtStatus::PROCEDURE_NOT_FOUND),
                    None => u16::try_from(ordinal).map(Symbol::Ordinal).map_err(|_| NtStatus::ORDINAL_NOT_FOUND),
                };
                let addr = symbol.and_then(|s| lock(&self.modules).procedure(&mut Env { rt: self }, module, &s));
                pointer_reply(addr, address_out)
            }
            // The VA manager is unlocked again before copy-out, which
            // consults it.
            other => local::handle(&mut self.lock_vm(), other),
        };
        nt_abi::complete(&reply, &*self.mem).status
    }

    /// `LdrLoadDll`: a DLL from `C:\Windows\System32`, with its imports.
    /// `DllMain` is not called until M4 (D46).
    fn load_dll(&self, name: &[u16]) -> Result<u64, NtStatus> {
        let name = String::from_utf16(name).map_err(|_| NtStatus::DLL_NOT_FOUND)?;
        let file = modules::system32_name(&name).map_err(|e| modules::status_of(&RunError::Load(e)))?;
        let mut m = lock(&self.modules);
        m.load_dll(&mut Env { rt: self }, &module_key(&file), "").map_err(|e| modules::status_of(&e))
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
