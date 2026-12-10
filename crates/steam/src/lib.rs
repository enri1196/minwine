//! The Steam client bridge's host rules (M11, D787).
//!
//! - [`Engine`]: one per guest process. It serves `MinwineSteam`: loads the
//!   user's client library once with the guest's app ID, keeps the client
//!   objects the guest holds (by number, never by address), and runs each
//!   method call through the generated table (`nt_types::steam`): a
//!   forwarded call, a refused one, the callback check, an interface
//!   wrapped by its version.
//! - [`discover`]: the host's running Steam client (`~/.steam/steam.pid`,
//!   checked against the Steam root), for the process object the registry
//!   value `ActiveProcess\pid` names (D787 §3).
//! - [`library_candidates`]: where the client library is looked for.
//!
//! The library and the calls are behind [`Host`] (`sys::steam` in the
//! runtime), guest memory behind [`Memory`], so the rules are tested here
//! with fakes.

use std::collections::BTreeSet;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use nt_types::steam::{self, BLOCK_SLOTS, Conv, MAX_VERSION, Method, Ret, object, op};

/// The client library, as the engine uses it.
pub trait Host {
    /// Load the library with `app_id` in the host environment.
    fn open(&self, app_id: Option<u32>) -> Result<(), String>;
    fn create_interface(&self, version: &CString) -> u64;
    fn is_known_interface(&self, version: &CString) -> bool;
    fn release_thread_local_memory(&self, thread_exit: bool);
    fn notify_missing_interface(&self, pipe: i32, version: &CString);
    /// Call the Linux method at `linux_slot` of `object`; `name` is for
    /// the fault handler.
    fn call(&self, name: &'static str, object: u64, linux_slot: u16, args: &[u64]) -> u64;
    /// The host function answering "registered" (D787 §6).
    fn callback_registered_fn(&self) -> u64;
}

/// A guest address the engine could not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault;

/// Guest memory, as the engine reads it.
pub trait Memory {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), Fault>;
}

/// Why a call did not run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallError {
    /// A string the engine reads is unreadable or unterminated.
    Fault,
    /// The client library is not loaded (no INIT yet, or it failed).
    NotLoaded,
    /// An object the engine never returned, or of another interface.
    UnknownObject,
    /// A slot the table does not convert (the guest thunk never asks).
    NotBridged,
}

/// The most client objects a process holds; the client hands out one per
/// interface version and user, so this is never reached by a game.
const MAX_OBJECTS: usize = 4096;

#[derive(Debug, Default)]
struct State {
    /// `Some(Ok)` once loaded, `Some(Err)` once loading failed.
    loaded: Option<Result<Option<u32>, String>>,
    /// Client objects by number: address and interface.
    objects: Vec<(u64, u16)>,
    /// What was reported already (once per process).
    reported: BTreeSet<String>,
}

/// The process's bridge state.
#[derive(Debug, Default)]
pub struct Engine {
    state: Mutex<State>,
}

/// The number of the leading `u64`s of a block a call reads.
fn arg_slice<'a>(block: &'a [u64; BLOCK_SLOTS], m: &Method) -> &'a [u64] {
    &block[2..2 + m.args.len()]
}

/// A guest string of at most [`MAX_VERSION`] bytes, read a byte at a time
/// so a string that ends just before an unmapped page reads.
fn read_cstr(mem: &dyn Memory, addr: u64) -> Result<CString, CallError> {
    if addr == 0 {
        return Err(CallError::Fault);
    }
    let mut out = Vec::new();
    for i in 0..MAX_VERSION as u64 {
        let mut b = [0u8];
        mem.read(addr.checked_add(i).ok_or(CallError::Fault)?, &mut b).map_err(|_| CallError::Fault)?;
        if b[0] == 0 {
            return CString::new(out).map_err(|_| CallError::Fault);
        }
        out.push(b[0]);
    }
    Err(CallError::Fault)
}

