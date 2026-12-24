//! The user's Linux Steam client library for `steamclient64.dll` (M11,
//! D787), moved out of `sys` by D837: Steam's host code lives in its own
//! crates, never in the core. Like `sys`, this crate holds host `unsafe`
//! (D837's exception to D92's rule): every block has a `// SAFETY:` comment
//! and one unsafe operation.
//!
//! - [`Client::open`]: `steamclient.so`, opened with `dlopen` once and kept
//!   for the process's life, after `SteamAppId` is set in the host
//!   environment: the library reads it while it loads (D787 §2, probe r9).
//!   The environment is recorded then, and the library's own changes to it
//!   are put back (D804, `sys::hostenv`).
//! - [`Client::create_interface`], [`Client::is_known_interface`],
//!   [`Client::release_thread_local_memory`],
//!   [`Client::notify_missing_interface`]: its C exports.
//! - [`call_method`]: one generic System V caller per number of integer
//!   arguments, through a client object's vtable slot. There is no
//!   per-method code; the `steam` crate checks each call against the
//!   generated table first.
//! - [`call_method_by_class`]: the same for a method with floats, whose
//!   arguments come by register class (D1042).
//! - [`message_function`], [`message_buffer`]: the client's functions for a
//!   networking message, and a buffer it frees by itself (D1053).
//! - [`callback_registered`]: the host function passed in place of the
//!   game's "is this callback registered?" function (D787 §6), and
//!   [`set_handled`]: what the game's own says (D1057).
//! - [`Client::get_callback`], [`Client::free_last_callback`],
//!   [`Client::get_api_call_result`], [`payload`]: the callback exports
//!   and the client's callback bytes (D788).
//! - [`warning_hook_fn`], [`action_event_fn`], [`net_debug_fn`],
//!   [`net_callback_fn`], [`new_responder`]: the host functions and objects the
//!   client gets in place of the guest's. Each call it makes on one waits in
//!   one queue, in the order made, for a guest thread to take with
//!   [`next_call`] (D788, D915, D1044, D1052).
//!
//! The arguments are the guest's own values, pointers included: the guest
//! runs in the host's address space (D89). A bad pointer that reaches the
//! client faults in host code, which ends the process, as for Vulkan (D761,
//! an exception to invariant 2); [`running`] records the method on the
//! thread (`sys::signals::in_host_call`) so that the fault handler names
//! it first.

use core::ffi::{CStr, c_char, c_void};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::thread::ThreadId;

use steam_abi::{Responder, Returns, SYSV_FLOATS, SYSV_INTS, SYSV_STACK, SysvArgs, client_call};

/// The guest DLL the client's calls serve, as the fault line names it.
const OWNER: &str = "steamclient64.dll";

/// Runs `f`, a Steam extension call of the method `name`, with the name
/// recorded on the thread for the fault handler (D761, D837).
pub fn running<R>(name: &'static str, f: impl FnOnce() -> R) -> R {
    sys::signals::in_host_call(OWNER, name, f)
}

/// D1014: environment variables a game needs from the client's side, by
/// app ID. God of War Ragnarok (2322010) skips the PlayStation PC SDK only
/// when `ISteamUtils::IsSteamRunningOnSteamDeck` is true, which the Linux
/// client answers from `SteamDeck=1`.
pub fn app_environment(app_id: Option<u32>) -> &'static [(&'static CStr, &'static CStr)] {
    match app_id {
        Some(2_322_010) => &[(c"SteamDeck", c"1")],
        _ => &[],
    }
}

type CreateInterface = unsafe extern "C" fn(*const c_char, *mut i32) -> *mut c_void;
type IsKnownInterface = unsafe extern "C" fn(*const c_char) -> bool;
type ReleaseThreadLocalMemory = unsafe extern "C" fn(bool);
type NotifyMissingInterface = unsafe extern "C" fn(i32, *const c_char);
type BGetCallback = unsafe extern "C" fn(i32, *mut u8, *mut i32) -> bool;
type FreeLastCallback = unsafe extern "C" fn(i32) -> bool;
type GetApiCallResult = unsafe extern "C" fn(i32, u64, *mut c_void, i32, i32, *mut bool) -> bool;

/// A callback as the Linux client's `CallbackMsg_t` gives it (4-byte
/// packing: the pointer at 8, the size at 16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawCallback {
    pub user: i32,
    pub id: i32,
    /// The client's bytes, valid until `Steam_FreeLastCallback`.
    pub param: u64,
    pub size: i32,
}

/// The host client library's exports this bridge calls.
#[derive(Debug)]
pub struct Client {
    create_interface: usize,
    is_known_interface: usize,
    release_thread_local_memory: usize,
    notify_missing_interface: usize,
    get_callback: usize,
    free_last_callback: usize,
    get_api_call_result: usize,
}

/// Why [`Client::open`] failed.
#[derive(Debug, PartialEq, Eq)]
pub enum OpenError {
    /// `dlopen` failed; its message.
    Load(String),
    /// The library lacks an export.
    Missing(&'static str),
}

/// Set `SteamAppId` in the host environment to `app_id`, or remove it.
fn set_app_id(app_id: Option<u32>) {
    match app_id {
        Some(id) => {
            let value = std::ffi::CString::new(id.to_string()).expect("digits");
            // SAFETY: both strings are NUL-terminated. setenv is not
            // thread-safe against a concurrent getenv: it runs once per
            // process, from the first CreateInterface, before the library
            // that reads the variable is loaded; minwine's own threads do
            // not read the host environment after start-up.
            unsafe { libc::setenv(c"SteamAppId".as_ptr(), value.as_ptr(), 1) };
        }
        // SAFETY: as above.
        None => unsafe {
            libc::unsetenv(c"SteamAppId".as_ptr());
        },
    }
}

/// The text of `dlerror()`, if any.
fn dl_error() -> String {
    // SAFETY: dlerror takes no arguments; its result is NULL or a
    // NUL-terminated string valid until the next dl* call on this thread.
    let e = unsafe { libc::dlerror() };
    if e.is_null() {
        return "unknown error".into();
    }
    // SAFETY: e is non-NULL and NUL-terminated (above).
    unsafe { CStr::from_ptr(e) }.to_string_lossy().into_owned()
}

impl Client {
    /// Set `SteamAppId` as `app_id` says, then load `path`. The handle is
    /// never closed: the client keeps threads and objects for the process's
    /// life.
    ///
    /// Before loading, the Fossilize layer is switched off for the process
    /// (`DISABLE_VK_LAYER_VALVE_steam_fossilize_1=1`, the layer manifest's
    /// own switch) and the environment is recorded ([`sys::hostenv::keep`]):
    /// whatever the library changes in it is put back after each of its
    /// calls (D804).
    ///
    /// Launched by Steam as its compatibility tool (`MINWINE_STEAM_LAUNCH=1`,
    /// D814), the layer stays as Steam's launch environment set it: Steam's
    /// shader pre-caching records into the game's own shader folder, as
    /// under Proton. The environment is still recorded and put back.
    pub fn open(path: &CStr, app_id: Option<u32>) -> Result<Client, OpenError> {
        set_app_id(app_id);
        // D1014: a game's own environment, before the library reads it; a
        // value the user set is kept.
        for (name, value) in app_environment(app_id) {
            if std::env::var_os(name.to_str().unwrap_or_default()).is_none() {
                // SAFETY: both strings are NUL-terminated; run as set_app_id,
                // before the library and its threads exist.
                unsafe { libc::setenv(name.as_ptr(), value.as_ptr(), 1) };
            }
        }
        if std::env::var_os("MINWINE_STEAM_LAUNCH").is_none_or(|v| v != "1") {
            // SAFETY: both strings are NUL-terminated; run as set_app_id,
            // before the library and its threads exist.
            unsafe { libc::setenv(c"DISABLE_VK_LAYER_VALVE_steam_fossilize_1".as_ptr(), c"1".as_ptr(), 1) };
        }
        sys::hostenv::keep();
        Self::load(path)
    }

    /// Load `path` and look up the exports.
    fn load(path: &CStr) -> Result<Client, OpenError> {
        // SAFETY: path is NUL-terminated. Loading runs the library's
        // initializers, which is what the user's Steam client library is
        // for (D787: the bridge forwards to the user's own client).
        let handle = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if handle.is_null() {
            return Err(OpenError::Load(dl_error()));
        }
        let sym = |name: &'static CStr| -> Result<usize, OpenError> {
            // SAFETY: handle is a live library handle, name is terminated.
            let f = unsafe { libc::dlsym(handle, name.as_ptr()) };
            if f.is_null() {
                return Err(OpenError::Missing(name.to_str().unwrap_or("?")));
            }
            Ok(f as usize)
        };
        Ok(Client {
            create_interface: sym(c"CreateInterface")?,
            is_known_interface: sym(c"Steam_IsKnownInterface")?,
            release_thread_local_memory: sym(c"Steam_ReleaseThreadLocalMemory")?,
            notify_missing_interface: sym(c"Steam_NotifyMissingInterface")?,
            get_callback: sym(c"Steam_BGetCallback")?,
            free_last_callback: sym(c"Steam_FreeLastCallback")?,
            get_api_call_result: sym(c"Steam_GetAPICallResult")?,
        })
    }

    /// `CreateInterface(version, NULL)`: the object's address, or 0.
    pub fn create_interface(&self, version: &CStr) -> u64 {
        // SAFETY: the address is the library's CreateInterface, whose C
        // signature this type is.
        let f = unsafe { core::mem::transmute::<usize, CreateInterface>(self.create_interface) };
        // SAFETY: version is NUL-terminated; a NULL return code is allowed.
        unsafe { f(version.as_ptr(), core::ptr::null_mut()) as u64 }
    }

    /// `Steam_IsKnownInterface(version)`.
    pub fn is_known_interface(&self, version: &CStr) -> bool {
        // SAFETY: the library's Steam_IsKnownInterface, of this signature.
        let f = unsafe { core::mem::transmute::<usize, IsKnownInterface>(self.is_known_interface) };
        // SAFETY: version is NUL-terminated.
        unsafe { f(version.as_ptr()) }
    }

    /// `Steam_ReleaseThreadLocalMemory(thread_exit)`.
    pub fn release_thread_local_memory(&self, thread_exit: bool) {
        // SAFETY: the library's Steam_ReleaseThreadLocalMemory, of this
        // signature.
        let f = unsafe { core::mem::transmute::<usize, ReleaseThreadLocalMemory>(self.release_thread_local_memory) };
        // SAFETY: a plain flag.
        unsafe { f(thread_exit) }
    }

