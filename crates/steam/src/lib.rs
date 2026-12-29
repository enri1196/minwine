//! The Steam client bridge's host rules (M11, D787), and the host extension
//! that serves them (D837).
//!
//! - [`extension`]: the Steam host extension, registered by the CLI under
//!   `--steam` ([`extension::provide`]); the runtime knows only its id.
//! - [`Engine`]: one per guest process. It serves the extension's calls:
//!   loads the user's client library once with the guest's app ID, keeps
//!   the client objects the guest holds (by number, never by address), and
//!   runs each method call through the generated table (`steam_abi`): a
//!   forwarded call, a refused one, the callback check, an interface
//!   wrapped by its version, a warning hook.
//! - Callbacks (D788): the structs of `Steam_BGetCallback`, of
//!   `Steam_GetAPICallResult` and of its twin `ISteamUtils::GetAPICallResult`
//!   (D1041) converted from the Linux layout to the Windows one by
//!   callback id ([`convert`]), and the queue of client-to-guest calls
//!   (the warning hooks, the server browser's answers, D915, Steam Input's
//!   action events, D1044, and the networking functions, D1052) a guest
//!   thread runs, in `pumps`' limits.
//! - `netconfig` (D1052): the functions a game sets as networking config
//!   values or in a connection's options (D1053), swapped for host ones and
//!   back.
//! - `paths` (D1043): file names converted both ways, through the
//!   runtime's `PathMap`.
//! - `structs` (D1045): the structs a method's arguments point to, given to the
//!   client in its own layout and back, by the same field lists as `convert`.
//! - [`discover`]: the host's running Steam client (`~/.steam/steam.pid`,
//!   checked against the Steam root), which the guest `steam.exe` helper
//!   asks about before it names itself the Steam process (D837).
//! - [`library_candidates`]: where the client library is looked for.
//! - [`common_redist`]: where Steam keeps the Steamworks Common
//!   Redistributables, the Visual C++ bundle among them (D859).
//!
//! The library and the calls are behind [`Host`] (`steam_sys` in
//! [`host`]), guest memory behind [`Memory`], so the rules are tested here
//! with fakes.

pub mod common_redist;
pub mod extension;
pub mod host;
mod netconfig;
mod paths;
mod pumps;
mod structs;

use std::collections::BTreeSet;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use nt_types::abi::Plain;
use runtime::extension::PathMap;

use netconfig::NetOptions;
use steam_abi::{
    self as steam, Arg, BLOCK_SLOTS, Callback, CallbackMsg, ClientCall, Conv, Field, Layout, MAX_VERSION, Method,
    Responder, Ret, Returns, Role, SysvArgs, client_call, net_message, object, op,
};
pub use steam_sys::{Callee, Dropped, QueuedCall};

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
    /// The same, for a method returning a struct of 9 to 16 bytes in
    /// `rax:rdx` (D817): both registers, `rax` low.
    fn call_wide(&self, name: &'static str, object: u64, linux_slot: u16, args: &[u64]) -> u128 {
        u128::from(self.call(name, object, linux_slot, args))
    }
    /// The same, for a method returning a struct of more than 16 bytes
    /// through a hidden pointer before `this` (D817): written to `out`.
    fn call_sret(&self, name: &'static str, object: u64, linux_slot: u16, out: &mut [u8], args: &[u64]) {
        let _ = (name, object, linux_slot, args);
        out.fill(0);
    }
    /// The same with the arguments given by register class (D1042), for a
    /// method with floats: what it leaves where `returns` says, 0 for a
    /// struct written to memory.
    fn call_by_class(
        &self,
        name: &'static str,
        object: u64,
        linux_slot: u16,
        args: SysvArgs<'_>,
        returns: Returns<'_>,
    ) -> u128;
    /// The host function answering whether a callback is registered (D787 §6).
    fn callback_registered_fn(&self) -> u64;
    /// What it answers for `steam_abi::ASKED_FOR` from now on (D1057).
    fn set_handled(&self, bits: u64);
    /// `Steam_BGetCallback(pipe)`: the next callback, if any.
    fn get_callback(&self, pipe: i32) -> Option<RawCallback>;
    /// A copy of a callback's bytes ([`RawCallback::param`], `size`).
    fn payload(&self, param: u64, size: i32) -> Vec<u8>;
    /// The bytes of the client's string at `text`, a method's result, without
    /// the NUL: at most `max` (D1043).
    fn string(&self, text: u64, max: usize) -> Vec<u8>;
    /// Copy the client's memory at `from`, which a 32-bit game cannot reach, or
    /// the game's bytes into it (D1180); `false` when it is not there.
    fn read_client(&self, from: u64, to: &mut [u8]) -> bool;
    fn write_client(&self, to: u64, from: &[u8]) -> bool;
    /// `Steam_FreeLastCallback(pipe)`.
    fn free_last_callback(&self, pipe: i32) -> bool;
    /// The result of API call `call` into `out`, asked where `from` says;
    /// `failed` is the guest's `bool *` (or 0).
    fn get_api_call_result(&self, from: ResultFrom, call: u64, out: Out<'_>, expected: i32, failed: u64) -> bool;
    /// Warning-hook function `k` for the client, if there is a `k`th.
    fn warning_hook_fn(&self, k: usize) -> Option<u64>;
    /// The host's action-event callback, for the client (D1044).
    fn action_event_fn(&self) -> u64;
    /// The host's networking debug function, for the client (D1052).
    fn net_debug_fn(&self) -> u64;
    /// Networking callback function `n` for the client, which passes it a
    /// struct of `size` bytes; `None` when there is no `n`th (D1052).
    fn net_callback_fn(&self, n: usize, size: u16) -> Option<u64>;
    /// Call the client's `function` for a networking message (D1053).
    fn message_function(&self, function: u64, message: u64);
    /// A buffer of `size` bytes for a message's data and the host function that
    /// frees it; `None` when there is no memory (D1053).
    fn message_buffer(&self, size: usize) -> Option<(u64, u64)>;
    /// The oldest call the client made for the guest that this thread may
    /// run, of the kinds asked for ([`client_call::of`], 0 for every kind),
    /// and how many were dropped since, by kind (D1044).
    fn next_call(&self, kinds: u64) -> (Option<QueuedCall>, Dropped);
    /// Put back the host environment variables the client changed since it
    /// was loaded; their names (D804).
    fn restore_environment(&self) -> Vec<String> {
        Vec::new()
    }
    /// Whether the user's Linux Steam client runs ([`discover`], D837).
    fn client_running(&self) -> bool {
        false
    }
    /// A host object of `kind` the client calls in place of the guest's
    /// response object `guest` (D915): its number and its address, or
    /// `None` when the host holds too many.
    fn new_responder(&self, kind: Responder, guest: u64) -> Option<(u64, u64)>;
    /// Free response object `id` (unknown or freed: nothing) and drop the
    /// calls queued for it.
    fn release_responder(&self, id: u64);
}

