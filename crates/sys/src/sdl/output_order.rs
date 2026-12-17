//! KDE's primary output (D947): KWin announces the order of its outputs
//! through `kde_output_order_v1`, the first being the user's primary. SDL
//! has no such notion on Wayland (its primary is GNOME's DBus answer or a
//! guess), so the order is read here on SDL's own `wl_display`.
//!
//! libwayland-client is the one SDL loaded (no crate dependency): its
//! functions are looked up with `dlsym`. Everything runs on a private event
//! queue, so SDL's own queue is never dispatched here, and only on the SDL
//! owner thread ([`super::Owner::displays`]). The binding is made per query
//! and torn down before it returns: displays are enumerated only at start
//! and on display events, and KWin sends the whole list on every bind, so
//! no state outlives a query. Any failure (no library, no registry, a
//! failed roundtrip) answers `None`; a compositor without the global, or
//! one that sends no `done`, answers its outputs without an order.
//!
//! The protocol's description says regular clients must not use it; it is
//! read only, and it is the only source of KDE's primary on Wayland (D947).
//! The `wl_output` names and descriptions read with it also match XWayland's
//! primary output to SDL's display ([`super::xwayland`], D950).

use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::OnceLock;

/// `kde_output_order_v1`'s events as they arrive: `output` events build a
/// list, `done` completes it, and the next `output` starts a new one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Order {
    building: Vec<String>,
    done: Option<Vec<String>>,
}

impl Order {
    /// An `output` event: the next name of the list being built.
    pub(crate) fn output(&mut self, name: String) {
        self.building.push(name);
    }

    /// A `done` event: the list built so far is the order.
    pub(crate) fn done(&mut self) {
        self.done = Some(std::mem::take(&mut self.building));
    }

    /// The last completed list, if one was.
    pub(crate) fn complete(&self) -> Option<&[String]> {
        self.done.as_deref()
    }
}

/// One `wl_output` as the compositor describes it: its name (the
/// connector on KWin), its description (SDL's display name) and position.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct OutputInfo {
    pub name: String,
    pub description: String,
    pub x: i32,
    pub y: i32,
}

/// What the compositor announced.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Announced {
    /// The output names, the primary first; `None` without
    /// `kde_output_order_v1` or its `done`.
    pub order: Option<Vec<String>>,
    pub outputs: Vec<OutputInfo>,
}

/// Which of SDL's `displays` (name, logical x, y) is the output named
/// `primary`: the one whose name is that output's description, the
/// position deciding between equal descriptions (two identical monitors);
/// else the one whose name has `primary` as a word (a description naming
/// its connector). `None` unless exactly one display matches.
pub(crate) fn primary_index(displays: &[(&str, i32, i32)], outputs: &[OutputInfo], primary: &str) -> Option<usize> {
    let one = |v: &[usize]| if let [i] = v[..] { Some(i) } else { None };
    if let Some(o) = outputs.iter().find(|o| o.name == primary) {
        let described: Vec<usize> = (0..displays.len()).filter(|&i| displays[i].0 == o.description).collect();
        if let Some(i) = one(&described) {
            return Some(i);
        }
        let pool = if described.is_empty() { (0..displays.len()).collect() } else { described };
        let placed: Vec<usize> = pool.into_iter().filter(|&i| (displays[i].1, displays[i].2) == (o.x, o.y)).collect();
        if let Some(i) = one(&placed) {
            return Some(i);
        }
    }
    let word = |name: &str| {
        name.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ',')).any(|w| !w.is_empty() && w == primary)
    };
    one(&(0..displays.len()).filter(|&i| word(displays[i].0)).collect::<Vec<_>>())
}

/// `struct wl_message`.
#[repr(C)]
struct Message {
    name: *const c_char,
    signature: *const c_char,
    types: *const *const Interface,
}

/// `struct wl_interface`.
#[repr(C)]
struct Interface {
    name: *const c_char,
    version: c_int,
    method_count: c_int,
    methods: *const Message,
    event_count: c_int,
    events: *const Message,
}