    /// `Steam_NotifyMissingInterface(pipe, version)`.
    pub fn notify_missing_interface(&self, pipe: i32, version: &CStr) {
        // SAFETY: the library's Steam_NotifyMissingInterface, of this
        // signature.
        let f = unsafe { core::mem::transmute::<usize, NotifyMissingInterface>(self.notify_missing_interface) };
        // SAFETY: version is NUL-terminated.
        unsafe { f(pipe, version.as_ptr()) }
    }

    /// `Steam_BGetCallback(pipe, &msg, &unused)`: the next callback of the
    /// pipe, if any.
    pub fn get_callback(&self, pipe: i32) -> Option<RawCallback> {
        // SAFETY: the library's Steam_BGetCallback: (pipe, CallbackMsg_t *,
        // a pointer it may write an int through), returning bool.
        let f = unsafe { core::mem::transmute::<usize, BGetCallback>(self.get_callback) };
        let mut msg = [0u8; 24];
        let mut unused = [0i32; 2];
        // SAFETY: msg has room for the 20-byte Linux CallbackMsg_t (24 for
        // slack); unused for the int.
        if !unsafe { f(pipe, msg.as_mut_ptr(), unused.as_mut_ptr()) } {
            return None;
        }
        use nt_types::abi::Plain;
        let m = steam_abi::LinuxCallbackMsg::read_from(&msg).expect("24 bytes hold the 20");
        Some(RawCallback { user: m.user, id: m.id, param: m.param, size: m.size })
    }

    /// `Steam_FreeLastCallback(pipe)`.
    pub fn free_last_callback(&self, pipe: i32) -> bool {
        // SAFETY: the library's Steam_FreeLastCallback, of this signature.
        let f = unsafe { core::mem::transmute::<usize, FreeLastCallback>(self.free_last_callback) };
        // SAFETY: a plain pipe number.
        unsafe { f(pipe) }
    }

    /// `Steam_GetAPICallResult(pipe, call, buffer, size, expected, failed)`.
    /// `buffer` and `failed` are addresses in this process: the guest's
    /// own (D89) or a host buffer of at least `size` bytes.
    pub fn get_api_call_result(
        &self,
        pipe: i32,
        call: u64,
        buffer: u64,
        size: i32,
        expected: i32,
        failed: u64,
    ) -> bool {
        // SAFETY: the library's Steam_GetAPICallResult, of this signature.
        let f = unsafe { core::mem::transmute::<usize, GetApiCallResult>(self.get_api_call_result) };
        // SAFETY: the steam crate passes a buffer of `size` bytes and a bool
        // pointer the caller gave; the client writes at most `size` bytes.
        unsafe { f(pipe, call, buffer as *mut c_void, size, expected, failed as *mut bool) }
    }
}

/// The bytes of the client's NUL-terminated string at `text`, a method's
/// result, without the NUL (D1043): at most `max` of them, none for NULL.
pub fn c_string(text: u64, max: usize) -> Vec<u8> {
    c_bytes(text as *const c_char, max)
}

/// The most bytes [`payload`] copies: no callback struct is near it.
pub const MAX_PAYLOAD: usize = 1 << 20;

/// A copy of the `size` bytes at `param`, a callback's bytes that
/// [`Client::get_callback`] returned (until `Steam_FreeLastCallback`).
/// Empty for a NULL pointer or a size outside 1..=[`MAX_PAYLOAD`].
pub fn payload(param: u64, size: i32) -> Vec<u8> {
    let Ok(n) = usize::try_from(size) else { return Vec::new() };
    if param == 0 || n == 0 || n > MAX_PAYLOAD {
        return Vec::new();
    }
    // SAFETY: the client returned `param` with `size` bytes for the
    // callback it holds until Steam_FreeLastCallback, which the steam crate
    // calls only after this copy.
    unsafe { core::slice::from_raw_parts(param as *const u8, n) }.to_vec()
}

/// Copy `to.len()` bytes of this process at `from`, the client's memory, for a
/// 32-bit game (D1180). The kernel copies them, so an address the client gave and
/// has freed since is `false`, not a crash.
pub fn read_memory(from: u64, to: &mut [u8]) -> bool {
    let ours = libc::iovec { iov_base: to.as_mut_ptr().cast(), iov_len: to.len() };
    let theirs = libc::iovec { iov_base: from as *mut libc::c_void, iov_len: to.len() };
    // SAFETY: getpid has no preconditions.
    let me = unsafe { libc::getpid() };
    // SAFETY: `ours` is `to`, exclusively borrowed; the kernel checks `theirs`,
    // which it only reads.
    let n = unsafe { libc::process_vm_readv(me, &raw const ours, 1, &raw const theirs, 1, 0) };
    usize::try_from(n) == Ok(to.len())
}

/// Copy `from` to `to` in this process: into a networking message the client made
/// for a 32-bit game (D1180). `false` when `to` cannot be written.
pub fn write_memory(to: u64, from: &[u8]) -> bool {
    let ours = libc::iovec { iov_base: from.as_ptr().cast_mut().cast(), iov_len: from.len() };
    let theirs = libc::iovec { iov_base: to as *mut libc::c_void, iov_len: from.len() };
    // SAFETY: getpid has no preconditions.
    let me = unsafe { libc::getpid() };
    // SAFETY: the kernel only reads `ours`, which is `from`; `to` is the client's
    // message, which the client left to the game's side with its AllocateMessage.
    let n = unsafe { libc::process_vm_writev(me, &raw const ours, 1, &raw const theirs, 1, 0) };
    usize::try_from(n) == Ok(from.len())
}

/// What a queued call is for on the guest's side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Callee {
    /// The guest function given for the kind's host function of this number
    /// ([`warning_hook_fn`], [`net_callback_fn`]; the action-event callback and
    /// the networking debug function are 0). Which one that is is looked up
    /// when the call is taken: a cleared function is skipped.
    Function(usize),
    /// The guest's response object at `guest`, of this kind (D915); `id` is
    /// the host object's ([`new_responder`]).
    Object { guest: u64, kind: Responder, id: u64 },
}

/// One call the client made that a guest thread has to run (D788, D1044).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueuedCall {
    /// `steam_abi::client_call`'s kind.
    pub kind: u32,
    pub callee: Callee,
    /// The severity, or the method's slot, as the kind says.
    pub arg: i32,
    /// What follows the header, without a text's NUL.
    pub data: Vec<u8>,
}

/// How many calls of each kind were dropped, by the kind's number.
pub type Dropped = [u64; client_call::KINDS];

/// The most calls of `kind` waiting for a guest thread; later ones are
/// dropped and counted. A server list answers thousands of servers (D915).
const fn bound(kind: u32) -> usize {
    match kind {
        client_call::RESPONSE => 16384,
        _ => 4096,
    }
}

/// The client's calls of every kind, in the order it made them, each with
/// the one thread it is for (`None`: any).
struct Calls {
    calls: VecDeque<(Option<ThreadId>, QueuedCall)>,
    waiting: [usize; client_call::KINDS],
    dropped: Dropped,
}

impl Calls {
    const fn new() -> Calls {
        Calls { calls: VecDeque::new(), waiting: [0; client_call::KINDS], dropped: [0; client_call::KINDS] }
    }

    fn push(&mut self, thread: Option<ThreadId>, call: QueuedCall) {
        let k = call.kind as usize;
        if self.waiting[k] >= bound(call.kind) {
            self.dropped[k] += 1;
            return;
        }
        self.waiting[k] += 1;
        self.calls.push_back((thread, call));
    }

    /// The oldest call for `thread` of the kinds asked for (`client_call::of`).
    fn take(&mut self, kinds: u64, thread: ThreadId) -> Option<QueuedCall> {
        let wanted = |kind| kinds == client_call::EVERY || kinds & client_call::of(kind) != 0;
        let i = self.calls.iter().position(|(t, c)| t.is_none_or(|t| t == thread) && wanted(c.kind))?;
        let (_, call) = self.calls.remove(i)?;
        self.waiting[call.kind as usize] -= 1;
        Some(call)
    }

    /// Drop what waits for response object `id`.
    fn forget(&mut self, id: u64) {
        self.calls.retain(|(_, c)| {
            let of_it = matches!(c.callee, Callee::Object { id: i, .. } if i == id);
            if of_it {
                self.waiting[c.kind as usize] -= 1;
            }
            !of_it
        });
    }
}

/// Locked after [`RESPONDERS`] where both are held.
static CALLS: Mutex<Calls> = Mutex::new(Calls::new());

fn calls() -> MutexGuard<'static, Calls> {
    CALLS.lock().unwrap_or_else(|p| p.into_inner())
}

/// The oldest queued call this thread may run of the kinds asked for
/// (`steam_abi::client_call::of`, 0 for every kind), and how many were
/// dropped since the last call.
pub fn next_call(kinds: u64) -> (Option<QueuedCall>, Dropped) {
    let mut q = calls();
    let dropped = core::mem::take(&mut q.dropped);
    (q.take(kinds, std::thread::current().id()), dropped)
}

/// The number of distinct warning-hook functions.
pub const HOOKS: usize = 4;

/// Queue a message of hook `hook`, cut to what a call carries. Called by the
/// client, on any of its threads.
fn queue_hook(hook: usize, severity: i32, text: *const c_char) {
    let data = c_bytes(text, client_call::MAX_DATA);
    let callee = Callee::Function(hook);
    calls().push(None, QueuedCall { kind: client_call::WARNING_HOOK, callee, arg: severity, data });
}

extern "C" fn hook0(severity: i32, text: *const c_char) {
    queue_hook(0, severity, text);
}
extern "C" fn hook1(severity: i32, text: *const c_char) {
    queue_hook(1, severity, text);
}
extern "C" fn hook2(severity: i32, text: *const c_char) {
    queue_hook(2, severity, text);
}
extern "C" fn hook3(severity: i32, text: *const c_char) {
    queue_hook(3, severity, text);
}

/// The address of warning-hook function `k` (`k < HOOKS`), passed to the
/// client in place of a guest function.
pub fn warning_hook_fn(k: usize) -> Option<u64> {
    let f: [extern "C" fn(i32, *const c_char); HOOKS] = [hook0, hook1, hook2, hook3];
    f.get(k).map(|f| *f as *const () as u64)
}