/// The longest text of the client's a 32-bit game gets a copy of (D1180).
const MAX_TEXT: usize = 16 << 20;

/// The client's text at `theirs` for a 32-bit game, with its NUL, at most
/// [`MAX_TEXT`] bytes before it (D1183). In pieces that end with a page: what
/// follows the text may not be there.
fn client_text(host: &dyn Host, theirs: u64) -> Result<Vec<u8>, Fault> {
    const PAGE: usize = 4096;
    let mut text = Vec::new();
    let mut piece = [0u8; PAGE];
    while text.len() < MAX_TEXT {
        let at = theirs.checked_add(text.len() as u64).ok_or(Fault)?;
        let piece = &mut piece[..PAGE - at as usize % PAGE];
        host.read_client(at, piece).then_some(()).ok_or(Fault)?;
        let end = piece.iter().position(|&b| b == 0);
        text.extend_from_slice(&piece[..end.unwrap_or(piece.len())]);
        if end.is_some() {
            break;
        }
    }
    text.truncate(MAX_TEXT);
    text.push(0);
    Ok(text)
}

/// Copy `len` bytes between the client's memory at `theirs` and the game's at
/// `game` (D1180), to the game's for `out`: a bad address on either side is a
/// fault.
fn copy(host: &dyn Host, mem: &dyn Memory, theirs: u64, game: u64, len: u64, out: bool) -> Result<(), Fault> {
    let mut part = vec![0u8; len.min(1 << 16) as usize];
    let mut done = 0;
    while done < len {
        let part = &mut part[..(len - done).min(1 << 16) as usize];
        let (theirs, game) = (theirs.checked_add(done).ok_or(Fault)?, game.checked_add(done).ok_or(Fault)?);
        if out {
            host.read_client(theirs, part).then_some(()).ok_or(Fault)?;
            mem.write(game, part)?;
        } else {
            mem.read(game, part)?;
            host.write_client(theirs, part).then_some(()).ok_or(Fault)?;
        }
        done += part.len() as u64;
    }
    Ok(())
}

/// A callback as the Linux client gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawCallback {
    pub user: i32,
    pub id: i32,
    pub param: u64,
    pub size: i32,
}

/// Which of the client's two entry points gives a call's result (D1041):
/// the one the game called.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultFrom {
    /// The export `Steam_GetAPICallResult`, for a pipe.
    Export { pipe: i32 },
    /// `ISteamUtils::GetAPICallResult`, at `linux_slot` of the client's
    /// `object`; `name` as for [`Host::call`].
    Method { name: &'static str, object: u64, linux_slot: u16 },
}

/// Where a call's result is written.
#[derive(Debug, PartialEq, Eq)]
pub enum Out<'a> {
    /// The guest's buffer, as the guest passed it: the layouts agree.
    Guest { addr: u64, size: i32 },
    /// A host buffer of the Linux size, converted after.
    Host(&'a mut [u8]),
}

/// A guest address the engine could not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault;

/// Guest memory, as the engine reads it.
pub trait Memory {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), Fault>;
    fn write(&self, addr: u64, buf: &[u8]) -> Result<(), Fault>;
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
    /// Client objects by number: address, interface and the pipe it was asked
    /// for on (0 for none). The address of one the game destroyed (D1053), or
    /// whose pipe it released (D1054), is 0, and its number is the next new
    /// object's.
    objects: Vec<(u64, u16, i32)>,
    /// What was reported already (once per process).
    reported: BTreeSet<String>,
    /// The methods reaching other people that were called and reported
    /// (interface, slot), so that a later call builds no line (D1046).
    social: BTreeSet<(u16, u16)>,
    /// The Windows bytes of each pipe's current callback, until
    /// `Steam_FreeLastCallback`: the guest reads them where they are.
    pending: Vec<(i32, Vec<u8>)>,
    /// The guest function of each host hook function, by the
    /// `(interface, slot)` that set it.
    hooks: Vec<(u16, u16, u64)>,
    /// The guest's action-event callback, 0 for none: one for every Steam
    /// Input version and object (D1044).
    action_event: u64,
    /// The guest's networking debug function, 0 for none (D1052).
    net_debug: u64,
    /// The host's networking callback functions given out, by number (D1052).
    net_functions: Vec<netconfig::NetFunction>,
    /// The host response object of each live server-list request and
    /// server query (D915), until `ReleaseRequest` or `CancelServerQuery`.
    requests: Vec<(u64, u64)>,
    queries: Vec<(u32, u64)>,
    /// The client's file names in the guest's form (D1043).
    names: paths::Names,
}

/// The most request and query entries kept (D915): a query whose object
/// ended by itself is never cancelled, so the oldest are forgotten.
const MAX_RESPONDERS: usize = 1024;

/// `HSERVERQUERY_INVALID`: the query a failed `PingServer`, `PlayerDetails`
/// or `ServerRules` returns.
const INVALID_QUERY: u32 = u32::MAX;

/// How long the client makes a result that is shorter than the size a game
/// asks for (D1049): zeros follow the struct, up to here.
const RESULT_GROWS_TO: usize = 1024;

/// The process's bridge state.
#[derive(Debug, Default)]
pub struct Engine {
    state: Mutex<State>,
}

/// An 8-byte aligned run of `n` zero bytes inside `buf` (the client's
/// structs hold 8-byte members): its start.
fn aligned(buf: &mut Vec<u8>, n: usize) -> usize {
    buf.clear();
    buf.resize(n + 7, 0);
    let off = buf.as_ptr().align_offset(8);
    if off > 7 { 0 } else { off }
}