/// Constant C data shared with libwayland, which only reads it.
#[repr(transparent)]
struct Shared<T>(T);

// SAFETY: the wrapped values are never written; their pointers lead to
// other such statics and to string literals.
unsafe impl<T> Sync for Shared<T> {}

static NO_TYPES: Shared<[*const Interface; 1]> = Shared([std::ptr::null()]);

static ORDER_REQUESTS: Shared<[Message; 1]> =
    Shared([Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: (&raw const NO_TYPES.0).cast() }]);

static ORDER_EVENTS: Shared<[Message; 2]> = Shared([
    Message { name: c"output".as_ptr(), signature: c"s".as_ptr(), types: (&raw const NO_TYPES.0).cast() },
    Message { name: c"done".as_ptr(), signature: c"".as_ptr(), types: (&raw const NO_TYPES.0).cast() },
]);

/// `kde_output_order_v1`, version 1, from its XML (plasma-wayland-protocols).
static ORDER_INTERFACE: Shared<Interface> = Shared(Interface {
    name: c"kde_output_order_v1".as_ptr(),
    version: 1,
    method_count: 1,
    methods: (&raw const ORDER_REQUESTS.0).cast(),
    event_count: 2,
    events: (&raw const ORDER_EVENTS.0).cast(),
});

/// `WL_MARSHAL_FLAG_DESTROY`.
const MARSHAL_DESTROY: u32 = 1;
/// `wl_display.get_registry`'s opcode.
const GET_REGISTRY: u32 = 1;
/// `wl_registry.bind`'s opcode.
const BIND: u32 = 0;
/// The destructor's opcode of both `kde_output_order_v1.destroy` and
/// `wl_output.release`.
const DESTROY: u32 = 0;
/// `wl_output`'s version with `name` and `description`.
const OUTPUT_VERSION: u32 = 4;

type CreateQueue = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type CreateWrapper = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type ProxyFn = unsafe extern "C" fn(*mut c_void);
type SetQueue = unsafe extern "C" fn(*mut c_void, *mut c_void);
type MarshalFlags = unsafe extern "C" fn(*mut c_void, u32, *const Interface, u32, u32, ...) -> *mut c_void;
type AddListener = unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void) -> c_int;
type RoundtripQueue = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
type GetVersion = unsafe extern "C" fn(*mut c_void) -> u32;

/// The libwayland-client functions and interfaces used here.
struct Wl {
    create_queue: CreateQueue,
    create_wrapper: CreateWrapper,
    wrapper_destroy: ProxyFn,
    set_queue: SetQueue,
    marshal_flags: MarshalFlags,
    add_listener: AddListener,
    roundtrip_queue: RoundtripQueue,
    proxy_destroy: ProxyFn,
    get_version: GetVersion,
    queue_destroy: ProxyFn,
    /// `&wl_registry_interface`.
    registry_interface: usize,
    /// `&wl_output_interface`.
    output_interface: usize,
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
fn library() -> Option<&'static Wl> {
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
        registry_interface: symbol(h, c"wl_registry_interface")? as usize,
        output_interface: symbol(h, c"wl_output_interface")? as usize,
    })
}

/// An owned copy of a C string from an event; empty for NULL.
fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: libwayland passes a NUL-terminated string alive for the call.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// A global the registry advertised: its name, interface and version.
type Global = (u32, String, u32);

#[repr(C)]
struct RegistryListener {
    global: extern "C" fn(*mut c_void, *mut c_void, u32, *const c_char, u32),
    global_remove: extern "C" fn(*mut c_void, *mut c_void, u32),
}

extern "C" fn registry_global(data: *mut c_void, _: *mut c_void, name: u32, interface: *const c_char, version: u32) {
    // SAFETY: `data` is the `Vec<Global>` `with_registry` gave the listener;
    // it outlives the registry's events and nothing else borrows it while
    // the queue is dispatched.
    let globals = unsafe { &mut *data.cast::<Vec<Global>>() };
    globals.push((name, text(interface), version));
}