/// The client's `SteamInputActionEventCallbackPointer` (D1044): queue the
/// event. One raised inside a bridge call is for the thread that made the
/// call, where the game expects it; one from a client thread is for any.
extern "C" fn action_event(event: *const u8) {
    if event.is_null() {
        return;
    }
    // SAFETY: the client passes a SteamInputActionEvent_t, ACTION_EVENT_SIZE
    // bytes, for the call's length.
    let data = unsafe { core::slice::from_raw_parts(event, client_call::ACTION_EVENT_SIZE) }.to_vec();
    let thread = sys::signals::host_call().map(|_| std::thread::current().id());
    let callee = Callee::Function(0);
    calls().push(thread, QueuedCall { kind: client_call::ACTION_EVENT, callee, arg: 0, data });
}

/// The address of the function passed to the client in place of a guest's
/// action-event callback (D1044).
pub fn action_event_fn() -> u64 {
    action_event as *const () as u64
}

/// The client's networking debug function (D1052): queue the message, cut to
/// what a call carries. The client calls it on any of its threads.
extern "C" fn net_debug(kind: i32, text: *const c_char) {
    let data = c_bytes(text, client_call::MAX_DATA);
    calls().push(None, QueuedCall { kind: client_call::NET_DEBUG, callee: Callee::Function(0), arg: kind, data });
}

/// The address of the function passed to the client in place of a guest's
/// networking debug function (D1052).
pub fn net_debug_fn() -> u64 {
    net_debug as *const () as u64
}

/// The number of host functions for networking callbacks (D1052): one for each
/// pair of a config value and a guest function a process ever sets.
pub const NET_CALLBACKS: usize = NET_SIDE * NET_SIDE;
const NET_SIDE: usize = 16;

/// The bytes the client passes networking callback function `n`, 0 before
/// [`net_callback_fn`] gave it out.
static NET_SIZES: [AtomicU32; NET_CALLBACKS] = [const { AtomicU32::new(0) }; NET_CALLBACKS];

/// Networking callback function `HIGH * 16 + LOW`: queue the client's struct,
/// for the thread that made the bridge call it was raised in, as an action
/// event.
extern "C" fn net_callback<const HIGH: usize, const LOW: usize>(event: *const u8) {
    let n = HIGH * NET_SIDE + LOW;
    let size = NET_SIZES[n].load(Ordering::Acquire) as usize;
    if event.is_null() || size == 0 {
        return;
    }
    // SAFETY: the client passes the callback struct of the config value this
    // function was made for, `size` bytes, for the call's length.
    let data = unsafe { core::slice::from_raw_parts(event, size) }.to_vec();
    let thread = sys::signals::host_call().map(|_| std::thread::current().id());
    calls().push(thread, QueuedCall { kind: client_call::NET_CALLBACK, callee: Callee::Function(n), arg: 0, data });
}

/// The sixteen functions of row `$h`.
macro_rules! net_row {
    ($h:literal) => {
        net_row!($h: 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15)
    };
    ($h:literal: $($l:literal)*) => {
        [$(net_callback::<$h, $l>),*]
    };
}

type NetCallback = extern "C" fn(*const u8);
static NET_FNS: [[NetCallback; NET_SIDE]; NET_SIDE] = [
    net_row!(0),
    net_row!(1),
    net_row!(2),
    net_row!(3),
    net_row!(4),
    net_row!(5),
    net_row!(6),
    net_row!(7),
    net_row!(8),
    net_row!(9),
    net_row!(10),
    net_row!(11),
    net_row!(12),
    net_row!(13),
    net_row!(14),
    net_row!(15),
];

/// The address of networking callback function `n`, passed to the client in
/// place of a guest function that gets a struct of `size` bytes (D1052);
/// `None` past [`NET_CALLBACKS`] or for a size no call carries.
pub fn net_callback_fn(n: usize, size: u16) -> Option<u64> {
    if size == 0 || usize::from(size) > client_call::MAX_DATA {
        return None;
    }
    let f = NET_FNS.get(n / NET_SIDE)?[n % NET_SIDE];
    NET_SIZES[n].store(u32::from(size), Ordering::Release);
    Some(f as *const () as u64)
}

/// Call `function`, a `void (*)(SteamNetworkingMessage_t *)` of the client's or
/// [`message_buffer`]'s, for `message` (D1053).
pub fn message_function(function: u64, message: u64) {
    // SAFETY: the guest DLL took the function from the message when the client
    // gave it, or from message_buffer; both are functions of this type.
    let f = unsafe { core::mem::transmute::<usize, unsafe extern "C" fn(u64)>(function as usize) };
    // SAFETY: the message is the client's own, given to the game, which gives it
    // back with this call; it is in the state the client gave it in.
    unsafe { f(message) }
}

/// The `m_pfnFreeData` of a message whose data is [`message_buffer`]'s: the
/// client calls it on any of its threads. `m_pData` is the first member.
unsafe extern "C" fn free_message_buffer(message: *const *mut c_void) {
    // SAFETY: the client passes the message it frees the data of.
    let data = unsafe { *message };
    // SAFETY: the data is a buffer of malloc's (message_buffer), freed once: the
    // client calls a message's function once, before the message is gone.
    unsafe { libc::free(data) };
}

/// A buffer of `size` bytes for a message's data, zeroed, and the function that
/// frees it as the message's `m_pfnFreeData` (D1053); `None` when there is no
/// memory.
pub fn message_buffer(size: usize) -> Option<(u64, u64)> {
    // SAFETY: calloc takes any size; NULL is handled below.
    let data = unsafe { libc::calloc(size.max(1), 1) };
    (!data.is_null()).then_some((data as u64, free_message_buffer as *const () as u64))
}

/// What the game's function last said of `steam_abi::ASKED_FOR` (D1057).
static HANDLED: AtomicU64 = AtomicU64::new(steam_abi::ALL_HANDLED);

/// Set what [`callback_registered`] answers for `steam_abi::ASKED_FOR`.
pub fn set_handled(bits: u64) {
    HANDLED.store(bits, Ordering::Relaxed);
}

/// The host's answer to "is callback `n` registered?": what the game's own
/// function says for the callbacks the client asks about (D1057), yes for any
/// other (D787 §6). The client looks at the whole `eax`, so this is no `bool`.
extern "C" fn callback_registered(callback: i32) -> u32 {
    steam_abi::is_handled(HANDLED.load(Ordering::Relaxed), callback).into()
}

/// The address of [`callback_registered`], as a method argument.
pub fn callback_registered_fn() -> u64 {
    callback_registered as *const () as u64
}

// --------------------------------------------------- response objects (D915)

/// A host object the client calls in place of a guest
/// `ISteamMatchmaking*Response` object (D915): its vtable first, as C++
/// lays an object out, then its number.
#[repr(C)]
struct ResponseObject {
    vtable: usize,
    id: u64,
}

/// The most live response objects; a request past it is refused.
pub const MAX_RESPONDERS: usize = 1024;
/// The longest rule, player or friend name kept; a longer one is cut.
const MAX_NAME: usize = 255;

// Each object is boxed: the client holds its address, which must not move
// when the vectors grow.
#[allow(clippy::vec_box)]
struct Responders {
    /// Live objects: number, guest object, kind, the object.
    live: Vec<(u64, u64, Responder, Box<ResponseObject>)>,
    /// Objects the client called for the last time, freed at the next new
    /// one (the client may still be returning from that call).
    retired: Vec<Box<ResponseObject>>,
    next: u64,
}

static RESPONDERS: Mutex<Responders> = Mutex::new(Responders { live: Vec::new(), retired: Vec::new(), next: 1 });

fn responders() -> MutexGuard<'static, Responders> {
    RESPONDERS.lock().unwrap_or_else(|p| p.into_inner())
}

/// `ISteamMatchmakingServerListResponse`'s vtable (System V).
#[repr(C)]
struct ListVtbl {
    responded: extern "C" fn(*const ResponseObject, u64, i32),
    failed: extern "C" fn(*const ResponseObject, u64, i32),
    complete: extern "C" fn(*const ResponseObject, u64, i32),
}

/// `ISteamMatchmakingPingResponse`'s.
#[repr(C)]
struct PingVtbl {
    responded: extern "C" fn(*const ResponseObject, *const u8),
    failed: extern "C" fn(*const ResponseObject),
}

/// `ISteamMatchmakingPlayersResponse`'s.
#[repr(C)]
struct PlayersVtbl {
    add: extern "C" fn(*const ResponseObject, *const c_char, i32, f32),
    failed: extern "C" fn(*const ResponseObject),
    complete: extern "C" fn(*const ResponseObject),
}

/// `ISteamMatchmakingRulesResponse`'s.
#[repr(C)]
struct RulesVtbl {
    responded: extern "C" fn(*const ResponseObject, *const c_char, *const c_char),
    failed: extern "C" fn(*const ResponseObject),
    complete: extern "C" fn(*const ResponseObject),
}

/// `ISteamMatchmakingServerFriendsResponse`'s (D1058): the friend's ID, their
/// name and a bool.
#[repr(C)]
struct FriendsVtbl {
    add: extern "C" fn(*const ResponseObject, u64, *const c_char, u8),
    failed: extern "C" fn(*const ResponseObject),
    complete: extern "C" fn(*const ResponseObject),
}

static LIST_VTBL: ListVtbl = ListVtbl { responded: list_responded, failed: list_failed, complete: list_complete };
static PING_VTBL: PingVtbl = PingVtbl { responded: ping_responded, failed: ping_failed };
static PLAYERS_VTBL: PlayersVtbl = PlayersVtbl { add: players_add, failed: players_failed, complete: players_complete };
static RULES_VTBL: RulesVtbl = RulesVtbl { responded: rules_responded, failed: rules_failed, complete: rules_complete };
static FRIENDS_VTBL: FriendsVtbl = FriendsVtbl { add: friends_add, failed: friends_failed, complete: friends_complete };

/// Queue the client's call of `slot` on `this` with the arguments `data`; the
/// object's last call retires it.
fn queue_response(this: *const ResponseObject, slot: u32, data: Vec<u8>) {
    if this.is_null() {
        return;
    }
    // SAFETY: the client calls a method on an object new_responder gave it,
    // which stays allocated until release_responder or after its last call.
    let id = unsafe { (*this).id };
    let mut r = responders();
    let Some(i) = r.live.iter().position(|o| o.0 == id) else { return };
    let (guest, kind) = (r.live[i].1, r.live[i].2);
    if kind.last(slot) {
        let gone = r.live.remove(i);
        r.retired.push(gone.3);
    }
    // Still under the lock: a release drops what is queued before it.
    let callee = Callee::Object { guest, kind, id };
    calls().push(None, QueuedCall { kind: client_call::RESPONSE, callee, arg: slot as i32, data });
}