/// Each field of `layout` from `src` to `dst`, whose offsets `at` gives in that
/// order; what lies between the fields stays.
fn copy_fields(layout: &Layout, src: &[u8], dst: &mut [u8], at: fn(&Field) -> (u16, u16)) {
    for f in layout.fields {
        let (from, to) = at(f);
        let (from, to, n) = (usize::from(from), usize::from(to), usize::from(f.size));
        if let (Some(s), Some(d)) = (src.get(from..from + n), dst.get_mut(to..to + n)) {
            d.copy_from_slice(s);
        }
    }
}

/// The Linux bytes of `cb` in the Windows layout. A `CallbackSize` member
/// becomes the Windows size of the callback its `CallbackId` member names,
/// when the table has that one; padding is zero.
pub fn convert(cb: &Callback, linux: &[u8], lookup: &dyn Fn(i32) -> Option<&'static Callback>) -> Vec<u8> {
    let mut out = vec![0u8; usize::from(cb.windows_size)];
    copy_fields(cb, linux, &mut out, |f| (f.linux, f.windows));
    let named = cb.fields.iter().find(|f| f.role == Role::CallbackId).and_then(|f| {
        let l = usize::from(f.linux);
        linux.get(l..l + 4)?.try_into().ok().map(i32::from_le_bytes)
    });
    for f in cb.fields.iter().filter(|f| f.role == Role::CallbackSize) {
        if let Some(target) = named.and_then(lookup) {
            let w = usize::from(f.windows);
            out[w..w + 4].copy_from_slice(&u32::from(target.windows_size).to_le_bytes());
        }
    }
    out
}

/// The longest notice line: `MinwineLog`'s bound, past which the runtime
/// cuts a message (D66, `nt_abi::MAX_LOG_LEN`).
const MAX_NOTICE: usize = 512;

/// The D804 notices for the variables `names`, put back: one line naming
/// them all, split into more only where a line would pass [`MAX_NOTICE`]
/// (D851). A name too long for a line of its own is still given one.
fn env_notices(names: &[String]) -> Vec<String> {
    const HEAD: &str = "steam: the client changed the host environment's ";
    const TAIL: &str = "; put back (D804)";
    let mut lines = Vec::new();
    let mut line = String::new();
    for name in names {
        if !line.is_empty() && HEAD.len() + line.len() + ", ".len() + name.len() + TAIL.len() > MAX_NOTICE {
            lines.push(format!("{HEAD}{line}{TAIL}"));
            line.clear();
        }
        if !line.is_empty() {
            line.push_str(", ");
        }
        line.push_str(name);
    }
    if !line.is_empty() {
        lines.push(format!("{HEAD}{line}{TAIL}"));
    }
    lines
}

/// A call's arguments after `this` for the Linux method ([`linux_args`]).
#[derive(Debug, PartialEq, Eq)]
enum LinuxArgs {
    /// Integers only: the registers, then the stack words, the registers
    /// padded to five when the stack is used.
    Ints(Vec<u64>),
    /// By register class (D1042), for the methods [`by_class`] names.
    ByClass { ints: Vec<u64>, floats: Vec<u64>, stack: Vec<u64> },
}

impl LinuxArgs {
    /// Call the Linux method of `m` at `address` with them.
    fn call(&self, host: &dyn Host, m: &Method, address: u64, returns: Returns<'_>) -> u128 {
        match self {
            LinuxArgs::Ints(args) => match returns {
                Returns::RaxRdx => host.call_wide(m.name, address, m.linux, args),
                Returns::Memory(out) => {
                    host.call_sret(m.name, address, m.linux, out, args);
                    0
                }
                // A float return is always by class.
                Returns::Rax | Returns::Xmm0 => u128::from(host.call(m.name, address, m.linux, args)),
            },
            LinuxArgs::ByClass { ints, floats, stack } => {
                host.call_by_class(m.name, address, m.linux, SysvArgs { ints, floats, stack }, returns)
            }
        }
    }
}

/// Whether `ret` comes back through a hidden pointer before `this`, which
/// takes one of the integer registers.
fn hidden_pointer(ret: Ret) -> bool {
    matches!(ret, Ret::Sret(17..))
}

/// Whether the arguments of `m` go by register class (D1042): it has a float,
/// or a struct by value after a hidden pointer, whose place on the stack
/// depends on the register the pointer took.
fn by_class(m: &Method) -> bool {
    m.ret == Ret::F32
        || m.args.iter().any(|a| match a {
            Arg::F32 | Arg::F64 => true,
            Arg::Mem(_) | Arg::MemStruct(_) => hidden_pointer(m.ret),
            _ => false,
        })
}

/// The `size` bytes of a struct by value, whose copy the guest passed the
/// address of.
fn by_value(mem: &dyn Memory, address: u64, size: usize) -> Result<Vec<u8>, CallError> {
    if address == 0 {
        return Err(CallError::Fault);
    }
    let mut bytes = vec![0; size];
    mem.read(address, &mut bytes).map_err(|_| CallError::Fault)?;
    Ok(bytes)
}

/// `bytes` as stack words, the last filled up with zeros.
fn words(bytes: &[u8]) -> impl Iterator<Item = u64> {
    bytes.chunks(8).map(|c| {
        let mut w = [0; 8];
        w[..c.len()].copy_from_slice(c);
        u64::from_le_bytes(w)
    })
}

