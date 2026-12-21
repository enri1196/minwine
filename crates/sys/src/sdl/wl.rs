//! libwayland-client as SDL loaded it (D947, D1028): its functions looked
//! up with `dlsym` (no crate dependency) and the C layouts of
//! `wl_message` and `wl_interface`, for the code that talks to the
//! compositor on SDL's own `wl_display` through a private event queue:
//! KDE's output order ([`super::output_order`]) and the wl_shm presenter
//! of GDI frames.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::OnceLock;

/// `struct wl_message`.
#[repr(C)]
pub(super) struct Message {
    pub(super) name: *const c_char,
    pub(super) signature: *const c_char,
    pub(super) types: *const *const Interface,
}

/// `struct wl_interface`.
#[repr(C)]
pub(super) struct Interface {
    pub(super) name: *const c_char,
    pub(super) version: c_int,
    pub(super) method_count: c_int,
    pub(super) methods: *const Message,
    pub(super) event_count: c_int,
    pub(super) events: *const Message,
}

/// Constant C data shared with libwayland, which only reads it.
#[repr(transparent)]
pub(super) struct Shared<T>(pub(super) T);

// SAFETY: the wrapped values are never written; their pointers lead to
// other such statics and to string literals.
unsafe impl<T> Sync for Shared<T> {}

pub(super) static NO_TYPES: Shared<[*const Interface; 1]> = Shared([std::ptr::null()]);

/// `WL_MARSHAL_FLAG_DESTROY`.
pub(super) const MARSHAL_DESTROY: u32 = 1;
/// `wl_display.get_registry`'s opcode.
pub(super) const GET_REGISTRY: u32 = 1;
/// `wl_registry.bind`'s opcode.
pub(super) const BIND: u32 = 0;

type CreateQueue = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type CreateWrapper = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type ProxyFn = unsafe extern "C" fn(*mut c_void);
type SetQueue = unsafe extern "C" fn(*mut c_void, *mut c_void);
type MarshalFlags = unsafe extern "C" fn(*mut c_void, u32, *const Interface, u32, u32, ...) -> *mut c_void;
type AddListener = unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void) -> c_int;
type RoundtripQueue = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
type GetVersion = unsafe extern "C" fn(*mut c_void) -> u32;
type DisplayFn = unsafe extern "C" fn(*mut c_void) -> c_int;
type ProtocolError = unsafe extern "C" fn(*mut c_void, *mut *const Interface, *mut u32) -> u32;

/// The libwayland-client functions and interfaces minwine uses.
pub(super) struct Wl {
    pub(super) create_queue: CreateQueue,
    pub(super) create_wrapper: CreateWrapper,
    pub(super) wrapper_destroy: ProxyFn,
    pub(super) set_queue: SetQueue,
    pub(super) marshal_flags: MarshalFlags,
    pub(super) add_listener: AddListener,
    pub(super) roundtrip_queue: RoundtripQueue,
    pub(super) proxy_destroy: ProxyFn,
    pub(super) get_version: GetVersion,
    pub(super) queue_destroy: ProxyFn,
    /// `wl_display_dispatch_queue_pending`: the events already read for a
    /// queue, without reading the socket.
    #[allow(dead_code)] // The wl_shm presenter's (D1028, slice S3).
    pub(super) dispatch_queue_pending: RoundtripQueue,
    /// `wl_display_flush`.
    #[allow(dead_code)] // The wl_shm presenter's (D1028, slice S3).
    pub(super) flush: DisplayFn,
    /// `wl_display_get_error`: the connection's last error, 0 while it is
    /// usable.
    #[allow(dead_code)] // The wl_shm presenter's (D1028, slice S3).
    pub(super) get_error: DisplayFn,
    /// `wl_display_get_protocol_error`: the code, interface and object id
    /// of a protocol error.
    #[allow(dead_code)] // The wl_shm presenter's (D1028, slice S3).
    pub(super) get_protocol_error: ProtocolError,
    /// `&wl_registry_interface`.
    pub(super) registry_interface: usize,
    /// `&wl_output_interface`.
    pub(super) output_interface: usize,
    /// `&wl_shm_interface`.
    #[allow(dead_code)] // The wl_shm presenter's (D1028, slice S3).
    pub(super) shm_interface: usize,
    /// `&wl_shm_pool_interface`.
    #[allow(dead_code)] // The wl_shm presenter's (D1028, slice S3).
    pub(super) shm_pool_interface: usize,
    /// `&wl_buffer_interface`.
    #[allow(dead_code)] // The wl_shm presenter's (D1028, slice S3).
    pub(super) buffer_interface: usize,
}

fn symbol(handle: *mut c_void, name: &CStr) -> Option<*mut c_void> {
    // SAFETY: a live library handle and a NUL-terminated name.
    let p = unsafe { libc::dlsym(handle, name.as_ptr()) };
    (!p.is_null()).then_some(p)
}

macro_rules! function {
    ($handle:expr, $name:literal, $ty:ty) => {{
        let p = symbol($handle, $name)?;
        // SAFETY: libwayland-client's exported function of that name, whose
        // C signature `$ty` is.
        unsafe { std::mem::transmute::<*mut c_void, $ty>(p) }
    }};
}

/// libwayland-client, looked up once; `None` without it.
pub(super) fn library() -> Option<&'static Wl> {
    static WL: OnceLock<Option<Wl>> = OnceLock::new();
    WL.get_or_init(open).as_ref()
}

fn open() -> Option<Wl> {
    let name = c"libwayland-client.so.0";
    // SAFETY: a constant SONAME; RTLD_NOLOAD finds the copy SDL loaded.
    let mut h = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL | libc::RTLD_NOLOAD) };
    if h.is_null() {
        // SAFETY: as above. The handle is never closed.
        h = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
    }
    if h.is_null() {
        return None;
    }
    Some(Wl {
        create_queue: function!(h, c"wl_display_create_queue", CreateQueue),
        create_wrapper: function!(h, c"wl_proxy_create_wrapper", CreateWrapper),
        wrapper_destroy: function!(h, c"wl_proxy_wrapper_destroy", ProxyFn),
        set_queue: function!(h, c"wl_proxy_set_queue", SetQueue),
        marshal_flags: function!(h, c"wl_proxy_marshal_flags", MarshalFlags),
        add_listener: function!(h, c"wl_proxy_add_listener", AddListener),
        roundtrip_queue: function!(h, c"wl_display_roundtrip_queue", RoundtripQueue),
        proxy_destroy: function!(h, c"wl_proxy_destroy", ProxyFn),
        get_version: function!(h, c"wl_proxy_get_version", GetVersion),
        queue_destroy: function!(h, c"wl_event_queue_destroy", ProxyFn),
        dispatch_queue_pending: function!(h, c"wl_display_dispatch_queue_pending", RoundtripQueue),
        flush: function!(h, c"wl_display_flush", DisplayFn),
        get_error: function!(h, c"wl_display_get_error", DisplayFn),
        get_protocol_error: function!(h, c"wl_display_get_protocol_error", ProtocolError),
        registry_interface: symbol(h, c"wl_registry_interface")? as usize,
        output_interface: symbol(h, c"wl_output_interface")? as usize,
        shm_interface: symbol(h, c"wl_shm_interface")? as usize,
        shm_pool_interface: symbol(h, c"wl_shm_pool_interface")? as usize,
        buffer_interface: symbol(h, c"wl_buffer_interface")? as usize,
    })
}
