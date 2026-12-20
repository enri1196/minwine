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
//! - [`callback_registered`]: the host function passed in place of the
//!   game's "is this callback registered?" function (D787 §6).
//! - [`Client::get_callback`], [`Client::free_last_callback`],
//!   [`Client::get_api_call_result`], [`payload`]: the callback exports
//!   and the client's callback bytes (D788).
//! - [`warning_hook_fn`], [`next_hook_call`]: the host functions the client
//!   gets for `SetWarningMessageHook`; each message is queued here for a
//!   guest thread (D788).
//!
//! The arguments are the guest's own values, pointers included: the guest
//! runs in the host's address space (D89). A bad pointer that reaches the
//! client faults in host code, which ends the process, as for Vulkan (D761,
//! an exception to invariant 2); [`running`] records the method on the
//! thread (`sys::signals::in_host_call`) so that the fault handler names
//! it first.

use core::ffi::{CStr, c_char, c_void};
use std::collections::VecDeque;
use std::sync::Mutex;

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

/// One queued call of a warning hook.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookCall {
    /// Which of [`warning_hook_fn`]'s functions the client called.
    pub hook: usize,
    pub severity: i32,
    /// The text, without its NUL, cut at [`MAX_HOOK_TEXT`].
    pub text: Vec<u8>,
}

/// The number of distinct warning-hook functions.
pub const HOOKS: usize = 4;
/// The most text bytes kept per message.
pub const MAX_HOOK_TEXT: usize = 4096;
/// The most messages waiting for a guest thread; later ones are dropped
/// and counted.
const MAX_QUEUED: usize = 256;

struct HookQueue {
    calls: VecDeque<HookCall>,
    dropped: u64,
}

static HOOK_QUEUE: Mutex<HookQueue> = Mutex::new(HookQueue { calls: VecDeque::new(), dropped: 0 });

fn hook_queue() -> std::sync::MutexGuard<'static, HookQueue> {
    HOOK_QUEUE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Queue a message of hook `hook`. Called by the client, on any of its