/// The System V arguments of `m` called with the guest's `args` (D915):
/// narrow integers extended to 32 bits by their sign (D1040), a `bool` 0 or
/// 1, a virtual key as its keysym (D1057), a response object replaced by `responder` (the host's object, or 0),
/// and a struct by value read from the guest's copy and given in the client's
/// layout (D1058). The integers that fit
/// go in the registers after `this`, and floats in `xmm0` to `xmm7` (D1042);
/// struct words and what is left of either class go on the stack in argument
/// order. File names and structs in memory are the client's already
/// ([`Engine::client_args`], [`structs::ClientStructs`]).
fn linux_args(mem: &dyn Memory, m: &Method, args: &[u64], responder: u64) -> Result<LinuxArgs, CallError> {
    let by_class = by_class(m);
    let room = steam::SYSV_INTS - usize::from(by_class && hidden_pointer(m.ret));
    let (mut regs, mut floats, mut stack) = (Vec::new(), Vec::new(), Vec::new());
    for (&a, kind) in args.iter().zip(m.args) {
        let v = match *kind {
            Arg::Int
            | Arg::Ptr
            | Arg::Str
            | Arg::FnPtr
            | Arg::PathIn
            | Arg::PathOut(_)
            | Arg::PathInArray
            | Arg::Struct { .. }
            | Arg::NetOptions(_) => a,
            Arg::Key => steam::keysym(a as u32).into(),
            Arg::Bool => u64::from(a & 0xff != 0),
            Arg::U8 => a & 0xff,
            Arg::U16 => a & 0xffff,
            Arg::I8 => u64::from(i32::from(a as i8) as u32),
            Arg::I16 => u64::from(i32::from(a as i16) as u32),
            Arg::Response(_) => responder,
            Arg::Mem(n) => {
                stack.extend(words(&by_value(mem, a, n.into())?));
                continue;
            }
            Arg::MemStruct(n) => {
                let layout = steam::STRUCTS.get(usize::from(n)).ok_or(CallError::NotBridged)?;
                let windows = by_value(mem, a, layout.windows_size.into())?;
                let mut linux = vec![0; layout.linux_size.into()];
                copy_fields(layout, &windows, &mut linux, |f| (f.windows, f.linux));
                stack.extend(words(&linux));
                continue;
            }
            Arg::F32 | Arg::F64 => {
                let bits = if *kind == Arg::F32 { u64::from(a as u32) } else { a };
                if floats.len() < steam::SYSV_FLOATS {
                    floats.push(bits)
                } else {
                    stack.push(bits)
                }
                continue;
            }
        };
        if regs.len() < room { regs.push(v) } else { stack.push(v) }
    }
    if stack.len() > steam::SYSV_STACK {
        return Err(CallError::NotBridged);
    }
    if by_class {
        return Ok(LinuxArgs::ByClass { ints: regs, floats, stack });
    }
    if !stack.is_empty() {
        regs.resize(steam::SYSV_INTS, 0);
        regs.extend(stack);
    }
    Ok(LinuxArgs::Ints(regs))
}

/// The number of the leading `u64`s of a block a call reads.
fn arg_slice<'a>(block: &'a [u64; BLOCK_SLOTS], m: &Method) -> &'a [u64] {
    &block[2..2 + m.args.len()]
}

/// A guest string of at most [`MAX_VERSION`] bytes, read a byte at a time
/// so a string that ends just before an unmapped page reads.
fn read_cstr(mem: &dyn Memory, addr: u64) -> Result<CString, CallError> {
    read_cstr_of(mem, addr, MAX_VERSION)
}

/// [`read_cstr`] with room for `max` bytes, the NUL included.
fn read_cstr_of(mem: &dyn Memory, addr: u64, max: usize) -> Result<CString, CallError> {
    if addr == 0 {
        return Err(CallError::Fault);
    }
    let mut out = Vec::new();
    for i in 0..max as u64 {
        let mut b = [0u8];
        mem.read(addr.checked_add(i).ok_or(CallError::Fault)?, &mut b).map_err(|_| CallError::Fault)?;
        if b[0] == 0 {
            return CString::new(out).map_err(|_| CallError::Fault);
        }
        out.push(b[0]);
    }
    Err(CallError::Fault)
}