extern "C" fn registry_global_remove(_: *mut c_void, _: *mut c_void, _: u32) {}

static REGISTRY_LISTENER: RegistryListener =
    RegistryListener { global: registry_global, global_remove: registry_global_remove };

#[repr(C)]
struct OrderListener {
    output: extern "C" fn(*mut c_void, *mut c_void, *const c_char),
    done: extern "C" fn(*mut c_void, *mut c_void),
}

extern "C" fn order_output(data: *mut c_void, _: *mut c_void, name: *const c_char) {
    // SAFETY: `data` is the `Order` `with_registry` gave the listener; it
    // outlives the proxy's events and nothing else borrows it meanwhile.
    let order = unsafe { &mut *data.cast::<Order>() };
    order.output(text(name));
}

extern "C" fn order_done(data: *mut c_void, _: *mut c_void) {
    // SAFETY: as in `order_output`.
    let order = unsafe { &mut *data.cast::<Order>() };
    order.done();
}

static ORDER_LISTENER: OrderListener = OrderListener { output: order_output, done: order_done };

/// `wl_output_listener` up to version 4.
#[repr(C)]
struct OutputListener {
    geometry: extern "C" fn(*mut c_void, *mut c_void, i32, i32, i32, i32, i32, *const c_char, *const c_char, i32),
    mode: extern "C" fn(*mut c_void, *mut c_void, u32, i32, i32, i32),
    done: extern "C" fn(*mut c_void, *mut c_void),
    scale: extern "C" fn(*mut c_void, *mut c_void, i32),
    name: extern "C" fn(*mut c_void, *mut c_void, *const c_char),
    description: extern "C" fn(*mut c_void, *mut c_void, *const c_char),
}

/// The `OutputInfo` an output's listener was given.
fn output_info<'a>(data: *mut c_void) -> &'a mut OutputInfo {
    // SAFETY: `data` is one of the boxed `OutputInfo`s `with_registry` gave
    // the listeners; each outlives its proxy's events and nothing else
    // borrows it while the queue is dispatched.
    unsafe { &mut *data.cast::<OutputInfo>() }
}

#[allow(clippy::too_many_arguments)]
extern "C" fn output_geometry(
    data: *mut c_void,
    _: *mut c_void,
    x: i32,
    y: i32,
    _: i32,
    _: i32,
    _: i32,
    _: *const c_char,
    _: *const c_char,
    _: i32,
) {
    let o = output_info(data);
    (o.x, o.y) = (x, y);
}

extern "C" fn output_mode(_: *mut c_void, _: *mut c_void, _: u32, _: i32, _: i32, _: i32) {}

extern "C" fn output_done(_: *mut c_void, _: *mut c_void) {}

extern "C" fn output_scale(_: *mut c_void, _: *mut c_void, _: i32) {}

extern "C" fn output_name(data: *mut c_void, _: *mut c_void, name: *const c_char) {
    output_info(data).name = text(name);
}

extern "C" fn output_description(data: *mut c_void, _: *mut c_void, description: *const c_char) {
    output_info(data).description = text(description);
}

static OUTPUT_LISTENER: OutputListener = OutputListener {
    geometry: output_geometry,
    mode: output_mode,
    done: output_done,
    scale: output_scale,
    name: output_name,
    description: output_description,
};

/// The `wl_output`s of `display` (SDL's `wl_display`) and the order KWin
/// announces, if it does; `None` when they cannot be read. Call it on the
/// thread that owns SDL's video.
pub(crate) fn query(display: *mut c_void) -> Option<Announced> {
    if display.is_null() {
        return None;
    }
    let wl = library()?;
    // SAFETY: `display` is SDL's live connection.
    let queue = unsafe { (wl.create_queue)(display) };
    if queue.is_null() {
        return None;
    }
    let r = with_queue(wl, display, queue);
    // SAFETY: `with_queue` destroyed every proxy it put on the queue.
    unsafe { (wl.queue_destroy)(queue) };
    r
}