/// threads.
fn queue_hook(hook: usize, severity: i32, text: *const c_char) {
    let bytes = if text.is_null() {
        Vec::new()
    } else {
        // SAFETY: the client passes a NUL-terminated string; strnlen reads
        // at most MAX_HOOK_TEXT bytes of it.
        let n = unsafe { libc::strnlen(text, MAX_HOOK_TEXT) };
        // SAFETY: the n bytes strnlen read.
        unsafe { core::slice::from_raw_parts(text.cast::<u8>(), n) }.to_vec()
    };
    let mut q = hook_queue();
    if q.calls.len() >= MAX_QUEUED {
        q.dropped += 1;
        return;
    }
    q.calls.push_back(HookCall { hook, severity, text: bytes });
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

/// The oldest queued hook call, and how many were dropped since the last
/// call that reported a drop.
pub fn next_hook_call() -> (Option<HookCall>, u64) {
    let mut q = hook_queue();
    let dropped = core::mem::take(&mut q.dropped);
    (q.calls.pop_front(), dropped)
}

/// The host's answer to "is callback `n` registered?": always yes (D787
/// §6). A callback the game has no handler for is then delivered and
/// ignored by steam_api64.dll's dispatcher.
extern "C" fn callback_registered(_callback: i32) -> bool {
    true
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

/// One call the client made on a response object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResponseCall {
    pub id: u64,
    /// `steam_abi::Responder::code`.
    pub kind: u32,
    pub guest: u64,
    pub slot: u32,
    /// The arguments, as `steam_abi::client_call::RESPONSE` lays them out.
    pub payload: Vec<u8>,
}

/// The most live response objects; a request past it is refused.
pub const MAX_RESPONDERS: usize = 1024;
/// The most queued response calls (a server list can answer thousands of
/// servers); later ones are dropped and counted.
const MAX_RESPONSE_CALLS: usize = 16384;
/// The longest rule or player name kept; a longer one is cut.
const MAX_NAME: usize = 255;

// Each object is boxed: the client holds its address, which must not move
// when the vectors grow.
#[allow(clippy::vec_box)]
struct Responders {
    /// Live objects: number, guest object, kind, the object.
    live: Vec<(u64, u64, u32, Box<ResponseObject>)>,
    /// Objects the client called for the last time, freed at the next new
    /// one (the client may still be returning from that call).
    retired: Vec<Box<ResponseObject>>,
    next: u64,
    calls: VecDeque<ResponseCall>,
    dropped: u64,
}

static RESPONDERS: Mutex<Responders> =
    Mutex::new(Responders { live: Vec::new(), retired: Vec::new(), next: 1, calls: VecDeque::new(), dropped: 0 });

fn responders() -> std::sync::MutexGuard<'static, Responders> {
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

static LIST_VTBL: ListVtbl = ListVtbl { responded: list_responded, failed: list_failed, complete: list_complete };
static PING_VTBL: PingVtbl = PingVtbl { responded: ping_responded, failed: ping_failed };
static PLAYERS_VTBL: PlayersVtbl = PlayersVtbl { add: players_add, failed: players_failed, complete: players_complete };
static RULES_VTBL: RulesVtbl = RulesVtbl { responded: rules_responded, failed: rules_failed, complete: rules_complete };

/// Queue the client's call of `slot` on `this` with `payload`; the object's
/// last call retires it.
fn queue_response(this: *const ResponseObject, slot: u32, payload: Vec<u8>) {
    if this.is_null() {
        return;
    }
    // SAFETY: the client calls a method on an object new_responder gave it,
    // which stays allocated until release_responder or after its last call.
    let id = unsafe { (*this).id };
    let mut r = responders();
    let Some(i) = r.live.iter().position(|o| o.0 == id) else { return };
    let (guest, kind) = (r.live[i].1, r.live[i].2);
    if steam_abi::Responder::from_code(kind).is_some_and(|k| k.last(slot)) {
        let gone = r.live.remove(i);
        r.retired.push(gone.3);
    }
    if r.calls.len() >= MAX_RESPONSE_CALLS {
        r.dropped += 1;
        return;
    }
    r.calls.push_back(ResponseCall { id, kind, guest, slot, payload });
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
        return queue_response(this, 0, vec![0; steam_abi::client_call::SERVER_ITEM]);
    }
    // SAFETY: the client passes a gameserveritem_t, SERVER_ITEM bytes, by
    // reference for the call's length.
    let item = unsafe { core::slice::from_raw_parts(server, steam_abi::client_call::SERVER_ITEM) }.to_vec();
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
    let room = steam_abi::client_call::MAX_TEXT - p.len() - 1;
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

/// A new response object of `kind` (`steam_abi::Responder::code`) for the
/// guest's object `guest`: its number and its address, which the client
/// gets in place of the guest's. `None` for an unknown kind or past
/// [`MAX_RESPONDERS`].
pub fn new_responder(kind: u32, guest: u64) -> Option<(u64, u64)> {
    let vtable = match steam_abi::Responder::from_code(kind)? {
        steam_abi::Responder::List => &LIST_VTBL as *const ListVtbl as usize,
        steam_abi::Responder::Ping => &PING_VTBL as *const PingVtbl as usize,
        steam_abi::Responder::Players => &PLAYERS_VTBL as *const PlayersVtbl as usize,
        steam_abi::Responder::Rules => &RULES_VTBL as *const RulesVtbl as usize,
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
    r.calls.retain(|c| c.id != id);
    if let Some(i) = r.live.iter().position(|o| o.0 == id) {
        let gone = r.live.remove(i);
        r.retired.push(gone.3);
    }
}

/// The oldest queued response call, and how many were dropped since the
/// last call that reported a drop.
pub fn next_response_call() -> (Option<ResponseCall>, u64) {
    let mut r = responders();
    let dropped = core::mem::take(&mut r.dropped);
    (r.calls.pop_front(), dropped)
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
    fn the_callback_check_answers_yes() {
        // SAFETY: the address is callback_registered's.
        let f = unsafe { core::mem::transmute::<u64, extern "C" fn(i32) -> bool>(callback_registered_fn()) };
        assert!(f(101));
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

    #[test]
    fn warning_hooks_queue_their_messages() {
        let f = |k| {
            // SAFETY: the address is one of the hook functions.
            unsafe { core::mem::transmute::<u64, extern "C" fn(i32, *const c_char)>(warning_hook_fn(k).unwrap()) }
        };
        assert_eq!(warning_hook_fn(HOOKS), None);
        while next_hook_call().0.is_some() {}
        f(2)(1, c"low disk".as_ptr());
        f(0)(0, core::ptr::null());
        assert_eq!(next_hook_call().0, Some(HookCall { hook: 2, severity: 1, text: b"low disk".to_vec() }));
        assert_eq!(next_hook_call().0, Some(HookCall { hook: 0, severity: 0, text: Vec::new() }));
        assert_eq!(next_hook_call().0, None);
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

    /// D915: a response object's methods, called as the client calls them,
    /// queue their calls for the guest object; the last call of a query
    /// retires the object, and a release drops what is queued.
    #[test]
    fn response_objects_queue_the_clients_calls() {
        while next_response_call().0.is_some() {}
        let code = |r: steam_abi::Responder| r.code();
        let vt = |address: u64, slot: usize| {
            // SAFETY: address is a ResponseObject whose first word is its
            // vtable.
            let table = unsafe { *(address as *const usize) } as *const usize;
            // SAFETY: the vtable has at least slot + 1 function words.
            let entry = unsafe { table.add(slot) };
            // SAFETY: as above.
            unsafe { *entry }
        };
        let (list, la) = new_responder(code(steam_abi::Responder::List), 0x1_4000_5000).unwrap();
        // SAFETY: slot 0 of a list object is ServerResponded(this, request, int).
        let responded = unsafe { core::mem::transmute::<usize, extern "C" fn(u64, u64, i32)>(vt(la, 0)) };
        responded(la, 0xBEEF, 3);
        // SAFETY: slot 2 is RefreshComplete, of the same shape.
        let complete = unsafe { core::mem::transmute::<usize, extern "C" fn(u64, u64, i32)>(vt(la, 2)) };
        complete(la, 0xBEEF, 0);
        let (c, dropped) = next_response_call();
        assert_eq!(dropped, 0);
        let c = c.unwrap();
        assert_eq!((c.id, c.kind, c.guest, c.slot), (list, 1, 0x1_4000_5000, 0));
        assert_eq!(c.payload, [0xEF, 0xBE, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(next_response_call().0.unwrap().slot, 2);
        // A list object lives on after RefreshComplete: it still queues.
        responded(la, 0xBEEF, 4);
        release_responder(list);
        assert_eq!(next_response_call().0, None, "dropped by the release");

        let (players, pa) = new_responder(code(steam_abi::Responder::Players), 0x1_4000_6000).unwrap();
        // SAFETY: slot 0 of a players object is AddPlayerToList(this, name, score, time).
        let add = unsafe { core::mem::transmute::<usize, extern "C" fn(u64, *const c_char, i32, f32)>(vt(pa, 0)) };
        add(pa, c"Gordon".as_ptr(), 12, 1.5);
        // SAFETY: slot 2 is PlayersRefreshComplete(this).
        let done = unsafe { core::mem::transmute::<usize, extern "C" fn(u64)>(vt(pa, 2)) };
        done(pa);
        done(pa);
        let c = next_response_call().0.unwrap();
        assert_eq!(c.id, players);
        let mut want = 12i32.to_le_bytes().to_vec();
        want.extend(1.5f32.to_bits().to_le_bytes());
        want.extend(b"Gordon\0");
        assert_eq!(c.payload, want);
        assert_eq!(next_response_call().0.unwrap().slot, 2);
        assert_eq!(next_response_call().0, None, "retired after its last call");

        let (_, ra) = new_responder(code(steam_abi::Responder::Rules), 0x1_4000_7000).unwrap();
        // SAFETY: slot 0 of a rules object is RulesResponded(this, rule, value).
        let rule =
            unsafe { core::mem::transmute::<usize, extern "C" fn(u64, *const c_char, *const c_char)>(vt(ra, 0)) };
        rule(ra, c"map".as_ptr(), c"de_dust".as_ptr());
        assert_eq!(next_response_call().0.unwrap().payload, b"map\0de_dust\0");

        let (_, pa) = new_responder(code(steam_abi::Responder::Ping), 0x1_4000_8000).unwrap();
        let mut item = [0u8; steam_abi::client_call::SERVER_ITEM];
        item[364] = 0x42;
        // SAFETY: slot 0 of a ping object is ServerResponded(this, gameserveritem_t &).
        let ping = unsafe { core::mem::transmute::<usize, extern "C" fn(u64, *const u8)>(vt(pa, 0)) };
        ping(pa, item.as_ptr());
        let c = next_response_call().0.unwrap();
        assert_eq!((c.kind, c.payload.len(), c.payload[364]), (2, 372, 0x42));
        assert_eq!(new_responder(9, 1), None, "an unknown kind");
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