/// The value a method's `rax` (`xmm0` for a float) gives, by its return kind.
fn masked(ret: Ret, rax: u64) -> u64 {
    match ret {
        Ret::Void => 0,
        Ret::Bool => u64::from(rax & 0xff != 0),
        Ret::U8 => rax & 0xff,
        Ret::U16 => rax & 0xffff,
        Ret::I16 => u64::from(i32::from(rax as i16) as u32),
        Ret::I32 | Ret::U32 | Ret::F32 => u64::from(rax as u32),
        Ret::U64 | Ret::SretU64 | Ret::Interface(_) | Ret::Object(_) | Ret::HostPath => rax,
        Ret::Sret(_) => 0,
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

    /// The number of the client object `address` of `interface` on `pipe`, kept
    /// once; `None` when the process holds too many.
    fn keep(&self, address: u64, interface: u16, pipe: i32) -> Option<u32> {
        let object = (address, interface, pipe);
        let mut st = self.lock();
        if let Some(n) = st.objects.iter().position(|&o| o == object) {
            return Some(n as u32);
        }
        if let Some(n) = st.objects.iter().position(|o| o.0 == 0) {
            st.objects[n] = object;
            return Some(n as u32);
        }
        if st.objects.len() >= MAX_OBJECTS {
            return None;
        }
        st.objects.push(object);
        Some(st.objects.len() as u32 - 1)
    }

    /// Forget the object `encoded` names, which the client is about to destroy
    /// (D1053): its address, to one caller only.
    fn forget(&self, encoded: u64) -> Result<u64, CallError> {
        let (interface, number) = object::decode(encoded).ok_or(CallError::UnknownObject)?;
        match self.lock().objects.get_mut(number as usize) {
            Some(o) if o.0 != 0 && o.1 == interface => Ok(std::mem::take(o).0),
            _ => Err(CallError::UnknownObject),
        }
    }

    /// Forget what the process has of `pipe`, which the client is about to
    /// release (D1054): its objects and its current callback's bytes.
    fn forget_pipe(&self, pipe: i32) {
        let mut st = self.lock();
        st.objects.iter_mut().filter(|o| o.2 == pipe && pipe != 0).for_each(|o| *o = (0, 0, 0));
        st.pending.retain(|(p, _)| *p != pipe);
    }

    /// The object `encoded` names: its address and interface.
    fn object(&self, encoded: u64) -> Result<(u64, u16), CallError> {
        let (interface, number) = object::decode(encoded).ok_or(CallError::UnknownObject)?;
        let st = self.lock();
        match st.objects.get(number as usize) {
            Some(&(address, i, _)) if i == interface && address != 0 => Ok((address, i)),
            _ => Err(CallError::UnknownObject),
        }
    }

    /// An interface pointer the client returned on `pipe` (0 for none) for
    /// `version` (index `interface`), as the guest's object; 0 for NULL.
    fn wrap(&self, log: &dyn Fn(&str), address: u64, interface: u16, pipe: i32) -> u64 {
        if address == 0 {
            return 0;
        }
        match self.keep(address, interface, pipe) {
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

    /// One Steam extension call: its result, or why it did not run.
    pub fn call(
        &self,
        host: &dyn Host,
        mem: &dyn Memory,
        paths: &dyn PathMap,
        log: &dyn Fn(&str),
        operation: u64,
        block: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        // A networked game releases thousands of messages a second, and a function
        // of the client's for one touches nothing the rest is about: no lock, no
        // look at the environment (D1053).
        if operation == op::MESSAGE_FUNCTION {
            let (function, message) = (block[0], block[1]);
            if function == 0 || message == 0 {
                return Err(CallError::Fault);
            }
            host.message_function(function, message);
            return Ok(0);
        }
        let r = self.dispatch(host, mem, paths, log, operation, block);
        // The client may have changed the host environment during the call
        // (D804): put it back before anything else reads it. The names not
        // reported before go in one line, or a few long ones (D851).
        let names = host.restore_environment();
        let fresh: Vec<String> = {
            let mut s = self.lock();
            names.into_iter().filter(|n| s.reported.insert(format!("\0env {n}"))).collect()
        };
        for line in env_notices(&fresh) {
            log(&line);
        }
        r
    }

    fn dispatch(
        &self,
        host: &dyn Host,
        mem: &dyn Memory,
        paths: &dyn PathMap,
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
                Ok(self.wrap(log, host.create_interface(&version), i, 0))
            }
            op::METHOD => self.method(host, mem, paths, log, block),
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
            op::BGET_CALLBACK => self.get_callback(host, mem, log, block[0] as i32, block[1]),
            op::FREE_LAST_CALLBACK => {
                self.loaded()?;
                let pipe = block[0] as i32;
                self.lock().pending.retain(|(p, _)| *p != pipe);
                Ok(u64::from(host.free_last_callback(pipe)))
            }
            op::GET_API_CALL_RESULT => {
                self.loaded()?;
                self.get_api_call_result(host, mem, log, ResultFrom::Export { pipe: block[0] as i32 }, &block[1..6])
            }
            op::NEXT_CLIENT_CALL => self.next_client_call(host, mem, log, &block[..4]),
            op::CLIENT => client(host, mem, block[0], block[1]),
            op::MESSAGE_BUFFER => {
                if !(1..=net_message::MAX_SEND).contains(&block[0]) {
                    return Err(CallError::Fault);
                }
                // Written first, so that a bad address leaves no buffer behind.
                mem.write(block[1], &[0; 8]).map_err(|_| CallError::Fault)?;
                let Some((buffer, free)) = host.message_buffer(block[0] as usize) else { return Ok(0) };
                mem.write(block[1], &free.to_le_bytes()).map_err(|_| CallError::Fault)?;
                Ok(buffer)
            }
            op::CALLBACKS_HANDLED => {
                host.set_handled(block[0]);
                Ok(0)
            }
            op::CLIENT_READ | op::CLIENT_WRITE => {
                let out = operation == op::CLIENT_READ;
                copy(host, mem, block[0], block[1], block[2], out).map_err(|_| CallError::Fault)?;
                Ok(1)
            }
            op::CLIENT_TEXT => {
                if block[0] == 0 {
                    return Err(CallError::Fault);
                }
                let text = client_text(host, block[0]).map_err(|_| CallError::Fault)?;
                if text.len() as u64 <= block[2] {
                    mem.write(block[1], &text).map_err(|_| CallError::Fault)?;
                }
                Ok(text.len() as u64)
            }
            op::DOS_PATH => self.dos_path(mem, paths, log, &block[..3]),
            _ => Err(CallError::NotBridged),
        }
    }

    /// DOS_PATH (D1611): the host path at `args[0]` as the guest names it, into
    /// its buffer at `args[1]` of `args[2]` units.
    fn dos_path(
        &self,
        mem: &dyn Memory,
        paths: &dyn PathMap,
        log: &dyn Fn(&str),
        args: &[u64],
    ) -> Result<u64, CallError> {
        let host = read_cstr_of(mem, args[0], steam::MAX_HOST_PATH)?;
        let name = match paths.dos_path(host.as_bytes()) {
            Ok(name) if name.len() <= steam::MAX_PATH_UNITS => name,
            Ok(_) => return Ok(0),
            Err(s) => {
                self.once(log, format!("steam: a host path has no DOS name: {s}; the program gets none (D1611)"));
                return Ok(0);
            }
        };
        let units = name.len() as u64 + 1;
        if args[1] == 0 || args[2] < units {
            return Err(CallError::Fault);
        }
        let bytes: Vec<u8> = name.into_iter().chain([0]).flat_map(u16::to_le_bytes).collect();
        mem.write(args[1], &bytes).map_err(|_| CallError::Fault)?;
        Ok(units)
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
        paths: &dyn PathMap,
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
                // The client takes no function for "nothing is registered".
                let f = if args[0] == 0 { 0 } else { host.callback_registered_fn() };
                host.call(m.name, address, m.linux, &[f]);
                Ok(0)
            }
            Conv::WarningHook => {
                let k = self.hook(interface, slot, args[0]);
                let f = if args[0] == 0 { Some(0) } else { host.warning_hook_fn(k) };
                let Some(f) = f else {
                    self.once(
                        log,
                        format!("steam: no host function for warning hook {k}; {version}::{} did nothing", m.name),
                    );
                    return Ok(0);
                };
                host.call(m.name, address, m.linux, &[f]);
                Ok(0)
            }
            Conv::ActionEvent => {
                self.lock().action_event = args[0];
                let f = if args[0] == 0 { 0 } else { host.action_event_fn() };
                host.call(m.name, address, m.linux, &[f]);
                Ok(0)
            }
            Conv::NetDebug => {
                self.lock().net_debug = args[1];
                let f = if args[1] == 0 { 0 } else { host.net_debug_fn() };
                host.call(m.name, address, m.linux, &[args[0], f]);
                Ok(0)
            }
            Conv::Destroy => {
                host.call(m.name, self.forget(block[0])?, m.linux, args);
                Ok(0)
            }
            Conv::ReleasePipe => {
                self.forget_pipe(args[0] as i32);
                Ok(masked(m.ret, host.call(m.name, address, m.linux, args)))
            }
            Conv::NetConfigSet => self.net_config_set(host, mem, log, m, address, args),
            Conv::NetConfigGet => self.net_config_get(host, mem, log, m, address, args),
            Conv::ReleaseRequest | Conv::CancelQuery => {
                // Out before the client is asked: it may give the address or the
                // number to another thread's request before this one is back (D1183).
                let id = {
                    let mut st = self.lock();
                    if m.conv == Conv::ReleaseRequest {
                        let i = st.requests.iter().position(|&(h, _)| h == args[0]);
                        i.map(|i| st.requests.remove(i).1)
                    } else {
                        let i = st.queries.iter().position(|&(q, _)| q == args[0] as u32);
                        i.map(|i| st.queries.remove(i).1)
                    }
                };
                host.call(m.name, address, m.linux, args);
                // Only now is the client done with the response object.
                if let Some(id) = id {
                    host.release_responder(id);
                }
                Ok(0)
            }
            Conv::LocalFileChange => {
                let name = masked(m.ret, host.call(m.name, address, m.linux, args));
                let mut kind = [0u8; 4];
                if name != 0
                    && args[2] != 0
                    && mem.read(args[2], &mut kind).is_ok()
                    && u32::from_le_bytes(kind) == steam::FILE_PATH_ABSOLUTE
                {
                    return Ok(self.kept_name(host, paths, log, m, version, name));
                }
                Ok(name)
            }
            Conv::ApiCallResult => {
                let from = ResultFrom::Method { name: m.name, object: address, linux_slot: m.linux };
                self.get_api_call_result(host, mem, log, from, args)
            }
            Conv::Forward => {
                // The client's own file names, alive until the call is over.
                let names = if paths::has_names(m) {
                    match self.client_args(mem, paths, log, m, args, version)? {
                        Some(n) => Some(n),
                        None => return Ok(0),
                    }
                } else {
                    None
                };
                let args = names.as_ref().map_or(args, |n| &n.args[..]);
                // Its structs, alive until then too.
                let structs = structs::ClientStructs::read(mem, m, args)?;
                let args = structs.as_ref().map_or(args, |s| &s.args[..]);
                // Its networking options with the host's functions, too (D1053).
                let options = match self.net_options(host, mem, log, m, args)? {
                    NetOptions::AsTheyAre => None,
                    NetOptions::Copied(o) => Some(o),
                    NetOptions::Refused => return Ok(0),
                };
                let args = options.as_ref().map_or(args, |o| &o.args[..]);
                let Some((id, host_object)) = self.responder(host, log, m, args, version) else { return Ok(0) };
                let linux = match linux_args(mem, m, args, host_object) {
                    Ok(l) => l,
                    Err(e) => {
                        if id != 0 {
                            host.release_responder(id);
                        }
                        return Err(e);
                    }
                };
                // Never what it is called with: a name, a text or an id is
                // the user's or a friend's (D1037).
                if steam::social(interface, slot) && self.lock().social.insert((interface, slot)) {
                    log(&format!("steam: {version}::{} reaches other people; it is forwarded (D1046)", m.name));
                }
                if let Ret::Sret(n) = m.ret {
                    return self.struct_return(host, mem, m, address, &linux, block, usize::from(n));
                }
                if let Ret::Interface(n) = m.ret {
                    let wanted = read_cstr(mem, args[usize::from(n)])?;
                    let Some(i) = self.bridged(log, &wanted) else { return Ok(0) };
                    let address = linux.call(host, m, address, Returns::Rax) as u64;
                    let pipe = steam::pipe_of(m, args).unwrap_or(0);
                    return Ok(self.wrap(log, address, i, pipe));
                }
                if let Ret::Object(i) = m.ret {
                    let address = linux.call(host, m, address, Returns::Rax) as u64;
                    return Ok(self.wrap(log, address, i, 0));
                }
                let returns = if m.ret == Ret::F32 { Returns::Xmm0 } else { Returns::Rax };
                let r = masked(m.ret, linux.call(host, m, address, returns) as u64);
                if id != 0 {
                    self.keep_responder(host, m.ret, r, id);
                }
                if let Some(s) = structs {
                    s.write(mem)?;
                }
                if m.ret == Ret::HostPath {
                    return Ok(self.kept_name(host, paths, log, m, version, r));
                }
                match &names {
                    Some(n) => self.write_path(mem, paths, log, m, version, (n, r)),
                    None => Ok(r),
                }
            }
        }
    }

    /// The host response object for a method's response argument (D915):
    /// `Some((0, 0))` when it has none or the guest passed NULL,
    /// `Some((id, address))` for a new one, `None` (logged once) when the
    /// host can make no more, and the method then returns 0 uncalled.
    fn responder(
        &self,
        host: &dyn Host,
        log: &dyn Fn(&str),
        m: &Method,
        args: &[u64],
        version: &str,
    ) -> Option<(u64, u64)> {
        let found = m.args.iter().zip(args).find_map(|(k, &a)| match k {
            Arg::Response(kind) => Some((*kind, a)),
            _ => None,
        });
        let Some((kind, guest)) = found.filter(|&(_, g)| g != 0) else { return Some((0, 0)) };
        let made = host.new_responder(kind, guest);
        if made.is_none() {
            self.once(log, format!("steam: no more host response objects (D915); {version}::{} did nothing", m.name));
        }
        made
    }

    /// Keep response object `id` under the request or query `result`
    /// names, or free it when the call failed (D915).
    fn keep_responder(&self, host: &dyn Host, ret: Ret, result: u64, id: u64) {
        let failed = match ret {
            Ret::I32 => result as u32 == INVALID_QUERY,
            _ => result == 0,
        };
        if failed {
            host.release_responder(id);
            return;
        }
        let mut st = self.lock();
        if ret == Ret::I32 {
            let q = result as u32;
            st.queries.retain(|&(old, _)| old != q);
            if st.queries.len() >= MAX_RESPONDERS {
                st.queries.remove(0);
            }
            st.queries.push((q, id));
        } else {
            if st.requests.len() >= MAX_RESPONDERS {
                st.requests.remove(0);
            }
            st.requests.push((result, id));
        }
    }

    /// A method returning an `n`-byte struct (D817): the Linux call by its
    /// size class, the bytes written at the guest's pointer (the block slot
    /// after the arguments), which is the result.
    #[allow(clippy::too_many_arguments)]
    fn struct_return(
        &self,
        host: &dyn Host,
        mem: &dyn Memory,
        m: &Method,
        address: u64,
        args: &LinuxArgs,
        block: &[u64; BLOCK_SLOTS],
        n: usize,
    ) -> Result<u64, CallError> {
        let ret = block[2 + m.args.len()];
        if ret == 0 || n > steam::MAX_SRET {
            return Err(CallError::Fault);
        }
        // The struct's bytes as the Linux call left them: in rax, in
        // rax:rdx (rax low), or in a buffer; its layout is the guest's.
        let wide;
        let mut buf = [0u8; steam::MAX_SRET];
        let bytes: &[u8] = if n <= 16 {
            let returns = if n <= 8 { Returns::Rax } else { Returns::RaxRdx };
            wide = args.call(host, m, address, returns).to_le_bytes();
            wide.get(..n).ok_or(CallError::Fault)?
        } else {
            let out = buf.get_mut(..n).ok_or(CallError::Fault)?;
            args.call(host, m, address, Returns::Memory(out));
            out
        };
        mem.write(ret, bytes).map_err(|_| CallError::Fault)?;
        Ok(ret)
    }

    /// The number of the host hook function for the warning hook that
    /// `(interface, slot)` sets, now pointing at `guest`. There is one per
    /// such slot of the table.
    fn hook(&self, interface: u16, slot: u16, guest: u64) -> usize {
        let mut st = self.lock();
        if let Some(k) = st.hooks.iter().position(|&(i, s, _)| (i, s) == (interface, slot)) {
            st.hooks[k].2 = guest;
            return k;
        }
        st.hooks.push((interface, slot, guest));
        st.hooks.len() - 1
    }

    /// The guest function that queued calls of `kind` made on the kind's host
    /// function `n` are for, 0 when it was cleared or never set.
    fn guest_function(&self, kind: u32, n: usize) -> u64 {
        let st = self.lock();
        match kind {
            client_call::WARNING_HOOK => st.hooks.get(n).map_or(0, |h| h.2),
            client_call::ACTION_EVENT => st.action_event,
            client_call::NET_DEBUG => st.net_debug,
            client_call::NET_CALLBACK => st.net_functions.get(n).map_or(0, |f| f.guest),
            _ => 0,
        }
    }

    /// The Windows bytes of callback `id` from the client's `linux` bytes:
    /// converted when the table has it and the sizes agree, else as they
    /// are, reported once per id. The client's own are the same bytes on
    /// Windows (D1211); the line stays, for it shows what the client did.
    fn to_windows(&self, log: &dyn Fn(&str), id: i32, linux: Vec<u8>) -> Vec<u8> {
        match steam::callback(id) {
            Some(cb) if usize::from(cb.linux_size) == linux.len() => {
                if cb.same_layout() {
                    linux
                } else {
                    convert(cb, &linux, &steam::callback)
                }
            }
            Some(cb) => {
                self.once(
                    log,
                    format!(
                        "steam: callback {id} ({}) came with {} bytes, not {}; passed as the client laid it out",
                        cb.name,
                        linux.len(),
                        cb.linux_size
                    ),
                );
                linux
            }
            None if steam::is_client_own(id, linux.len()) => {
                self.once(
                    log,
                    format!("steam: callback {id} is the Steam client's own, the same bytes on Windows (D1211)"),
                );
                linux
            }
            None => {
                self.once(
                    log,
                    format!(
                        "steam: callback {id} has no layout in the description (D788); passed as the client laid it out"
                    ),
                );
                linux
            }
        }
    }

    /// BGET_CALLBACK: the next callback of `pipe` into the guest's Windows
    /// `CallbackMsg_t` at `msg`, its bytes kept until FREE_LAST_CALLBACK.
    fn get_callback(
        &self,
        host: &dyn Host,
        mem: &dyn Memory,
        log: &dyn Fn(&str),
        pipe: i32,
        msg: u64,
    ) -> Result<u64, CallError> {
        self.loaded()?;
        if msg == 0 {
            return Err(CallError::Fault);
        }
        let Some(raw) = host.get_callback(pipe) else { return Ok(0) };
        let windows = self.to_windows(log, raw.id, host.payload(raw.param, raw.size));
        let mut buf = Vec::new();
        let off = aligned(&mut buf, windows.len());
        buf[off..off + windows.len()].copy_from_slice(&windows);
        let addr = if windows.is_empty() { 0 } else { buf.as_ptr() as u64 + off as u64 };
        let message = CallbackMsg {
            user: raw.user,
            id: raw.id,
            param: addr,
            size: i32::try_from(windows.len()).unwrap_or(i32::MAX),
        };
        let mut out = [0u8; CallbackMsg::SIZE];
        message.write_to(&mut out);
        if mem.write(msg, &out).is_err() {
            // The guest cannot take it: release it so the pipe moves on.
            host.free_last_callback(pipe);
            return Err(CallError::Fault);
        }
        let mut st = self.lock();
        st.pending.retain(|(p, _)| *p != pipe);
        st.pending.push((pipe, buf));
        Ok(1)
    }

    /// The result of an API call for the guest, from GET_API_CALL_RESULT or
    /// from `ISteamUtils::GetAPICallResult` (D1041), which differ only in
    /// `from`. `args`: the call, the guest's buffer, its size, the expected
    /// id and the `bool *` failed.
    ///
    /// The size may be another than the struct's: a game built with an older
    /// or a newer SDK. It then gets what the Windows client gives it, the
    /// first bytes of the struct or the struct and zeros (D1049).
    fn get_api_call_result(
        &self,
        host: &dyn Host,
        mem: &dyn Memory,
        log: &dyn Fn(&str),
        from: ResultFrom,
        args: &[u64],
    ) -> Result<u64, CallError> {
        let &[call, addr, size, expected, failed] = args else { return Err(CallError::NotBridged) };
        let (size, expected) = (size as i32, expected as i32);
        let direct = |what: Option<String>| {
            if let Some(line) = what {
                self.once(log, line);
            }
            Ok(u64::from(host.get_api_call_result(from, call, Out::Guest { addr, size }, expected, failed)))
        };
        let Some(cb) = steam::callback(expected) else {
            return direct(Some(format!(
                "steam: call result {expected} has no layout in the description (D788); passed as the client lays it out"
            )));
        };
        // The client cuts and grows its own struct by itself.
        if cb.same_layout() {
            return direct(None);
        }
        let size = usize::try_from(size).map_err(|_| CallError::Fault)?;
        let mut buf = Vec::new();
        let n = usize::from(cb.linux_size);
        let off = aligned(&mut buf, n);
        let linux = &mut buf[off..off + n];
        let ok = host.get_api_call_result(from, call, Out::Host(linux), expected, failed);
        if ok {
            let mut windows = convert(cb, &buf[off..off + n], &steam::callback);
            windows.resize(size.min(windows.len().max(RESULT_GROWS_TO)), 0);
            if !windows.is_empty() {
                mem.write(addr, &windows).map_err(|_| CallError::Fault)?;
            }
        }
        Ok(u64::from(ok))
    }

    /// NEXT_CLIENT_CALL (D788, D1044): the oldest queued call of the kinds
    /// asked for that still has a guest function or object, written to the
    /// guest's buffer. `args`: the buffer, its size, the kinds, and whether
    /// this is a pump's first call. No lock is held once it returns: the
    /// guest then runs the call, which may come back here ([`pumps`]).
    fn next_client_call(
        &self,
        host: &dyn Host,
        mem: &dyn Memory,
        log: &dyn Fn(&str),
        args: &[u64],
    ) -> Result<u64, CallError> {
        let &[addr, size, kinds, first] = args else { return Err(CallError::NotBridged) };
        let room = usize::try_from(size).unwrap_or(usize::MAX);
        if addr == 0 || room <= client_call::HEADER {
            return Err(CallError::Fault);
        }
        if !pumps::enter(addr, first != 0) {
            return Ok(0);
        }
        let r = self.write_client_call(host, mem, log, addr, room, kinds);
        match r {
            Ok(1) => pumps::took(),
            _ => pumps::leave(addr),
        }
        r
    }

    fn write_client_call(
        &self,
        host: &dyn Host,
        mem: &dyn Memory,
        log: &dyn Fn(&str),
        addr: u64,
        room: usize,
        kinds: u64,
    ) -> Result<u64, CallError> {
        loop {
            let (call, dropped) = host.next_call(kinds);
            for (kind, n) in dropped.iter().enumerate().filter(|(_, n)| **n != 0) {
                log(&format!("steam: {n} {} were dropped: no guest thread asked for callbacks", calls_of(kind as u32)));
            }
            let Some(mut call) = call else { return Ok(0) };
            let (function, object) = match call.callee {
                Callee::Function(n) => (self.guest_function(call.kind, n), 0),
                Callee::Object { guest, kind, .. } => (guest, kind.code()),
            };
            if function == 0 {
                continue;
            }
            if let (client_call::NET_CALLBACK, Callee::Function(n)) = (call.kind, call.callee)
                && let Some(id) = self.net_callback_id(n)
            {
                call.data = self.to_windows(log, id, call.data);
            }
            // A text is cut to the buffer; anything else goes whole.
            let most = client_call::MAX_DATA.min(room - client_call::HEADER - 1);
            if matches!(call.kind, client_call::WARNING_HOOK | client_call::NET_DEBUG) {
                call.data.truncate(most);
            }
            if call.data.len() > most {
                return Err(CallError::Fault);
            }
            let len = call.data.len() as u32;
            let header = ClientCall { kind: call.kind, arg: call.arg, function, len, object };
            let mut out = vec![0u8; client_call::HEADER];
            header.write_to(&mut out);
            out.append(&mut call.data);
            out.push(0);
            mem.write(addr, &out).map_err(|_| CallError::Fault)?;
            return Ok(1);
        }
    }
}

