//! Registered Win64 callbacks (D232). Native callbacks enqueue owned work;
//! only the attached Windows owner thread can invoke this context.
use crate::{
    RunError, Runtime,
    dispatch::lock,
    threads::{self, Current},
    vm::Host,
};
use nt_types::NtStatus;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use sys::entry::{GuestReturn, Win64CallFrame};
static NEXT: AtomicU64 = AtomicU64::new(1);

pub struct CallbackContext {
    id: u64,
    entry: u64,
    module: u64,
    owner: Arc<Current>,
    attached: AtomicBool,
}
impl std::fmt::Debug for CallbackContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallbackContext")
            .field("id", &self.id)
            .field("module", &self.module)
            .field("tid", &self.owner.ctx.tid)
            .finish()
    }
}
impl CallbackContext {
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn detach(&self) {
        self.attached.store(false, Ordering::Release);
    }
    pub fn invoke(&self, frame: &Win64CallFrame) -> Result<GuestReturn, RunError> {
        let same = threads::current().is_some_and(|c| Arc::ptr_eq(&c, &self.owner));
        if !same
            || !self.attached.load(Ordering::Acquire)
            || !self.owner.info.callbacks_attached.load(Ordering::Acquire)
        {
            return Err(RunError::Status {
                what: "callback context is detached or belongs to another thread".into(),
                status: NtStatus::INVALID_PARAMETER,
            });
        }
        self.owner.caller.call(self.entry, frame)
    }
}
impl Drop for CallbackContext {
    fn drop(&mut self) {
        self.detach();
    }
}

impl<H: Host> Runtime<H> {
    pub fn register_callback(&self, module: u64, entry: u64) -> Result<CallbackContext, NtStatus> {
        let owner = threads::current().ok_or(NtStatus::INVALID_PARAMETER)?;
        if !owner.info.callbacks_attached.load(Ordering::Acquire) {
            return Err(NtStatus::PROCESS_IS_TERMINATING);
        }
        // Serialize with an unload plan through its final unmap (D232).
        let _loader = self.loader.guard(owner.ctx.tid);
        let mut modules = lock(&self.modules);
        if !modules
            .loaded()
            .iter()
            .any(|m| m.base == module && entry >= m.base && entry - m.base < m.size && !m.synthetic)
        {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        modules.add_ref(1, module)?;
        let id = NEXT
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
        Ok(CallbackContext { id, entry, module, owner, attached: AtomicBool::new(true) })
    }

    /// A context for `entry` on the calling thread when its image is
    /// already pinned, as a queued user APC's is (D245): a pinned image
    /// never unloads, so no loader lock is taken. Otherwise the D232
    /// registration, which pins it.
    pub(crate) fn pinned_callback(&self, entry: u64) -> Result<CallbackContext, NtStatus> {
        let owner = threads::current().ok_or(NtStatus::INVALID_PARAMETER)?;
        if !owner.info.callbacks_attached.load(Ordering::Acquire) {
            return Err(NtStatus::PROCESS_IS_TERMINATING);
        }
        let (module, pinned) = lock(&self.modules)
            .loaded()
            .iter()
            .find(|m| !m.synthetic && entry >= m.base && entry - m.base < m.size)
            .map(|m| (m.base, m.pinned))
            .ok_or(NtStatus::INVALID_PARAMETER)?;
        if !pinned {
            return self.register_callback(module, entry);
        }
        let id = NEXT
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
        Ok(CallbackContext { id, entry, module, owner, attached: AtomicBool::new(true) })
    }

    pub(crate) fn callback_request(&self, request: nt_abi::platform::Callback) -> sys::gate::GateResult {
        use sys::gate::GateResult;
        if let Err(s) = self.mem.write(request.output.addr(), &[0; 8]) {
            return crate::dispatch::status(s.into());
        }
        let mut frame = match Win64CallFrame::new(&request.arguments) {
            Ok(f) => f,
            Err(_) => return crate::dispatch::status(NtStatus::INVALID_PARAMETER),
        };
        for (i, bits) in request.arguments.iter().enumerate() {
            if request.float_mask & (1 << i) != 0 {
                frame = match frame.with_float(i, *bits) {
                    Ok(f) => f,
                    Err(_) => return crate::dispatch::status(NtStatus::INVALID_PARAMETER),
                };
            }
        }
        let callback = match self.register_callback(request.module, request.entry) {
            Ok(c) => c,
            Err(s) => return crate::dispatch::status(s),
        };
        match callback.invoke(&frame) {
            Ok(GuestReturn::Returned(value)) => crate::dispatch::reply(
                nt_abi::NtReply::Out {
                    status: NtStatus::SUCCESS,
                    outputs: vec![nt_abi::Output::u64(request.output, value)],
                },
                &*self.mem,
            ),
            Ok(GuestReturn::Exited(code)) => GateResult::Exit(code),
            Ok(GuestReturn::ThreadExited(code)) => GateResult::ExitThread(code),
            Err(e) => {
                self.log(&format!("callback {}: {e}", callback.id()));
                crate::dispatch::status(NtStatus::INTERNAL_ERROR)
            }
        }
    }
}
