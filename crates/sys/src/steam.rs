//! The user's Linux Steam client library for `steamclient64.dll` (M11,
//! D787).
//!
//! - [`Client::open`]: `steamclient.so`, opened with `dlopen` once and kept
//!   for the process's life, after `SteamAppId` is set in the host
//!   environment: the library reads it while it loads (D787 §2, probe r9).
//!   The environment is recorded then, and the library's own changes to it
//!   are put back (D804, [`crate::hostenv`]).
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
//! thread so that the fault handler names it first.

use core::ffi::{CStr, c_char, c_void};
use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::Mutex;

thread_local! {
    /// The Steam method this thread's gate call runs, if any. Read by the
    /// fault handler (a const-initialized cell: no lazy initialization).
    static RUNNING: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// Runs `f`, a `MinwineSteam` call of the method `name`, with the name
/// recorded on the thread for the fault handler.
pub fn running<R>(name: &'static str, f: impl FnOnce() -> R) -> R {
    let outer = RUNNING.with(|r| r.replace(Some(name)));
    let result = f();
    RUNNING.with(|r| r.set(outer));
    result
}

/// The method [`running`] records on this thread, if any.
/// Async-signal-safe: a thread-local read.
pub(crate) fn running_method() -> Option<&'static str> {
    RUNNING.with(Cell::get)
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
    /// own switch) and the environment is recorded ([`crate::hostenv::keep`]):
    /// whatever the library changes in it is put back after each of its
    /// calls (D804).
    ///
    /// Launched by Steam as its compatibility tool (`MINWINE_STEAM_LAUNCH=1`,
    /// D814), the layer stays as Steam's launch environment set it: Steam's
    /// shader pre-caching records into the game's own shader folder, as
    /// under Proton. The environment is still recorded and put back.
    pub fn open(path: &CStr, app_id: Option<u32>) -> Result<Client, OpenError> {
        set_app_id(app_id);
        if std::env::var_os("MINWINE_STEAM_LAUNCH").is_none_or(|v| v != "1") {
            // SAFETY: both strings are NUL-terminated; run as set_app_id,
            // before the library and its threads exist.
            unsafe { libc::setenv(c"DISABLE_VK_LAYER_VALVE_steam_fossilize_1".as_ptr(), c"1".as_ptr(), 1) };
        }
        crate::hostenv::keep();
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
        let m = nt_types::steam::LinuxCallbackMsg::read_from(&msg).expect("24 bytes hold the 20");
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
    fn the_running_method_is_recorded_per_call() {
        assert_eq!(running_method(), None);
        running("SteamUser023::GetSteamID", || {
            assert_eq!(running_method(), Some("SteamUser023::GetSteamID"));
            std::thread::spawn(|| assert_eq!(running_method(), None, "per thread")).join().unwrap();
        });
        assert_eq!(running_method(), None);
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