/// What the calls of `kind` are, for the log.
fn calls_of(kind: u32) -> &'static str {
    match kind {
        client_call::WARNING_HOOK => "warning-hook messages",
        client_call::RESPONSE => "server-browser responses",
        client_call::ACTION_EVENT => "Steam Input action events",
        client_call::NET_DEBUG => "networking debug messages",
        client_call::NET_CALLBACK => "networking callbacks",
        _ => "calls",
    }
}

/// CLIENT (D837): when the client runs, its DLL's Windows path, UTF-16 and
/// NUL-terminated, into the guest's buffer of `units` units at `addr`.
fn client(host: &dyn Host, mem: &dyn Memory, addr: u64, units: u64) -> Result<u64, CallError> {
    if !host.client_running() {
        return Ok(0);
    }
    let path: Vec<u8> = client_dll_path().encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    if addr == 0 || units < (path.len() / 2) as u64 {
        return Err(CallError::Fault);
    }
    mem.write(addr, &path).map_err(|_| CallError::Fault)?;
    Ok(1)
}

/// `C:\Program Files (x86)\Steam\steamclient64.dll`, the client DLL's
/// Windows path, which `ActiveProcess\SteamClientDll64` names.
pub fn client_dll_path() -> String {
    format!(r"{}\{}", steam::CLIENT_DIR, steam::CLIENT_DLL)
}