/// The bytes of the NUL-terminated `text`, at most `max` (none for NULL).
fn c_bytes(text: *const c_char, max: usize) -> Vec<u8> {
    if text.is_null() {
        return Vec::new();
    }
    // SAFETY: the client passes a NUL-terminated string; strnlen reads at
    // most `max` bytes of it.
    let n = unsafe { libc::strnlen(text, max) };
    // SAFETY: the n bytes strnlen read.
    unsafe { core::slice::from_raw_parts(text.cast::<u8>(), n) }.to_vec()
}

fn list_payload(request: u64, value: i32) -> Vec<u8> {
    let mut p = request.to_le_bytes().to_vec();
    p.extend(value.to_le_bytes());
    p.extend([0; 4]);
    p
}

extern "C" fn list_responded(this: *const ResponseObject, request: u64, server: i32) {
    queue_response(this, 0, list_payload(request, server));
}
extern "C" fn list_failed(this: *const ResponseObject, request: u64, server: i32) {
    queue_response(this, 1, list_payload(request, server));
}
extern "C" fn list_complete(this: *const ResponseObject, request: u64, response: i32) {
    queue_response(this, 2, list_payload(request, response));
}

extern "C" fn ping_responded(this: *const ResponseObject, server: *const u8) {
    if server.is_null() {
        return queue_response(this, 0, vec![0; client_call::SERVER_ITEM]);
    }
    // SAFETY: the client passes a gameserveritem_t, SERVER_ITEM bytes, by
    // reference for the call's length.
    let item = unsafe { core::slice::from_raw_parts(server, client_call::SERVER_ITEM) }.to_vec();
    queue_response(this, 0, item);
}
extern "C" fn ping_failed(this: *const ResponseObject) {
    queue_response(this, 1, Vec::new());
}

extern "C" fn players_add(this: *const ResponseObject, name: *const c_char, score: i32, time: f32) {
    let mut p = score.to_le_bytes().to_vec();
    p.extend(time.to_bits().to_le_bytes());
    p.extend(c_bytes(name, MAX_NAME));
    p.push(0);
    queue_response(this, 0, p);
}
extern "C" fn players_failed(this: *const ResponseObject) {
    queue_response(this, 1, Vec::new());
}
extern "C" fn players_complete(this: *const ResponseObject) {
    queue_response(this, 2, Vec::new());
}

extern "C" fn rules_responded(this: *const ResponseObject, rule: *const c_char, value: *const c_char) {
    let mut p = c_bytes(rule, MAX_NAME);
    p.push(0);
    let room = client_call::MAX_DATA - p.len() - 1;
    p.extend(c_bytes(value, room));
    p.push(0);
    queue_response(this, 0, p);
}
extern "C" fn rules_failed(this: *const ResponseObject) {
    queue_response(this, 1, Vec::new());
}
extern "C" fn rules_complete(this: *const ResponseObject) {
    queue_response(this, 2, Vec::new());
}

extern "C" fn friends_add(this: *const ResponseObject, friend: u64, name: *const c_char, flag: u8) {
    let mut p = friend.to_le_bytes().to_vec();
    p.extend(i32::from(flag != 0).to_le_bytes());
    p.extend(c_bytes(name, MAX_NAME));
    p.push(0);
    queue_response(this, 0, p);
}
extern "C" fn friends_failed(this: *const ResponseObject) {
    queue_response(this, 1, Vec::new());
}
extern "C" fn friends_complete(this: *const ResponseObject) {
    queue_response(this, 2, Vec::new());
}

/// A new response object of `kind` for the guest's object `guest`: its
/// number and its address, which the client gets in place of the guest's.
/// `None` past [`MAX_RESPONDERS`].
pub fn new_responder(kind: Responder, guest: u64) -> Option<(u64, u64)> {
    let vtable = match kind {
        Responder::List => &LIST_VTBL as *const ListVtbl as usize,
        Responder::Ping => &PING_VTBL as *const PingVtbl as usize,
        Responder::Players => &PLAYERS_VTBL as *const PlayersVtbl as usize,
        Responder::Rules => &RULES_VTBL as *const RulesVtbl as usize,
        Responder::Friends => &FRIENDS_VTBL as *const FriendsVtbl as usize,
    };
    let mut r = responders();
    r.retired.clear();
    if r.live.len() >= MAX_RESPONDERS {
        return None;
    }
    let id = r.next;
    r.next += 1;
    let object = Box::new(ResponseObject { vtable, id });
    let address = &*object as *const ResponseObject as u64;
    r.live.push((id, guest, kind, object));
    Some((id, address))
}

/// Free response object `id`, once the client is done with it
/// (`ReleaseRequest`, `CancelServerQuery`), and drop its queued calls.
pub fn release_responder(id: u64) {
    let mut r = responders();
    calls().forget(id);
    if let Some(i) = r.live.iter().position(|o| o.0 == id) {
        let gone = r.live.remove(i);
        r.retired.push(gone.3);
    }
}

/// `u64` for one argument of a shape.
macro_rules! int_arg {
    ($i:tt) => {
        u64
    };
}

/// Calls slot `slot` of `object` as `extern "C" fn([pre,] this, args[0],
/// ..) -> R`: `pre` is the hidden struct-return pointer SysV passes before
/// `this` (D817).
macro_rules! shape {
    ($r:ty; $([$pre:expr])? $object:ident, $slot:ident, $args:ident; $($i:literal)*) => {{
        type Shape = unsafe extern "C" fn($(shape!(@u64 $pre),)? u64, $(int_arg!($i),)*) -> $r;
        // SAFETY: object is an interface object the client returned and the
        // steam crate keeps (it never passes another address); its first
        // word is its vtable.
        let vtable = unsafe { *($object as *const *const usize) };
        // SAFETY: slot is a slot the generated table describes for the
        // object's interface version, so inside its vtable.
        let entry = unsafe { vtable.add(usize::from($slot)) };
        // SAFETY: as above: a slot of the vtable holds a function address.
        let f = unsafe { *entry };
        // SAFETY: the table says the method takes these integer and pointer
        // arguments after `this`, in this order, and returns this shape;
        // 32-bit and bool parameters read the low part of their register
        // or stack slot, and the steam crate masks the result by its
        // return kind.
        let g = unsafe { core::mem::transmute::<usize, Shape>(f) };
        // SAFETY: as above; a `pre` pointer is a live buffer large enough
        // for the struct.
        unsafe { g($($pre,)? $object, $($args[$i],)*) }
    }};
    (@u64 $e:expr) => { u64 };
}

/// Every argument count 0 to 14 of a shape.
macro_rules! by_count {
    ($r:ty; $([$pre:expr])? $object:ident, $slot:ident, $args:ident) => {
        match $args.len() {
            0 => shape!($r; $([$pre])? $object, $slot, $args;),
            1 => shape!($r; $([$pre])? $object, $slot, $args; 0),
            2 => shape!($r; $([$pre])? $object, $slot, $args; 0 1),
            3 => shape!($r; $([$pre])? $object, $slot, $args; 0 1 2),
            4 => shape!($r; $([$pre])? $object, $slot, $args; 0 1 2 3),
            5 => shape!($r; $([$pre])? $object, $slot, $args; 0 1 2 3 4),
            6 => shape!($r; $([$pre])? $object, $slot, $args; 0 1 2 3 4 5),
            7 => shape!($r; $([$pre])? $object, $slot, $args; 0 1 2 3 4 5 6),
            8 => shape!($r; $([$pre])? $object, $slot, $args; 0 1 2 3 4 5 6 7),
            9 => shape!($r; $([$pre])? $object, $slot, $args; 0 1 2 3 4 5 6 7 8),
            10 => shape!($r; $([$pre])? $object, $slot, $args; 0 1 2 3 4 5 6 7 8 9),
            11 => shape!($r; $([$pre])? $object, $slot, $args; 0 1 2 3 4 5 6 7 8 9 10),
            12 => shape!($r; $([$pre])? $object, $slot, $args; 0 1 2 3 4 5 6 7 8 9 10 11),
            13 => shape!($r; $([$pre])? $object, $slot, $args; 0 1 2 3 4 5 6 7 8 9 10 11 12),
            14 => shape!($r; $([$pre])? $object, $slot, $args; 0 1 2 3 4 5 6 7 8 9 10 11 12 13),
            _ => return None,
        }
    };
}

/// Calls the Linux method at `slot` of `object` with `args` after `this`.
/// `None` for more than 14 arguments. The caller (the `steam` crate) only
/// passes objects the client returned and slots and argument counts from
/// the generated table.
pub fn call_method(object: u64, slot: u16, args: &[u64]) -> Option<u64> {
    if object == 0 {
        return None;
    }
    Some(by_count!(u64; object, slot, args))
}

/// [`call_method`] for a method returning a 9- to 16-byte struct of
/// integer-class members, which SysV returns in `rax:rdx` (D817).
pub fn call_method_wide(object: u64, slot: u16, args: &[u64]) -> Option<u128> {
    if object == 0 {
        return None;
    }
    Some(by_count!(u128; object, slot, args))
}

/// [`call_method`] for a method returning a struct of more than 16 bytes,
/// which SysV writes through a hidden pointer before `this` (D817): into
/// `out`, which must be at least the struct's size.
pub fn call_method_sret(object: u64, slot: u16, out: &mut [u8], args: &[u64]) -> Option<()> {
    if object == 0 {
        return None;
    }
    let pre = out.as_mut_ptr() as u64;
    let _: u64 = by_count!(u64; [pre] object, slot, args);
    Some(())
}

/// What System V returns a `{ u64, f64 }` in: `rax` and `xmm0`, the two
/// registers a plain result can be in.
#[repr(C)]
#[derive(Clone, Copy)]
struct RaxXmm0 {
    rax: u64,
    xmm0: f64,
}

/// Every argument register and stack word of a [`call_method_by_class`] call.
struct Frame {
    ints: [u64; SYSV_INTS + 1],
    floats: [f64; SYSV_FLOATS],
    stack: [u64; SYSV_STACK],
}

