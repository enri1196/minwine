//! [`Host`] over the user's Linux client library (`steam_sys`), moved here
//! from the runtime by D837.
//!
//! The library is the process's: loaded once by the first INIT, kept for
//! the process's life.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::OnceLock;

use steam_abi::{Ret, Returns, SysvArgs};

use crate::{Dropped, Host, Out, QueuedCall, RawCallback, ResultFrom, masked};

/// The loaded client library, for the process's life.
static CLIENT: OnceLock<steam_sys::Client> = OnceLock::new();

/// The library the user's Steam provides: the first candidate that exists,
/// with its links resolved (`~/.steam/sdk64` is a link into the Steam
/// root).
fn library() -> Result<PathBuf, String> {
    let compat = std::env::var_os("STEAM_COMPAT_CLIENT_INSTALL_PATH").map(PathBuf::from);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let candidates = crate::library_candidates(compat.as_deref(), home.as_deref());
    candidates
        .iter()
        .find_map(|p| p.canonicalize().ok().filter(|p| p.is_file()))
        .ok_or_else(|| format!("no steamclient.so at {candidates:?}"))
}

/// The host: the user's client library through `steam_sys`.
#[derive(Debug, Default)]
pub struct SysHost;

impl SysHost {
    fn client(&self) -> &'static steam_sys::Client {
        CLIENT.get().expect("the engine calls the client only once it is loaded")
    }
}

impl Host for SysHost {
    fn open(&self, app_id: Option<u32>) -> Result<(), String> {
        let path = library()?;
        let c = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        let client = steam_sys::Client::open(&c, app_id).map_err(|e| format!("{}: {e:?}", path.display()))?;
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
        steam_sys::running(name, || steam_sys::call_method(object, linux_slot, args))
            .expect("the generated table bounds every argument count")
    }

    fn call_wide(&self, name: &'static str, object: u64, linux_slot: u16, args: &[u64]) -> u128 {
        steam_sys::running(name, || steam_sys::call_method_wide(object, linux_slot, args))
            .expect("the generated table bounds every argument count")
    }

    fn call_sret(&self, name: &'static str, object: u64, linux_slot: u16, out: &mut [u8], args: &[u64]) {
        steam_sys::running(name, || steam_sys::call_method_sret(object, linux_slot, out, args))
            .expect("the generated table bounds every argument count")
    }

    fn call_by_class(
        &self,
        name: &'static str,
        object: u64,
        linux_slot: u16,
        args: SysvArgs<'_>,
        returns: Returns<'_>,
    ) -> u128 {
        steam_sys::running(name, || steam_sys::call_method_by_class(object, linux_slot, args, returns))
            .expect("the generated table bounds every argument count")
    }

    fn callback_registered_fn(&self) -> u64 {
        steam_sys::callback_registered_fn()
    }

    fn set_handled(&self, bits: u64) {
        steam_sys::set_handled(bits);
    }

    fn get_callback(&self, pipe: i32) -> Option<RawCallback> {
        let r = steam_sys::running("Steam_BGetCallback", || self.client().get_callback(pipe))?;
        Some(RawCallback { user: r.user, id: r.id, param: r.param, size: r.size })
    }

    fn payload(&self, param: u64, size: i32) -> Vec<u8> {
        steam_sys::payload(param, size)
    }

    fn string(&self, text: u64, max: usize) -> Vec<u8> {
        steam_sys::c_string(text, max)
    }

    fn read_client(&self, from: u64, to: &mut [u8]) -> bool {
        steam_sys::read_memory(from, to)
    }

    fn write_client(&self, to: u64, from: &[u8]) -> bool {
        steam_sys::write_memory(to, from)
    }

    fn free_last_callback(&self, pipe: i32) -> bool {
        steam_sys::running("Steam_FreeLastCallback", || self.client().free_last_callback(pipe))
    }

    fn get_api_call_result(&self, from: ResultFrom, call: u64, out: Out<'_>, expected: i32, failed: u64) -> bool {
        let (buffer, size) = match out {
            Out::Guest { addr, size } => (addr, size),
            Out::Host(buf) => (buf.as_mut_ptr() as u64, i32::try_from(buf.len()).unwrap_or(i32::MAX)),
        };
        match from {
            ResultFrom::Export { pipe } => steam_sys::running("Steam_GetAPICallResult", || {
                self.client().get_api_call_result(pipe, call, buffer, size, expected, failed)
            }),
            ResultFrom::Method { name, object, linux_slot } => {
                let args = [call, buffer, u64::from(size as u32), u64::from(expected as u32), failed];
                masked(Ret::Bool, self.call(name, object, linux_slot, &args)) != 0
            }
        }
    }

    fn warning_hook_fn(&self, k: usize) -> Option<u64> {
        steam_sys::warning_hook_fn(k)
    }

    fn action_event_fn(&self) -> u64 {
        steam_sys::action_event_fn()
    }

    fn net_debug_fn(&self) -> u64 {
        steam_sys::net_debug_fn()
    }

    fn net_callback_fn(&self, n: usize, size: u16) -> Option<u64> {
        steam_sys::net_callback_fn(n, size)
    }

    fn message_function(&self, function: u64, message: u64) {
        steam_sys::running("SteamNetworkingMessage_t", || steam_sys::message_function(function, message));
    }

    fn message_buffer(&self, size: usize) -> Option<(u64, u64)> {
        steam_sys::message_buffer(size)
    }

    fn next_call(&self, kinds: u64) -> (Option<QueuedCall>, Dropped) {
        steam_sys::next_call(kinds)
    }

    fn restore_environment(&self) -> Vec<String> {
        sys::hostenv::restore()
    }

    fn client_running(&self) -> bool {
        std::env::var_os("HOME").is_some_and(|home| crate::discover(&PathBuf::from(home)).is_some())
    }

    fn new_responder(&self, kind: steam_abi::Responder, guest: u64) -> Option<(u64, u64)> {
        steam_sys::new_responder(kind, guest)
    }

    fn release_responder(&self, id: u64) {
        steam_sys::release_responder(id);
    }
}