/// `<CLIENT_DIR>\<name>`: a file of the Steam folder, as a Windows path.
pub fn client_dir_path(name: &str) -> String {
    format!(r"{}\{name}", steam::CLIENT_DIR)
}

/// The host's running Steam client: its host pid, when
/// `<home>/.steam/steam.pid` names a live process whose executable is
/// inside the Steam root `<home>/.steam/root`. The executable is
/// `/proc/<pid>/exe`; inside a user namespace, where the kernel hides that
/// link of a process outside it, the first word of `/proc/<pid>/cmdline`
/// with its links resolved (D789).
pub fn discover(home: &Path) -> Option<i32> {
    let text = std::fs::read_to_string(home.join(".steam/steam.pid")).ok()?;
    let pid = parse_pid(&text)?;
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok().or_else(|| {
        let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        command_path(&cmdline)?.canonicalize().ok()
    })?;
    let root = home.join(".steam/root").canonicalize().ok()?;
    exe.starts_with(&root).then_some(pid)
}

/// The first word of a `/proc/<pid>/cmdline`, when it is an absolute path.
pub fn command_path(cmdline: &[u8]) -> Option<PathBuf> {
    let first = cmdline.split(|&b| b == 0).next()?;
    let path = Path::new(std::str::from_utf8(first).ok()?);
    path.is_absolute().then(|| path.to_path_buf())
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