/// The value a method's `rax` gives, by its return kind.
fn masked(ret: Ret, rax: u64) -> u64 {
    match ret {
        Ret::Void => 0,
        Ret::Bool => u64::from(rax & 0xff != 0),
        Ret::I32 | Ret::U32 => u64::from(rax as u32),
        Ret::U64 | Ret::SretU64 | Ret::Interface(_) => rax,
    }
}

impl Engine {
    pub fn new() -> Engine {
        Engine::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Log `line` once per process.
    fn once(&self, log: &dyn Fn(&str), line: String) {
        if self.lock().reported.insert(line.clone()) {
            log(&line);
        }
    }

    fn loaded(&self) -> Result<(), CallError> {
        match self.lock().loaded {
            Some(Ok(_)) => Ok(()),
            _ => Err(CallError::NotLoaded),
        }
    }

    /// The number of the client object `address` of `interface`, kept
    /// once; `None` when the process holds too many.
    fn keep(&self, address: u64, interface: u16) -> Option<u32> {
        let mut st = self.lock();
        if let Some(n) = st.objects.iter().position(|&o| o == (address, interface)) {
            return Some(n as u32);
        }
        if st.objects.len() >= MAX_OBJECTS {
            return None;
        }
        st.objects.push((address, interface));
        Some(st.objects.len() as u32 - 1)
    }

    /// The object `encoded` names: its address and interface.
    fn object(&self, encoded: u64) -> Result<(u64, u16), CallError> {
        let (interface, number) = object::decode(encoded).ok_or(CallError::UnknownObject)?;
        let st = self.lock();
        match st.objects.get(number as usize) {
            Some(&(address, i)) if i == interface => Ok((address, i)),
            _ => Err(CallError::UnknownObject),
        }
    }

    /// An interface pointer the client returned for `version` (index
    /// `interface`), as the guest's object; 0 for NULL.
    fn wrap(&self, log: &dyn Fn(&str), address: u64, interface: u16) -> u64 {
        if address == 0 {
            return 0;
        }
        match self.keep(address, interface) {
            Some(n) => object::encode(interface, n),
            None => {
                self.once(log, format!("steam: more than {MAX_OBJECTS} client objects; no more are bridged"));
                0
            }
        }
    }

    /// The interface index of `version`, or a "not bridged" line and
    /// `None`.
    fn bridged(&self, log: &dyn Fn(&str), version: &CString) -> Option<u16> {
        let i = steam::interface_index(version.as_bytes());
        if i.is_none() {
            self.once(
                log,
                format!("steam: interface {} is not bridged yet (D787); the game gets NULL", version.to_string_lossy()),
            );
        }
        i
    }

    /// One `MinwineSteam` call: its result, or why it did not run.
    pub fn call(
        &self,
        host: &dyn Host,
        mem: &dyn Memory,
        log: &dyn Fn(&str),
        operation: u64,
        block: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        match operation {
            op::INIT => self.init(host, log, (block[0] != 0).then_some(block[1] as u32)),
            op::CREATE_INTERFACE => {
                let version = read_cstr(mem, block[0])?;
                self.loaded()?;
                let Some(i) = self.bridged(log, &version) else { return Ok(0) };
                Ok(self.wrap(log, host.create_interface(&version), i))
            }
            op::METHOD => self.method(host, mem, log, block),
            op::RELEASE_THREAD_LOCAL_MEMORY => {
                if self.loaded().is_ok() {
                    host.release_thread_local_memory(block[0] & 0xff != 0);
                }
                Ok(0)
            }
            op::IS_KNOWN_INTERFACE => {
                let version = read_cstr(mem, block[0])?;
                self.loaded()?;
                Ok(u64::from(host.is_known_interface(&version)))
            }
            op::NOTIFY_MISSING_INTERFACE => {
                let version = read_cstr(mem, block[1])?;
                self.loaded()?;
                host.notify_missing_interface(block[0] as i32, &version);
                Ok(0)
            }
            _ => Err(CallError::NotBridged),
        }
    }

    /// INIT: load the library once, with the first call's app ID. A later
    /// call with another ID is logged: the library read the first.
    fn init(&self, host: &dyn Host, log: &dyn Fn(&str), app_id: Option<u32>) -> Result<u64, CallError> {
        let mut st = self.lock();
        match &st.loaded {
            Some(Ok(first)) => {
                let first = *first;
                drop(st);
                if first != app_id {
                    self.once(
                        log,
                        format!("steam: the client was loaded with app ID {first:?}; {app_id:?} is ignored"),
                    );
                }
                Ok(1)
            }
            Some(Err(_)) => Err(CallError::NotLoaded),
            None => {
                let r = host.open(app_id);
                if let Err(e) = &r {
                    log(&format!("steam: the host Steam client library could not be loaded: {e}"));
                }
                let ok = r.is_ok();
                st.loaded = Some(r.map(|()| app_id));
                if ok { Ok(1) } else { Err(CallError::NotLoaded) }
            }
        }
    }

    fn method(
        &self,
        host: &dyn Host,
        mem: &dyn Memory,
        log: &dyn Fn(&str),
        block: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let (address, interface) = self.object(block[0])?;
        let slot = u16::try_from(block[1]).map_err(|_| CallError::NotBridged)?;
        let m = steam::method(interface, slot).ok_or(CallError::NotBridged)?;
        let version = steam::interface(interface).map_or("?", |i| i.version);
        let args = arg_slice(block, m);
        match m.conv {
            Conv::Unbridged => Err(CallError::NotBridged),
            Conv::Refuse => {
                self.once(log, format!("steam: {version}::{} is not forwarded (D787); it did nothing", m.name));
                Ok(0)
            }
            Conv::CallbackCheck => {
                host.call(m.name, address, m.linux, &[host.callback_registered_fn()]);
                Ok(0)
            }
            Conv::Forward => {
                if let Ret::Interface(n) = m.ret {
                    let wanted = read_cstr(mem, args[usize::from(n)])?;
                    let Some(i) = self.bridged(log, &wanted) else { return Ok(0) };
                    let address = host.call(m.name, address, m.linux, args);
                    return Ok(self.wrap(log, address, i));
                }
                Ok(masked(m.ret, host.call(m.name, address, m.linux, args)))
            }
        }
    }
}

/// The host's running Steam client: its host pid, when
/// `<home>/.steam/steam.pid` names a live process whose executable is
/// inside the Steam root `<home>/.steam/root`.
pub fn discover(home: &Path) -> Option<i32> {
    let text = std::fs::read_to_string(home.join(".steam/steam.pid")).ok()?;
    let pid = parse_pid(&text)?;
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    let root = home.join(".steam/root").canonicalize().ok()?;
    exe.starts_with(&root).then_some(pid)
}

/// A pid file's number: decimal, positive, blanks around it allowed.
pub fn parse_pid(text: &str) -> Option<i32> {
    text.trim().parse::<i32>().ok().filter(|&p| p > 0)
}

/// Where the client library is looked for, in order:
/// `$STEAM_COMPAT_CLIENT_INSTALL_PATH/linux64/steamclient.so` (what Steam
/// gives a compatibility tool), then `<home>/.steam/sdk64/steamclient.so`
/// (the link the Steam client keeps for 64-bit games).
pub fn library_candidates(compat_install: Option<&Path>, home: Option<&Path>) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(c) = compat_install.filter(|c| c.is_absolute()) {
        v.push(c.join("linux64/steamclient.so"));
    }
    if let Some(h) = home.filter(|h| h.is_absolute()) {
        v.push(h.join(".steam/sdk64/steamclient.so"));
    }
    v
}

#[cfg(test)]
mod tests;