fn with_queue(wl: &Wl, display: *mut c_void, queue: *mut c_void) -> Option<Announced> {
    // SAFETY: SDL's live display; the wrapper only routes our requests.
    let wrapper = unsafe { (wl.create_wrapper)(display) };
    if wrapper.is_null() {
        return None;
    }
    // SAFETY: a live wrapper and our live queue.
    unsafe { (wl.set_queue)(wrapper, queue) };
    // SAFETY: a live wrapper.
    let version = unsafe { (wl.get_version)(wrapper) };
    // SAFETY: wl_display.get_registry (`n`) on the wrapper: the registry is
    // created on our queue.
    let registry = unsafe {
        (wl.marshal_flags)(
            wrapper,
            GET_REGISTRY,
            wl.registry_interface as *const Interface,
            version,
            0,
            std::ptr::null_mut::<c_void>(),
        )
    };
    // SAFETY: the wrapper is no longer used; the registry keeps the queue.
    unsafe { (wl.wrapper_destroy)(wrapper) };
    if registry.is_null() {
        return None;
    }
    let r = with_registry(wl, display, queue, registry);
    // SAFETY: the registry is ours and its events are no longer read.
    unsafe { (wl.proxy_destroy)(registry) };
    r
}

/// Bind `interface` (`name`, its C name) at `version` from global `global`.
fn bind(wl: &Wl, registry: *mut c_void, global: u32, interface: usize, name: &CStr, version: u32) -> *mut c_void {
    // SAFETY: wl_registry.bind (`usun`) of an advertised global at a
    // version it supports; the proxy inherits the registry's queue.
    unsafe {
        (wl.marshal_flags)(
            registry,
            BIND,
            interface as *const Interface,
            version,
            0,
            global,
            name.as_ptr(),
            version,
            std::ptr::null_mut::<c_void>(),
        )
    }
}

