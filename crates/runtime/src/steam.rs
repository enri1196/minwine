//! `MinwineSteam` (D787): steamclient64.dll's one call, served by the
//! `steam` crate's engine over the user's Linux client library
//! (`sys::steam`) and the guest's memory.
//!
//! The engine is the process's: one per guest process, shared by its
//! threads. A call runs on the calling thread's host gate stack (8 MiB,
//! D761), so a client call that waits on its IPC blocks that thread only.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::OnceLock;

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::NtStatus;
use nt_types::steam::BLOCK_SLOTS;
use steam::{CallError, Engine, Fault, HookCall, Host, Memory, Out, RawCallback};

/// The loaded client library, for the process's life.
static CLIENT: OnceLock<sys::steam::Client> = OnceLock::new();

/// The library the user's Steam provides: the first candidate that exists,
/// with its links resolved (`~/.steam/sdk64` is a link into the Steam
/// root).
fn library() -> Result<PathBuf, String> {
    let compat = std::env::var_os("STEAM_COMPAT_CLIENT_INSTALL_PATH").map(PathBuf::from);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let candidates = steam::library_candidates(compat.as_deref(), home.as_deref());
    candidates
        .iter()
        .find_map(|p| p.canonicalize().ok().filter(|p| p.is_file()))
        .ok_or_else(|| format!("no steamclient.so at {candidates:?}"))
}

struct SysHost;

impl SysHost {
    fn client(&self) -> &'static sys::steam::Client {
        CLIENT.get().expect("the engine calls the client only once it is loaded")
    }
}

impl Host for SysHost {
    fn open(&self, app_id: Option<u32>) -> Result<(), String> {
        let path = library()?;
        let c = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        let client = sys::steam::Client::open(&c, app_id).map_err(|e| format!("{}: {e:?}", path.display()))?;
        let _ = CLIENT.set(client);
        Ok(())
    }

    fn create_interface(&self, version: &CString) -> u64 {
        self.client().create_interface(version)
    }

    fn is_known_interface(&self, version: &CString) -> bool {
        self.client().is_known_interface(version)
    }

    fn release_thread_local_memory(&self, thread_exit: bool) {
        self.client().release_thread_local_memory(thread_exit);
    }

    fn notify_missing_interface(&self, pipe: i32, version: &CString) {
        self.client().notify_missing_interface(pipe, version);
    }

    fn call(&self, name: &'static str, object: u64, linux_slot: u16, args: &[u64]) -> u64 {
        sys::steam::running(name, || sys::steam::call_method(object, linux_slot, args))
            .expect("the generated table bounds every argument count")
    }

    fn call_wide(&self, name: &'static str, object: u64, linux_slot: u16, args: &[u64]) -> u128 {
        sys::steam::running(name, || sys::steam::call_method_wide(object, linux_slot, args))
            .expect("the generated table bounds every argument count")
    }

    fn call_sret(&self, name: &'static str, object: u64, linux_slot: u16, out: &mut [u8], args: &[u64]) {
        sys::steam::running(name, || sys::steam::call_method_sret(object, linux_slot, out, args))
            .expect("the generated table bounds every argument count")
    }

    fn callback_registered_fn(&self) -> u64 {
        sys::steam::callback_registered_fn()
    }

    fn get_callback(&self, pipe: i32) -> Option<RawCallback> {
        let r = sys::steam::running("Steam_BGetCallback", || self.client().get_callback(pipe))?;
        Some(RawCallback { user: r.user, id: r.id, param: r.param, size: r.size })
    }

    fn payload(&self, param: u64, size: i32) -> Vec<u8> {
        sys::steam::payload(param, size)
    }

    fn free_last_callback(&self, pipe: i32) -> bool {
        sys::steam::running("Steam_FreeLastCallback", || self.client().free_last_callback(pipe))
    }

    fn get_api_call_result(&self, pipe: i32, call: u64, out: Out<'_>, expected: i32, failed: u64) -> bool {
        let (buffer, size) = match out {
            Out::Guest { addr, size } => (addr, size),
            Out::Host(buf) => (buf.as_mut_ptr() as u64, i32::try_from(buf.len()).unwrap_or(i32::MAX)),
        };
        sys::steam::running("Steam_GetAPICallResult", || {
            self.client().get_api_call_result(pipe, call, buffer, size, expected, failed)
        })
    }

    fn warning_hook_fn(&self, k: usize) -> Option<u64> {
        sys::steam::warning_hook_fn(k)
    }

    fn next_hook_call(&self) -> (Option<HookCall>, u64) {
        let (call, dropped) = sys::steam::next_hook_call();
        (call.map(|c| HookCall { hook: c.hook, severity: c.severity, text: c.text }), dropped)
    }

    fn restore_environment(&self) -> Vec<String> {
        sys::hostenv::restore()
    }
}

/// The guest's memory, for the engine.
struct Guest<'a>(&'a dyn GuestMemory);

impl Memory for Guest<'_> {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), Fault> {
        self.0.read(addr, buf).map_err(|_| Fault)
    }

    fn write(&self, addr: u64, buf: &[u8]) -> Result<(), Fault> {
        self.0.write(addr, buf).map_err(|_| Fault)
    }
}

fn engine() -> &'static Engine {
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    ENGINE.get_or_init(Engine::new)
}

/// The status of a call that did not run (D787 §4, `docs/abi.md`).
fn status_of(e: &CallError) -> NtStatus {
    match e {
        CallError::Fault => NtStatus::ACCESS_VIOLATION,
        CallError::NotLoaded => NtStatus::DLL_NOT_FOUND,
        CallError::UnknownObject => NtStatus::INVALID_HANDLE,
        CallError::NotBridged => NtStatus::NOT_IMPLEMENTED,
    }
}

/// One call: the result slot written and `STATUS_SUCCESS`, or the status
/// of why it did not run (the slot unwritten).
pub(crate) fn call(
    log: &dyn Fn(&str),
    mem: &dyn GuestMemory,
    op: u64,
    block: &[u64; BLOCK_SLOTS],
    result: GuestPtr<u64>,
) -> NtStatus {
    match engine().call(&SysHost, &Guest(mem), log, op, block) {
        Ok(v) => match mem.write_u64(result.addr(), v) {
            Ok(()) => NtStatus::SUCCESS,
            Err(_) => NtStatus::ACCESS_VIOLATION,
        },
        Err(e) => status_of(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_have_distinct_statuses() {
        let all = [CallError::Fault, CallError::NotLoaded, CallError::UnknownObject, CallError::NotBridged];
        let mut s: Vec<u32> = all.iter().map(|e| status_of(e).to_raw()).collect();
        s.sort();
        s.dedup();
        assert_eq!(s.len(), 4);
        assert_eq!(status_of(&CallError::NotLoaded), NtStatus::DLL_NOT_FOUND);
    }
}