/// Calls the function at `f`, which returns an `R`, with `a` in `rdi` to
/// `r9`, `xmm0` to `xmm7` and on the stack.
///
/// The compiler places them, aligns the stack and writes the unwind
/// information, so there is no assembly: System V fills the registers of each
/// class in order whatever the other class does, and with all of them given
/// the remaining words are the stack's, in order. A callee reads only what
/// its own signature has there. The type is variadic because the callee's
/// signature is not known here: such a call also sets `al`, the number of
/// vector registers used, as System V asks of it.
///
/// # Safety
/// `f` must be a System V function returning an `R` (or less than its
/// registers), whose arguments `a` gives by class.
unsafe fn call_frame<R>(f: usize, a: &Frame) -> R {
    let (i, x, s) = (&a.ints, &a.floats, &a.stack);
    // SAFETY: f is a function address (the caller's promise). System V passes
    // the arguments below as the function's own signature would.
    let g = unsafe { core::mem::transmute::<usize, unsafe extern "C" fn(u64, ...) -> R>(f) };
    // SAFETY: as above.
    unsafe {
        g(
            i[0], i[1], i[2], i[3], i[4], i[5], x[0], x[1], x[2], x[3], x[4], x[5], x[6], x[7], s[0], s[1], s[2], s[3],
            s[4], s[5], s[6], s[7], s[8],
        )
    }
}