fn with_registry(wl: &Wl, display: *mut c_void, queue: *mut c_void, registry: *mut c_void) -> Option<Announced> {
    let mut globals: Vec<Global> = Vec::new();
    let globals_at = (&raw mut globals).cast::<c_void>();
    // SAFETY: a live registry, a static listener of the registry's events
    // and `globals`, which outlives the registry's dispatch here.
    unsafe { (wl.add_listener)(registry, (&raw const REGISTRY_LISTENER).cast(), globals_at) };
    // SAFETY: SDL's live display and our queue.
    if unsafe { (wl.roundtrip_queue)(display, queue) } < 0 {
        return None;
    }
    let found: Vec<Global> = globals.clone();
    let order_global = found.iter().find(|g| g.1 == "kde_output_order_v1").map(|g| g.0);
    let output_globals: Vec<u32> =
        found.iter().filter(|g| g.1 == "wl_output" && g.2 >= OUTPUT_VERSION).map(|g| g.0).collect();

    let mut order = Order::default();
    let order_proxy = order_global
        .map(|g| bind(wl, registry, g, (&raw const ORDER_INTERFACE.0) as usize, c"kde_output_order_v1", 1))
        .filter(|p| !p.is_null());
    if let Some(p) = order_proxy {
        // SAFETY: a live proxy, a static listener of its events and `order`,
        // which outlives the proxy's dispatch here.
        unsafe { (wl.add_listener)(p, (&raw const ORDER_LISTENER).cast(), (&raw mut order).cast()) };
    }
    let mut infos: Vec<Box<OutputInfo>> = output_globals.iter().map(|_| Box::default()).collect();
    let mut outputs = Vec::new();
    for (&g, info) in output_globals.iter().zip(infos.iter_mut()) {
        let p = bind(wl, registry, g, wl.output_interface, c"wl_output", OUTPUT_VERSION);
        if p.is_null() {
            continue;
        }
        let at = (&raw mut **info).cast::<c_void>();
        // SAFETY: a live proxy, a static listener of its events and its own
        // boxed `OutputInfo`, which outlives the proxy's dispatch here.
        unsafe { (wl.add_listener)(p, (&raw const OUTPUT_LISTENER).cast(), at) };
        outputs.push(p);
    }
    // The outputs and KWin's list are sent on bind: one roundtrip delivers
    // them, a few at most for the list's `done`.
    let mut ok = true;
    for _ in 0..4 {
        // SAFETY: SDL's live display and our queue.
        if unsafe { (wl.roundtrip_queue)(display, queue) } < 0 {
            ok = false;
            break;
        }
        if order_proxy.is_none() || order.complete().is_some() {
            break;
        }
    }
    for p in outputs {
        // SAFETY: wl_output.release (a destructor, version 3 and later) on
        // our live proxy, which is not used again.
        unsafe { (wl.marshal_flags)(p, DESTROY, std::ptr::null(), OUTPUT_VERSION, MARSHAL_DESTROY) };
    }
    if let Some(p) = order_proxy {
        // SAFETY: kde_output_order_v1.destroy on our live proxy, not used again.
        unsafe { (wl.marshal_flags)(p, DESTROY, std::ptr::null(), 1, MARSHAL_DESTROY) };
    }
    if !ok {
        return None;
    }
    let names = order.complete().map(<[String]>::to_vec);
    Some(Announced { order: names, outputs: infos.into_iter().map(|b| *b).collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_order_is_the_list_completed_last() {
        let mut o = Order::default();
        assert_eq!(o.complete(), None, "nothing before done");
        o.output("DP-2".into());
        o.output("DP-1".into());
        assert_eq!(o.complete(), None, "a list without done is not complete");
        o.done();
        assert_eq!(o.complete(), Some(&["DP-2".to_string(), "DP-1".to_string()][..]));
        // A new list begins at the next output; the old one stands meanwhile.
        o.output("DP-1".into());
        assert_eq!(o.complete(), Some(&["DP-2".to_string(), "DP-1".to_string()][..]));
        o.output("DP-2".into());
        o.done();
        assert_eq!(o.complete(), Some(&["DP-1".to_string(), "DP-2".to_string()][..]));
        // An empty list is complete and names no primary.
        o.done();
        assert_eq!(o.complete(), Some(&[][..]));
    }

    fn info(name: &str, description: &str, x: i32, y: i32) -> OutputInfo {
        OutputInfo { name: name.into(), description: description.into(), x, y }
    }

    #[test]
    fn the_primary_display_is_found_by_description_then_position_then_connector() {
        // The tester's KDE layout: a portrait output at the origin and the
        // primary to its right, 1020 lower.
        let outs = [info("HDMI-A-1", "Dell U2720Q", 0, 0), info("DP-1", "Gigabyte GBT274E", 2160, 1020)];
        let shown = [("Dell U2720Q", 0, 0), ("Gigabyte GBT274E", 2160, 1020)];
        assert_eq!(primary_index(&shown, &outs, "DP-1"), Some(1));
        assert_eq!(primary_index(&shown, &outs, "HDMI-A-1"), Some(0));
        // Two identical monitors: the position decides.
        let outs = [info("DP-1", "Same Model", 0, 0), info("DP-2", "Same Model", 2560, 0)];
        let shown = [("Same Model", 0, 0), ("Same Model", 2560, 0)];
        assert_eq!(primary_index(&shown, &outs, "DP-2"), Some(1));
        // No description known: the connector named in SDL's name.
        let shown = [("Vendor A (DP-1)", 0, 0), ("Vendor B (DP-2)", 10, 10)];
        assert_eq!(primary_index(&shown, &[], "DP-2"), Some(1));
        // Nothing matches, or two do: no answer.
        assert_eq!(primary_index(&shown, &[], "HDMI-A-1"), None);
        let shown = [("DP-2 left", 0, 0), ("DP-2 right", 10, 10)];
        assert_eq!(primary_index(&shown, &[], "DP-2"), None);
    }
}
