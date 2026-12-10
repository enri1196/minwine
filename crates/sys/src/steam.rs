//! The user's Linux Steam client library for `steamclient64.dll` (M11,
//! D787).
//!
//! - [`Client::open`]: `steamclient.so`, opened with `dlopen` once and kept
//!   for the process's life, after `SteamAppId` is set in the host
//!   environment: the library reads it while it loads (D787 §2, probe r9).
//! - [`Client::create_interface`], [`Client::is_known_interface`],
//!   [`Client::release_thread_local_memory`],
//!   [`Client::notify_missing_interface`]: its C exports.
//! - [`call_method`]: one generic System V caller per number of integer
//!   arguments, through a client object's vtable slot. There is no
//!   per-method code; the `steam` crate checks each call against the
//!   generated table first.
//! - [`callback_registered`]: the host function passed in place of the
//!   game's "is this callback registered?" function (D787 §6).
//!
//! The arguments are the guest's own values, pointers included: the guest
//! runs in the host's address space (D89). A bad pointer that reaches the
//! client faults in host code, which ends the process, as for Vulkan (D761,
//! an exception to invariant 2); [`running`] records the method on the
//! thread so that the fault handler names it first.

use core::ffi::{CStr, c_char, c_void};
use std::cell::Cell;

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

/// The host client library's exports this bridge calls.
#[derive(Debug)]
pub struct Client {
    create_interface: usize,
    is_known_interface: usize,
    release_thread_local_memory: usize,
    notify_missing_interface: usize,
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
    pub fn open(path: &CStr, app_id: Option<u32>) -> Result<Client, OpenError> {
        set_app_id(app_id);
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

/// Calls slot `slot` of `object` as `extern "C" fn(this, args[0], ..) -> u64`.
macro_rules! shape {
    ($object:ident, $slot:ident, $args:ident; $($i:literal)*) => {{
        type Shape = unsafe extern "C" fn(u64, $(int_arg!($i),)*) -> u64;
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
        // arguments after `this`, in this order; 32-bit and bool
        // parameters read the low part of their register or stack slot,
        // and the steam crate masks the result by its return kind.
        let g = unsafe { core::mem::transmute::<usize, Shape>(f) };
        // SAFETY: as above.
        unsafe { g($object, $($args[$i],)*) }
    }};
}

/// Calls the Linux method at `slot` of `object` with `args` after `this`.
/// `None` for more than 14 arguments. The caller (the `steam` crate) only
/// passes objects the client returned and slots and argument counts from
/// the generated table.
pub fn call_method(object: u64, slot: u16, args: &[u64]) -> Option<u64> {
    if object == 0 {
        return None;
    }
    Some(match args.len() {
        0 => shape!(object, slot, args;),
        1 => shape!(object, slot, args; 0),
        2 => shape!(object, slot, args; 0 1),
        3 => shape!(object, slot, args; 0 1 2),
        4 => shape!(object, slot, args; 0 1 2 3),
        5 => shape!(object, slot, args; 0 1 2 3 4),
        6 => shape!(object, slot, args; 0 1 2 3 4 5),
        7 => shape!(object, slot, args; 0 1 2 3 4 5 6),
        8 => shape!(object, slot, args; 0 1 2 3 4 5 6 7),
        9 => shape!(object, slot, args; 0 1 2 3 4 5 6 7 8),
        10 => shape!(object, slot, args; 0 1 2 3 4 5 6 7 8 9),
        11 => shape!(object, slot, args; 0 1 2 3 4 5 6 7 8 9 10),
        12 => shape!(object, slot, args; 0 1 2 3 4 5 6 7 8 9 10 11),
        13 => shape!(object, slot, args; 0 1 2 3 4 5 6 7 8 9 10 11 12),
        14 => shape!(object, slot, args; 0 1 2 3 4 5 6 7 8 9 10 11 12 13),
        _ => return None,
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
    fn a_missing_library_is_a_load_error() {
        // `load`, not `open`: the test process's environment stays as it is.
        let r = Client::load(c"/nonexistent/minwine-steamclient.so");
        assert!(matches!(r, Err(OpenError::Load(_))));
    }
}