/// [`call_method`] for a method with floats (D1042): `args` by register
/// class. The result is what the method leaves where `returns` says: `rax`,
/// `rdx:rax`, the bits of `xmm0` (a float's in the low 32), or 0 with the
/// struct in the buffer. `None` for more arguments than a class or the stack
/// has room for.
pub fn call_method_by_class(object: u64, slot: u16, args: SysvArgs<'_>, mut returns: Returns<'_>) -> Option<u128> {
    if object == 0 {
        return None;
    }
    // The hidden struct pointer goes before `this`, and takes a register.
    let hidden = match &mut returns {
        Returns::Memory(out) => Some(out.as_mut_ptr() as u64),
        _ => None,
    };
    let first = usize::from(hidden.is_some()) + 1;
    let mut a = Frame { ints: [0; SYSV_INTS + 1], floats: [0.0; SYSV_FLOATS], stack: [0; SYSV_STACK] };
    a.ints[0] = hidden.unwrap_or(object);
    a.ints[first - 1] = object;
    a.ints.get_mut(first..first + args.ints.len())?.copy_from_slice(args.ints);
    for (x, &bits) in a.floats.get_mut(..args.floats.len())?.iter_mut().zip(args.floats) {
        // The same bits in the register's low half: loads and moves keep them,
        // a signalling NaN's too.
        *x = f64::from_bits(bits);
    }
    a.stack.get_mut(..args.stack.len())?.copy_from_slice(args.stack);
    // SAFETY: object is an interface object the client returned and the steam
    // crate keeps; its first word is its vtable.
    let vtable = unsafe { *(object as *const *const usize) };
    // SAFETY: slot is a slot the generated table describes for the object's
    // interface version, so inside its vtable.
    let entry = unsafe { vtable.add(usize::from(slot)) };
    // SAFETY: as above: a slot of the vtable holds a function address.
    let f = unsafe { *entry };
    Some(match returns {
        Returns::RaxRdx => {
            // SAFETY: f is the method, a holds its arguments by class as the
            // table describes them, and it returns in rax and rdx.
            unsafe { call_frame::<u128>(f, &a) }
        }
        Returns::Xmm0 => {
            // SAFETY: as above, returning in xmm0; rax is whatever it left.
            u128::from(unsafe { call_frame::<RaxXmm0>(f, &a) }.xmm0.to_bits())
        }
        Returns::Rax => {
            // SAFETY: as above, returning in rax or nothing.
            u128::from(unsafe { call_frame::<RaxXmm0>(f, &a) }.rax)
        }
        Returns::Memory(_) => {
            // SAFETY: as above; the method writes its struct through the
            // hidden pointer, to a live buffer of at least the struct's size.
            unsafe { call_frame::<RaxXmm0>(f, &a) };
            0
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A C++-shaped object: its vtable first.
    #[repr(C)]
    struct Object {
        vtable: *const usize,
        value: u64,
    }

    extern "C" fn get(this: u64) -> u64 {
        // SAFETY: the test passes its own Object.
        unsafe { (*(this as *const Object)).value }
    }

    extern "C" fn sum(this: u64, a: u64, b: u64, c: u64, d: u64, e: u64, f: u64, g: u64) -> u64 {
        get(this) + a + b + c + d + e + f + g
    }

    #[repr(C)]
    struct Pair(u64, u64);

    extern "C" fn pair(this: u64, a: u64) -> Pair {
        Pair(get(this), a)
    }

    #[repr(C)]
    struct Big([u32; 10]);

    extern "C" fn big(this: u64, a: u64) -> Big {
        let mut b = Big([0; 10]);
        b.0[0] = get(this) as u32;
        b.0[9] = a as u32;
        b
    }

    static MESSAGES: Mutex<Vec<u64>> = Mutex::new(Vec::new());

    extern "C" fn release(message: u64) {
        MESSAGES.lock().unwrap().push(message);
    }

    /// D1053: a message's function gets the message; the one of a buffer frees
    /// what `m_pData`, the first member, points to.
    #[test]
    fn a_messages_functions_are_called_with_it() {
        message_function(std::hint::black_box(release as *const () as usize) as u64, 0x5678);
        assert_eq!(*MESSAGES.lock().unwrap(), [0x5678]);

        let (data, free) = message_buffer(512 << 10).unwrap();
        let (other, same) = message_buffer(1).unwrap();
        assert!(data != other && free == same);
        // SAFETY: the buffer above, zeroed by message_buffer.
        let bytes = unsafe { core::slice::from_raw_parts(data as *const u8, 512 << 10) };
        assert!(bytes.iter().all(|&b| b == 0));
        for m in [[data, 512 << 10], [other, 1], [0, 0]] {
            message_function(free, m.as_ptr() as u64);
        }
        assert_eq!(message_buffer(usize::MAX), None, "no memory");
    }

    /// D1180: this process's memory by address; one that is not mapped, or is
    /// halfway, is an answer.
    #[test]
    fn memory_is_copied_by_address() {
        let mut theirs = *b"persona";
        let mut got = [0u8; 7];
        assert!(read_memory(theirs.as_ptr() as u64, &mut got) && got == theirs);
        let at = std::hint::black_box(theirs.as_mut_ptr()) as u64;
        assert!(write_memory(at + 1, b"ERS"));
        assert!(read_memory(at, &mut got) && &got == b"pERSona");
        for bad in [0, 0x1000, u64::MAX - 2] {
            assert!(!read_memory(bad, &mut got) && !write_memory(bad, b"abc"), "{bad:#x}");
        }
    }

    /// D1045: Steam Input's analog data, 13 bytes packed to one.
    #[repr(C, packed)]
    struct AnalogData(i32, f32, f32, bool);

    extern "C" fn analog(this: u64, a: u64) -> AnalogData {
        AnalogData(get(this) as i32, 1.0, a as f32, true)
    }

    /// D1045: a struct of 9 to 15 bytes comes back in rax:rdx as one of 16
    /// does, its floats among the integers.
    #[test]
    fn a_thirteen_byte_struct_comes_back_in_two_registers() {
        assert_eq!(size_of::<AnalogData>(), 13);
        let vtable = [std::hint::black_box(analog as *const () as usize)];
        let object = Object { vtable: vtable.as_ptr(), value: 7 };
        let o = &object as *const Object as u64;
        let bytes = call_method_wide(o, 0, &[9]).unwrap().to_le_bytes();
        let want = [&7i32.to_le_bytes()[..], &1f32.to_le_bytes(), &9f32.to_le_bytes(), &[1]].concat();
        assert_eq!(bytes[..13], want);
        let by_class = SysvArgs { ints: &[9], floats: &[], stack: &[] };
        let bytes = call_method_by_class(o, 0, by_class, Returns::RaxRdx).unwrap().to_le_bytes();
        assert_eq!(bytes[..13], want);
    }

    /// D817: a 16-byte struct comes back in rax:rdx, a 40-byte one through
    /// the hidden pointer before `this`.
    #[test]
    fn struct_returns_by_size_class() {
        // The addresses go through black_box, as the client's vtable is
        // memory the compiler cannot see: otherwise release builds look
        // through the transmuted call to a function of another signature.
        let vtable =
            [std::hint::black_box(pair as *const () as usize), std::hint::black_box(big as *const () as usize)];
        let object = Object { vtable: vtable.as_ptr(), value: 7 };
        let o = &object as *const Object as u64;
        assert_eq!(call_method_wide(o, 0, &[9]), Some(7 | (9u128 << 64)));
        let mut out = [0u8; 40];
        assert_eq!(call_method_sret(o, 1, &mut out, &[5]), Some(()));
        assert_eq!(out[0], 7);
        assert_eq!(out[36], 5);
    }

    #[test]
    fn a_vtable_slot_is_called_with_its_arguments() {
        let vtable = [get as *const () as usize, sum as *const () as usize];
        let object = Object { vtable: vtable.as_ptr(), value: 100 };
        let o = &object as *const Object as u64;
        assert_eq!(call_method(o, 0, &[]), Some(100));
        // Seven arguments after `this`: two reach the stack.
        assert_eq!(call_method(o, 1, &[1, 2, 3, 4, 5, 6, 7]), Some(128));
        assert_eq!(call_method(o, 0, &[0; 15]), None);
        assert_eq!(call_method(0, 0, &[]), None);
    }

    #[test]
    fn the_callback_check_answers_for_the_game() {
        // SAFETY: the address is callback_registered's.
        let f = unsafe { core::mem::transmute::<u64, extern "C" fn(i32) -> u32>(callback_registered_fn()) };
        let f = |id| f(id);
        assert_eq!([101, 4502, 4503, 4521].map(f), [1; 4], "before the game says anything");
        set_handled(steam_abi::handled(|id| id == 4514));
        assert_eq!([101, 4502, 4503, 4514, 4515, 4516, 4521].map(f), [1, 1, 0, 1, 0, 0, 0]);
        set_handled(steam_abi::ALL_HANDLED);
        assert_eq!(steam_abi::ASKED_FOR.map(f), [1; 5]);
    }

    #[test]
    fn god_of_war_ragnarok_runs_as_on_a_steam_deck() {
        assert_eq!(app_environment(Some(2_322_010)), &[(c"SteamDeck", c"1")]);
        assert!(app_environment(Some(480)).is_empty());
        assert!(app_environment(None).is_empty());
    }

    #[test]
    fn the_running_method_is_recorded_per_call() {
        assert_eq!(sys::signals::host_call(), None);
        running("SteamUser023::GetSteamID", || {
            assert_eq!(sys::signals::host_call(), Some((OWNER, "SteamUser023::GetSteamID")));
            std::thread::spawn(|| assert_eq!(sys::signals::host_call(), None, "per thread")).join().unwrap();
        });
        assert_eq!(sys::signals::host_call(), None);
    }

    /// The queue is the process's: the tests that use it take turns, each
    /// with an empty one.
    fn empty_queue() -> MutexGuard<'static, ()> {
        static TURN: Mutex<()> = Mutex::new(());
        let turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        *calls() = Calls::new();
        turn
    }

    fn hook(k: usize) -> extern "C" fn(i32, *const c_char) {
        // SAFETY: the address is one of the hook functions.
        unsafe { core::mem::transmute::<u64, extern "C" fn(i32, *const c_char)>(warning_hook_fn(k).unwrap()) }
    }

    #[test]
    fn warning_hooks_queue_their_messages() {
        let _turn = empty_queue();
        assert_eq!(warning_hook_fn(HOOKS), None);
        hook(2)(1, c"low disk".as_ptr());
        hook(0)(0, core::ptr::null());
        let message = |k, arg, data: &[u8]| {
            let callee = Callee::Function(k);
            Some(QueuedCall { kind: client_call::WARNING_HOOK, callee, arg, data: data.to_vec() })
        };
        assert_eq!(next_call(client_call::EVERY).0, message(2, 1, b"low disk"));
        assert_eq!(next_call(client_call::EVERY).0, message(0, 0, b""));
        assert_eq!(next_call(client_call::EVERY), (None, [0; client_call::KINDS]));
        // A text is cut to what a call carries.
        let long = std::ffi::CString::new(vec![b'a'; 2000]).unwrap();
        hook(1)(0, long.as_ptr());
        assert_eq!(next_call(client_call::EVERY).0.unwrap().data, [b'a'; client_call::MAX_DATA]);
    }

    /// `SteamInputActionEvent_t` as Valve's reference lists its members,
    /// packed to one byte (D1044): the analog arm and the digital one.
    #[repr(C, packed)]
    struct Analog {
        controller: u64,
        kind: i32,
        action: u64,
        mode: i32,
        x: f32,
        y: f32,
        active: bool,
    }
    #[repr(C, packed)]
    struct Digital {
        controller: u64,
        kind: i32,
        action: u64,
        state: bool,
        active: bool,
        rest: [u8; 11],
    }

    /// Calls the host's action-event callback as the client does.
    fn raise<T>(event: &T) {
        assert_eq!(size_of::<T>(), client_call::ACTION_EVENT_SIZE);
        // SAFETY: the address is action_event's.
        let f = unsafe { core::mem::transmute::<u64, extern "C" fn(*const T)>(action_event_fn()) };
        f(event);
    }

    /// D1044: an event is queued byte for byte, whichever its action.
    #[test]
    fn action_events_queue_their_bytes() {
        let _turn = empty_queue();
        let (controller, action) = (0x1122_3344_5566_7788u64, 0x99AA_BBCC_DDEE_FF00u64);
        raise(&Analog { controller, kind: 1, action, mode: 6, x: -0.5, y: 1.0, active: true });
        raise(&Digital { controller, kind: 0, action, state: true, active: false, rest: [0xCC; 11] });
        // SAFETY: as in raise.
        let f = unsafe { core::mem::transmute::<u64, extern "C" fn(*const u8)>(action_event_fn()) };
        f(core::ptr::null());
        let head = |kind: i32| [&controller.to_le_bytes()[..], &kind.to_le_bytes(), &action.to_le_bytes()].concat();
        let floats = [(-0.5f32).to_le_bytes(), 1f32.to_le_bytes()].concat();
        let c = next_call(client_call::of(client_call::ACTION_EVENT)).0.unwrap();
        assert_eq!((c.kind, c.callee, c.arg), (client_call::ACTION_EVENT, Callee::Function(0), 0));
        assert_eq!(c.data, [&head(1)[..], &6i32.to_le_bytes(), &floats, &[1]].concat());
        let c = next_call(client_call::EVERY).0.unwrap();
        assert_eq!(c.data, [&head(0)[..], &[1, 0], &[0xCC; 11]].concat());
        assert_eq!(next_call(client_call::EVERY).0, None, "no event at NULL");
    }

    /// D1044: an event raised inside a bridge call is for the thread that made
    /// the call; one from a thread of the client's is for the first that asks.
    #[test]
    fn an_action_event_is_for_the_thread_that_raised_it() {
        let _turn = empty_queue();
        let event = |n: u8| [n; client_call::ACTION_EVENT_SIZE];
        let next = || next_call(client_call::EVERY).0.map(|c| c.data[0]);
        running("RunFrame", || raise(&event(1)));
        std::thread::spawn(move || raise(&event(2))).join().unwrap();
        hook(0)(0, c"3".as_ptr());
        std::thread::spawn(move || assert_eq!([next(), next(), next()], [Some(2), Some(b'3'), None])).join().unwrap();
        assert_eq!([next(), next()], [Some(1), None]);
    }

    /// D1044: one queue: the kinds come out in the order the client called,
    /// and a pump that asks for some leaves the others in theirs.
    #[test]
    fn calls_of_every_kind_keep_their_order() {
        let mut q = Calls::new();
        let me = std::thread::current().id();
        let call = |kind, arg| QueuedCall { kind, callee: Callee::Function(0), arg, data: Vec::new() };
        let (hook, response, event) = (client_call::WARNING_HOOK, client_call::RESPONSE, client_call::ACTION_EVENT);
        for (i, kind) in [hook, event, response, event, hook].into_iter().enumerate() {
            q.push(None, call(kind, i as i32));
        }
        let mut next = |kinds| q.take(kinds, me).map(|c| c.arg);
        assert_eq!(next(client_call::of(event)), Some(1));
        assert_eq!(next(client_call::EVERY), Some(0));
        assert_eq!(next(client_call::of(event) | client_call::of(hook)), Some(3));
        assert_eq!(next(client_call::of(event)), None);
        assert_eq!([next(0), next(0), next(0)], [Some(2), Some(4), None]);
        assert_eq!(q.waiting, [0; client_call::KINDS]);
    }

    /// D1044: each kind has its bound and its count of drops; a flood of one
    /// takes no room from another.
    #[test]
    fn each_kind_is_bounded_by_itself() {
        let mut q = Calls::new();
        let me = std::thread::current().id();
        let call = |kind| QueuedCall { kind, callee: Callee::Function(0), arg: 0, data: Vec::new() };
        for (kind, most) in
            [(client_call::ACTION_EVENT, 4096), (client_call::WARNING_HOOK, 4096), (client_call::RESPONSE, 16384)]
        {
            for _ in 0..most + 3 {
                q.push(None, call(kind));
            }
            assert_eq!((q.waiting[kind as usize], q.dropped[kind as usize]), (most, 3), "kind {kind}");
        }
        // Room again once one is taken.
        assert!(q.take(client_call::of(client_call::ACTION_EVENT), me).is_some());
        q.push(None, call(client_call::ACTION_EVENT));
        assert_eq!(q.dropped, [0, 3, 3, 3, 0, 0]);
    }

    /// D1052: a networking debug message is queued like a warning, for any
    /// thread, though a bridge call raised it.
    #[test]
    fn networking_debug_messages_are_queued() {
        let _turn = empty_queue();
        // SAFETY: the address is net_debug's.
        let f = unsafe { core::mem::transmute::<u64, extern "C" fn(i32, *const c_char)>(net_debug_fn()) };
        let long = std::ffi::CString::new(vec![b'a'; 2000]).unwrap();
        running("SetConfigValue", || f(5, c"relay up".as_ptr()));
        f(1, core::ptr::null());
        f(8, long.as_ptr());
        let next = || next_call(client_call::of(client_call::NET_DEBUG)).0;
        let got = std::thread::spawn(move || [next(), next(), next(), next()]).join().unwrap();
        let call = |arg, data: &[u8]| {
            Some(QueuedCall { kind: client_call::NET_DEBUG, callee: Callee::Function(0), arg, data: data.to_vec() })
        };
        assert_eq!(got, [call(5, b"relay up"), call(1, b""), call(8, &[b'a'; client_call::MAX_DATA]), None]);
    }

    /// D1052: every networking callback function is its own, and queues as many
    /// bytes as its struct has, for the thread whose call raised it.
    #[test]
    fn networking_callbacks_queue_their_structs() {
        let _turn = empty_queue();
        let call = |n: usize, size: u16, event: *const u8| {
            let f = net_callback_fn(n, size).unwrap();
            // SAFETY: the address is one of net_callback's functions.
            let f = unsafe { core::mem::transmute::<u64, NetCallback>(f) };
            f(event);
        };
        let event: Vec<u8> = (0..client_call::MAX_DATA).map(|i| i as u8).collect();
        for (n, size) in [(0, 704), (1, 136), (17, 272), (NET_CALLBACKS - 1, client_call::MAX_DATA as u16)] {
            running("RunCallbacks", || call(n, size, event.as_ptr()));
            std::thread::spawn(|| assert_eq!(next_call(client_call::EVERY).0, None, "another's")).join().unwrap();
            let c = next_call(client_call::of(client_call::NET_CALLBACK)).0.unwrap();
            assert_eq!((c.kind, c.callee, c.arg), (client_call::NET_CALLBACK, Callee::Function(n), 0));
            assert_eq!(c.data, event[..usize::from(size)]);
        }
        call(3, 136, core::ptr::null());
        assert_eq!(next_call(client_call::EVERY).0, None, "no struct at NULL");
        let mut all: Vec<u64> = (0..NET_CALLBACKS).map(|n| net_callback_fn(n, 136).unwrap()).collect();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), NET_CALLBACKS, "no two are one");
        for (n, size) in [(NET_CALLBACKS, 136), (0, 0), (0, client_call::MAX_DATA as u16 + 1)] {
            assert_eq!(net_callback_fn(n, size), None);
        }
    }

    /// SteamIPAddress_t: 20 bytes, by value on the System V stack.
    #[repr(C, packed)]
    #[derive(Clone, Copy)]
    struct Ip {
        bytes: [u8; 16],
        kind: u32,
    }

    extern "C" fn listen(this: u64, port: u64, ip: Ip, nport: u64, relay: u64) -> u64 {
        let kind = ip.kind;
        get(this)
            + port
            + u64::from(ip.bytes[0])
            + u64::from(ip.bytes[15]) * 1000
            + u64::from(kind) * 100_000
            + nport * 1_000_000
            + relay * 1_000_000_000
    }

    /// D915: the steam crate's arrangement of a struct by value (five
    /// registers after `this`, then its words on the stack) is what a
    /// System V callee of that signature reads.
    #[test]
    fn a_struct_by_value_is_read_from_the_stack() {
        let vtable = [std::hint::black_box(listen as *const () as usize)];
        let object = Object { vtable: vtable.as_ptr(), value: 1 };
        let o = &object as *const Object as u64;
        let mut bytes = [0u8; 24];
        bytes[0] = 2;
        bytes[15] = 3;
        bytes[16] = 4;
        let w = |i: usize| u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap());
        let got = call_method(o, 0, &[5, 6, 1, 0, 0, w(0), w(8), w(16)]);
        assert_eq!(got, Some(1 + 5 + 2 + 3000 + 400_000 + 6_000_000 + 1_000_000_000));
    }

    std::thread_local! {
        /// The bits of the arguments the last callee below got.
        static SEEN: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    fn seen(words: &[u64]) {
        SEEN.with_borrow_mut(|s| *s = words.to_vec());
    }

    /// A float's bits, as an argument word.
    fn b32(v: f32) -> u64 {
        u64::from(v.to_bits())
    }

    // System V callees with signatures of their own: the compiler decides
    // where each reads its arguments.
    extern "sysv64" fn set_stat(this: u64, name: u64, value: f32) -> bool {
        seen(&[get(this), name, b32(value)]);
        true
    }
    extern "sysv64" fn avg_rate(this: u64, name: u64, count: f32, seconds: f64) -> bool {
        seen(&[get(this), name, b32(count), seconds.to_bits()]);
        true
    }
    extern "sysv64" fn show(this: u64, n: i32, scale: f32, x: f32, y: f32) {
        seen(&[get(this), n as u64, b32(scale), b32(x), b32(y)]);
    }
    #[allow(clippy::too_many_arguments)]
    extern "sysv64" fn alternating(
        this: u64,
        a: f32,
        b: u64,
        c: f64,
        d: u64,
        e: f32,
        f: u64,
        g: u64,
        h: u64,
        i: u64,
        j: u8,
    ) -> u64 {
        seen(&[get(this), b32(a), b, c.to_bits(), d, b32(e), f, g, h, i, u64::from(j)]);
        0x1_0000_0001
    }
    #[allow(clippy::too_many_arguments)]
    extern "sysv64" fn nine_floats(
        this: u64,
        a: f32,
        b: f32,
        c: f32,
        d: f64,
        e: f32,
        f: f32,
        g: f32,
        h: f32,
        i: f32,
    ) -> u64 {
        seen(&[get(this), b32(a), b32(b), b32(c), d.to_bits(), b32(e), b32(f), b32(g), b32(h), b32(i)]);
        9
    }
    /// Both classes past their registers: the stack holds an integer, a
    /// double, a struct, a float and an integer, in this order.
    #[allow(clippy::too_many_arguments)]
    extern "sysv64" fn all_full(
        this: u64,
        i1: u64,
        i2: u64,
        i3: u64,
        i4: u64,
        i5: u64,
        x1: f32,
        x2: f32,
        x3: f32,
        x4: f32,
        x5: f32,
        x6: f32,
        x7: f32,
        x8: f32,
        i6: u64,
        x9: f64,
        ip: Ip,
        x10: f32,
        i7: u64,
    ) -> u64 {
        let kind = ip.kind;
        let ends = [u64::from(ip.bytes[0]), u64::from(ip.bytes[15]), u64::from(kind)];
        seen(
            &[
                &[get(this), i1, i2, i3, i4, i5][..],
                &[x1, x2, x3, x4, x5, x6, x7, x8].map(b32),
                &[i6, x9.to_bits()],
                &ends,
                &[b32(x10), i7],
            ]
            .concat(),
        );
        10
    }
    extern "sysv64" fn float_and_struct(this: u64, ip: Ip, volume: f32, port: u16) -> u32 {
        let kind = ip.kind;
        seen(&[get(this), u64::from(ip.bytes[0]), u64::from(ip.bytes[15]), kind.into(), b32(volume), port.into()]);
        3
    }
    extern "sysv64" fn volume(this: u64) -> f32 {
        get(this) as f32 / 4.0
    }
    extern "sysv64" fn age(this: u64, a: f32) -> f64 {
        get(this) as f64 + f64::from(a)
    }
    extern "sysv64" fn nan(_this: u64, a: f32) -> f32 {
        a
    }
    extern "sysv64" fn pair_of(this: u64, scale: f32, a: u64) -> Pair {
        seen(&[b32(scale)]);
        Pair(get(this), a)
    }
    /// The hidden pointer and `this` leave four registers: `e` is on the
    /// stack, before the struct.
    #[allow(clippy::too_many_arguments)]
    extern "sysv64" fn big_of(this: u64, a: u64, b: u64, c: u64, d: u64, x: f32, e: u64, ip: Ip) -> Big {
        let kind = ip.kind;
        seen(&[get(this), a, b, c, d, b32(x), e, kind.into()]);
        let mut big = Big([0; 10]);
        (big.0[0], big.0[9]) = (1, 2);
        big
    }
    /// What the caller left at the callee's entry: `rsp` and, in the high
    /// half, `al`.
    #[unsafe(naked)]
    extern "sysv64" fn entry(_this: u64) -> u128 {
        core::arch::naked_asm!("movzx edx, al", "mov rax, rsp", "ret")
    }

    /// An object whose one method is the function at `f`.
    fn with_method<R>(f: usize, run: impl FnOnce(u64) -> R) -> R {
        // Through black_box, as in struct_returns_by_size_class.
        let vtable = [std::hint::black_box(f)];
        let object = Object { vtable: vtable.as_ptr(), value: 7 };
        run(&object as *const Object as u64)
    }

    fn by_class(f: usize, ints: &[u64], floats: &[u64], stack: &[u64], returns: Returns<'_>) -> Option<u128> {
        with_method(f, |o| call_method_by_class(o, 0, SysvArgs { ints, floats, stack }, returns))
    }

    /// The three words of an [`Ip`] with 2 and 3 at its ends and the type 4.
    fn ip_words() -> [u64; 3] {
        [2, 3 << 56, 4]
    }

    /// D1042: integers, floats and stack words given by class are what a
    /// System V callee of each signature reads.
    #[test]
    fn floats_arrive_by_register_class() {
        let took = || SEEN.with_borrow(Clone::clone);
        let r = by_class(set_stat as *const () as usize, &[0x5000], &[b32(-1.5)], &[], Returns::Rax);
        assert_eq!(r.map(|r| r & 0xff), Some(1));
        assert_eq!(took(), [7, 0x5000, b32(-1.5)]);

        let minutes = 0.1f64.to_bits();
        by_class(avg_rate as *const () as usize, &[0x5000], &[b32(0.1), minutes], &[], Returns::Rax).unwrap();
        assert_eq!(took(), [7, 0x5000, b32(0.1), minutes]);

        let three = [1.0, 0.25, -0.0].map(b32);
        by_class(show as *const () as usize, &[3], &three, &[], Returns::Rax).unwrap();
        assert_eq!(took(), [&[7, 3][..], &three].concat());

        // f32 u64 f64 u64 f32 u64 u64 u64 u64 u8: the sixth integer after
        // `this` is on the stack, whatever the floats took.
        let (a, c, e) = (b32(1.5), 2.5f64.to_bits(), b32(3.5));
        let f = alternating as *const () as usize;
        let r = by_class(f, &[1, 2, 3, 4, 5], &[a, c, e], &[6, 0xEE07], Returns::Rax);
        assert_eq!(r, Some(0x1_0000_0001), "all of rax");
        assert_eq!(took(), [7, a, 1, c, 2, e, 3, 4, 5, 6, 7]);

        // The ninth float is on the stack, in the low half of its word.
        let mut nine: Vec<u64> = (1..=9).map(|i| b32(i as f32 * 1.5)).collect();
        nine[3] = (-6.25f64).to_bits();
        by_class(nine_floats as *const () as usize, &[], &nine[..8], &nine[8..], Returns::Rax).unwrap();
        assert_eq!(took(), [&[7], &nine[..]].concat());

        let floats: Vec<u64> = (1..=8).map(|i| b32(i as f32)).collect();
        let ip = ip_words();
        let stack = [6, 9.5f64.to_bits(), ip[0], ip[1], ip[2], b32(10.5), 11];
        by_class(all_full as *const () as usize, &[1, 2, 3, 4, 5], &floats, &stack, Returns::Rax).unwrap();
        let want = [&[7, 1, 2, 3, 4, 5], &floats[..], &[6, 9.5f64.to_bits(), 2, 3, 4, b32(10.5), 11]].concat();
        assert_eq!(took(), want);

        // A 20-byte struct beside a float and an integer.
        by_class(float_and_struct as *const () as usize, &[27015], &[b32(0.5)], &ip, Returns::Rax).unwrap();
        assert_eq!(took(), [7, 2, 3, 4, b32(0.5), 27015]);
    }

    /// D1042: a result in `xmm0`, in `rax:rdx` and through the hidden pointer.
    #[test]
    fn results_of_methods_with_floats() {
        let r = by_class(volume as *const () as usize, &[], &[], &[], Returns::Xmm0).unwrap();
        assert_eq!(r as u32, 1.75f32.to_bits());
        let r = by_class(age as *const () as usize, &[], &[b32(0.5)], &[], Returns::Xmm0);
        assert_eq!(r, Some(u128::from(7.5f64.to_bits())));
        // A NaN's payload, quiet or signalling, both ways.
        for bits in [0x7FC1_2345, 0xFFA0_0001, 0x7F80_0001] {
            let r = by_class(nan as *const () as usize, &[], &[bits], &[], Returns::Xmm0).unwrap();
            assert_eq!(r as u32, bits as u32);
        }
        let r = by_class(pair_of as *const () as usize, &[9], &[b32(2.0)], &[], Returns::RaxRdx);
        assert_eq!(r, Some(7 | 9 << 64));
        assert_eq!(SEEN.with_borrow(Clone::clone), [b32(2.0)]);
        let mut out = [0u8; 40];
        let stack = [&[5], &ip_words()[..]].concat();
        let f = big_of as *const () as usize;
        assert_eq!(by_class(f, &[1, 2, 3, 4], &[b32(2.5)], &stack, Returns::Memory(&mut out)), Some(0));
        assert_eq!(SEEN.with_borrow(Clone::clone), [7, 1, 2, 3, 4, b32(2.5), 5, 4]);
        assert_eq!((out[0], out[36]), (1, 2));
    }

    /// D1042: the stack is 16-byte aligned at the call (the return address
    /// makes it 8 at the entry) and `al` says that eight vector registers are
    /// used, for every number of stack words. A C callee, snprintf, reads its
    /// variable arguments by that.
    #[test]
    fn the_call_is_a_system_v_call() {
        let words = [0u64; SYSV_STACK];
        for n in 0..=SYSV_STACK {
            let r = by_class(entry as *const () as usize, &[], &[], &words[..n], Returns::RaxRdx).unwrap();
            assert_eq!((r as u64 % 16, (r >> 64) as u8), (8, 8), "{n} stack words");
        }
        // snprintf(this, size, format, ...) writes over the object, whose
        // vtable was read before the call.
        let vtable = [std::hint::black_box(libc::snprintf as *const () as usize)];
        let mut object = [0u64; 16];
        object[0] = vtable.as_ptr() as u64;
        let format = c"%d %.2f %d %d %.1f %d %d";
        let args = SysvArgs {
            ints: &[128, format.as_ptr() as u64, 1, 3, 4],
            floats: &[2.25f64.to_bits(), 5.5f64.to_bits()],
            stack: &[6, 7],
        };
        let n = call_method_by_class(object.as_mut_ptr() as u64, 0, args, Returns::Rax).unwrap();
        let text: Vec<u8> = object.iter().flat_map(|w| w.to_le_bytes()).take(n as u32 as usize).collect();
        assert_eq!(String::from_utf8(text).unwrap(), "1 2.25 3 4 5.5 6 7");
    }

    /// D1042: more than a class or the stack holds is not called.
    #[test]
    fn a_call_by_class_has_limits() {
        let f = volume as *const () as usize;
        let w = [0u64; 10];
        assert!(by_class(f, &w[..5], &w[..8], &w[..9], Returns::Rax).is_some());
        assert_eq!(by_class(f, &w[..6], &[], &[], Returns::Rax), None);
        assert_eq!(by_class(f, &[], &w[..9], &[], Returns::Rax), None);
        assert_eq!(by_class(f, &[], &[], &w[..10], Returns::Rax), None);
        let mut out = [0u8; 40];
        assert_eq!(by_class(f, &w[..5], &[], &[], Returns::Memory(&mut out)), None, "the pointer took one");
        let args = SysvArgs { ints: &[], floats: &[], stack: &[] };
        assert_eq!(call_method_by_class(0, 0, args, Returns::Rax), None);
    }

    /// D915: a response object's methods, called as the client calls them,
    /// queue their calls for the guest object; the last call of a query
    /// retires the object, and a release drops what is queued.
    #[test]
    fn response_objects_queue_the_clients_calls() {
        let _turn = empty_queue();
        let next = || next_call(client_call::EVERY).0;
        let vt = |address: u64, slot: usize| {
            // SAFETY: address is a ResponseObject whose first word is its
            // vtable.
            let table = unsafe { *(address as *const usize) } as *const usize;
            // SAFETY: the vtable has at least slot + 1 function words.
            let entry = unsafe { table.add(slot) };
            // SAFETY: as above.
            unsafe { *entry }
        };
        let (list, la) = new_responder(Responder::List, 0x1_4000_5000).unwrap();
        // SAFETY: slot 0 of a list object is ServerResponded(this, request, int).
        let responded = unsafe { core::mem::transmute::<usize, extern "C" fn(u64, u64, i32)>(vt(la, 0)) };
        responded(la, 0xBEEF, 3);
        // SAFETY: slot 2 is RefreshComplete, of the same shape.
        let complete = unsafe { core::mem::transmute::<usize, extern "C" fn(u64, u64, i32)>(vt(la, 2)) };
        complete(la, 0xBEEF, 0);
        let c = next().unwrap();
        let callee = Callee::Object { guest: 0x1_4000_5000, kind: Responder::List, id: list };
        assert_eq!((c.kind, c.callee, c.arg), (client_call::RESPONSE, callee, 0));
        assert_eq!(c.data, [0xEF, 0xBE, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(next().unwrap().arg, 2);
        // A list object lives on after RefreshComplete: it still queues.
        responded(la, 0xBEEF, 4);
        hook(0)(0, c"kept".as_ptr());
        release_responder(list);
        assert_eq!(next().unwrap().data, b"kept", "another kind's call stays");
        assert_eq!(next(), None, "dropped by the release");

        let (players, pa) = new_responder(Responder::Players, 0x1_4000_6000).unwrap();
        // SAFETY: slot 0 of a players object is AddPlayerToList(this, name, score, time).
        let add = unsafe { core::mem::transmute::<usize, extern "C" fn(u64, *const c_char, i32, f32)>(vt(pa, 0)) };
        add(pa, c"Gordon".as_ptr(), 12, 1.5);
        // SAFETY: slot 2 is PlayersRefreshComplete(this).
        let done = unsafe { core::mem::transmute::<usize, extern "C" fn(u64)>(vt(pa, 2)) };
        done(pa);
        done(pa);
        let c = next().unwrap();
        assert!(matches!(c.callee, Callee::Object { id, .. } if id == players));
        let mut want = 12i32.to_le_bytes().to_vec();
        want.extend(1.5f32.to_bits().to_le_bytes());
        want.extend(b"Gordon\0");
        assert_eq!(c.data, want);
        assert_eq!(next().unwrap().arg, 2);
        assert_eq!(next(), None, "retired after its last call");

        let (_, ra) = new_responder(Responder::Rules, 0x1_4000_7000).unwrap();
        // SAFETY: slot 0 of a rules object is RulesResponded(this, rule, value).
        let rule =
            unsafe { core::mem::transmute::<usize, extern "C" fn(u64, *const c_char, *const c_char)>(vt(ra, 0)) };
        rule(ra, c"map".as_ptr(), c"de_dust".as_ptr());
        assert_eq!(next().unwrap().data, b"map\0de_dust\0");

        // D1058: friends, their ID first; a name is cut, none is empty; a bool is
        // any byte but 0.
        let (_, fa) = new_responder(Responder::Friends, 0x1_4000_9000).unwrap();
        // SAFETY: slot 0 of a friends object is AddFriendToList(this, id, name, bool).
        let add = unsafe { core::mem::transmute::<usize, extern "C" fn(u64, u64, *const c_char, u8)>(vt(fa, 0)) };
        let long = std::ffi::CString::new(vec![b'a'; 300]).unwrap();
        add(fa, 0x0110_0001_0000_0042, c"Alyx".as_ptr(), 0xFE);
        add(fa, 0x0110_0001_0000_0043, core::ptr::null(), 0);
        add(fa, 0x0110_0001_0000_0044, long.as_ptr(), 1);
        // SAFETY: slot 1 is FriendsFailedToRespond(this), slot 2 FriendsRefreshComplete(this).
        let [failed, done] = [1, 2].map(|n| unsafe { core::mem::transmute::<usize, extern "C" fn(u64)>(vt(fa, n)) });
        done(fa);
        failed(fa);
        let friend = |id: u32, flag: i32, name: &[u8]| {
            [&id.to_le_bytes()[..], &0x0110_0001u32.to_le_bytes(), &flag.to_le_bytes(), name, &[0]].concat()
        };
        for want in [friend(0x42, 1, b"Alyx"), friend(0x43, 0, b""), friend(0x44, 1, &[b'a'; MAX_NAME])] {
            let c = next().unwrap();
            assert!(matches!(c.callee, Callee::Object { guest: 0x1_4000_9000, kind: Responder::Friends, .. }));
            assert_eq!((c.kind, c.arg, c.data), (client_call::RESPONSE, 0, want));
        }
        assert_eq!(next().map(|c| (c.arg, c.data)), Some((2, vec![])));
        assert_eq!(next(), None, "retired after its last call");

        let (_, pa) = new_responder(Responder::Ping, 0x1_4000_8000).unwrap();
        let mut item = [0u8; client_call::SERVER_ITEM];
        item[364] = 0x42;
        // SAFETY: slot 0 of a ping object is ServerResponded(this, gameserveritem_t &).
        let ping = unsafe { core::mem::transmute::<usize, extern "C" fn(u64, *const u8)>(vt(pa, 0)) };
        ping(pa, item.as_ptr());
        let c = next().unwrap();
        assert!(matches!(c.callee, Callee::Object { kind: Responder::Ping, .. }));
        assert_eq!((c.data.len(), c.data[364]), (372, 0x42));
    }

    /// D1058: more friends than the queue holds: the first ones stay, in order,
    /// the rest are counted, and the query's end retires the object though its call
    /// is dropped too. A cancel empties the queue of them.
    #[test]
    fn a_full_queue_of_friends() {
        let _turn = empty_queue();
        let (id, _) = new_responder(Responder::Friends, 0x1_4000_9000).unwrap();
        let object = |id: u64| {
            let r = responders();
            r.live.iter().find(|o| o.0 == id).map(|o| &*o.3 as *const ResponseObject)
        };
        let this = object(id).unwrap();
        for n in 0..16384 + 5 {
            friends_add(this, n, c"x".as_ptr(), 0);
        }
        friends_complete(this);
        assert!(object(id).is_none(), "retired");
        let kinds = client_call::of(client_call::RESPONSE);
        for n in 0..3u64 {
            let (c, dropped) = next_call(kinds);
            assert_eq!(c.unwrap().data[..8], n.to_le_bytes());
            assert_eq!(dropped[client_call::RESPONSE as usize], if n == 0 { 6 } else { 0 });
        }
        release_responder(id);
        assert_eq!(next_call(kinds).0, None);
    }

    #[test]
    fn a_payload_is_copied_within_bounds() {
        let bytes = [1u8, 2, 3, 4];
        assert_eq!(payload(bytes.as_ptr() as u64, 3), vec![1, 2, 3]);
        assert!(payload(0, 3).is_empty());
        assert!(payload(bytes.as_ptr() as u64, -1).is_empty());
        assert!(payload(bytes.as_ptr() as u64, 0).is_empty());
    }

    #[test]
    fn a_missing_library_is_a_load_error() {
        // `load`, not `open`: the test process's environment stays as it is.
        let r = Client::load(c"/nonexistent/minwine-steamclient.so");
        assert!(matches!(r, Err(OpenError::Load(_))));
    }
}
