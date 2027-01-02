//! The presenter's wire (D1031, D1032): wayland-rs's client
//! (`wayland-client` over the system libwayland-client, loaded at run time)
//! on SDL's `wl_display`, with an event queue of its own.
//!
//! What wayland-backend 0.3.17's libwayland backend does with foreign
//! objects, read in its source (`src/sys/client_impl/mod.rs`, D1032):
//! - `Backend::from_foreign_display` makes a new `wl_event_queue` and
//!   never disconnects the display; dropping the backend destroys only the
//!   proxies it made and its queue.
//! - Its dispatch and reads name only that queue
//!   (`wl_display_dispatch_queue_pending`, `wl_display_prepare_read_queue`);
//!   events its reads take off the socket for SDL's objects stay queued on
//!   SDL's default queue, which SDL's pump dispatches.
//! - `ObjectId::from_ptr` on a proxy it does not manage (SDL's `wl_surface`)
//!   only reads the proxy's class, id and listener; it sets no listener and
//!   no queue, and the proxy is never destroyed through it.
//! - A request that makes an object (`wl_surface.frame`) is sent through a
//!   proxy wrapper set on its queue (`send_request`), so the frame
//!   callbacks are the presenter's, never SDL's (D1034).
//! - `ReadEventsGuard::read` also dispatches the queue it was made on. An
//!   event that destroys its object (`wl_callback.done`) panics there when
//!   another thread's `destroy_object` came between the event's delivery and
//!   that destruction (`destroy_object_inner`, "NULL user data on object").
//!   So a link's own queue is dispatched under its owner's lock only, and
//!   the reads outside it are made on a second queue ([`Link::prepare_read`]).

use std::ffi::c_void;
use std::os::fd::BorrowedFd;
use std::ptr::NonNull;

use wayland_client::backend::{Backend, ObjectId, ReadEventsGuard, WaylandError};
use wayland_client::protocol::{wl_buffer, wl_callback, wl_registry, wl_shm, wl_shm_pool, wl_surface};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};

use super::{Damage, Wire};

/// What the presenter's queue delivers.
#[derive(Debug, Default)]
pub(crate) struct Events {
    /// The `wl_shm` global's name and version.
    shm: Option<(u32, u32)>,
    argb: bool,
    xrgb: bool,
    /// The keys of buffers the compositor released.
    released: Vec<u64>,
    /// The keys of frame callbacks done.
    done: Vec<u64>,
    /// The compositor has `wp_fifo_manager_v1`.
    fifo: bool,
    /// It is gamescope.
    gamescope: bool,
}

/// SDL's connection with an event queue of its own: what frame callbacks
/// need (D1034, D1089).
#[derive(Debug)]
pub(crate) struct Link {
    conn: Connection,
    queue: EventQueue<Events>,
    qh: QueueHandle<Events>,
    events: Events,
    /// The same display with a queue that has no objects, for the reads made
    /// outside the lock that guards the link.
    reads: Connection,
}

/// The link and `wl_shm`, for the process (D1031).
#[derive(Debug)]
pub(crate) struct Wayland {
    link: Link,
    shm: wl_shm::WlShm,
}

fn failed(what: &str, e: impl std::fmt::Display) -> String {
    format!("wl_shm presenter: {what}: {e}")
}

impl Link {
    /// A new queue on `display`; asks the compositor nothing.
    ///
    /// # Safety
    ///
    /// `display` is SDL's live `wl_display`, and stays live while this
    /// value exists (the owner drops it before SDL's video quits).
    pub(crate) unsafe fn open(display: NonNull<c_void>) -> Result<Link, String> {
        if !wayland_sys::client::is_lib_available() {
            return Err("wl_shm presenter: libwayland-client could not be loaded".into());
        }
        // SAFETY: the caller's contract: a live `wl_display` that outlives
        // the backend. A foreign display's backend never disconnects it
        // (module documentation).
        let backend = unsafe { Backend::from_foreign_display(display.as_ptr().cast()) };
        // SAFETY: as above.
        let reads = unsafe { Backend::from_foreign_display(display.as_ptr().cast()) };
        let conn = Connection::from_backend(backend);
        let queue = conn.new_event_queue::<Events>();
        let qh = queue.handle();
        Ok(Link { conn, queue, qh, events: Events::default(), reads: Connection::from_backend(reads) })
    }

    /// [`Wire::surface`].
    ///
    /// # Safety
    ///
    /// As there.
    pub(crate) unsafe fn surface(&self, ptr: NonNull<c_void>) -> Result<wl_surface::WlSurface, String> {
        // SAFETY: the caller's contract: `ptr` is SDL's live `wl_surface`
        // proxy on this display. `from_ptr` checks its class and takes no
        // ownership of it (module documentation).
        let id = unsafe { ObjectId::from_ptr(wl_surface::WlSurface::interface(), ptr.as_ptr().cast()) }
            .map_err(|_| "wl_shm presenter: SDL's window surface is not a wl_surface".to_string())?;
        wl_surface::WlSurface::from_id(&self.conn, id).map_err(|e| failed("SDL's wl_surface", e))
    }

    /// Whether the compositor has `wp_fifo_v1` (D1090): a registry of its
    /// own, in one roundtrip.
    pub(crate) fn has_fifo(&mut self) -> Result<bool, String> {
        let _registry = self.conn.display().get_registry(&self.qh, ());
        self.queue.roundtrip(&mut self.events).map_err(|e| failed("the registry's roundtrip", e))?;
        Ok(self.events.fifo)
    }

    /// [`Wire::frame`].
    pub(crate) fn frame(&self, surface: &wl_surface::WlSurface, key: u64) -> wl_callback::WlCallback {
        surface.frame(&self.qh, key)
    }

    /// [`Wire::drop_callback`].
    pub(crate) fn drop_callback(&self, callback: &wl_callback::WlCallback) {
        // A callback already done is no longer known: nothing to do then.
        let _ = self.conn.backend().destroy_object(&callback.id());
    }

    /// [`Wire::flush`].
    pub(crate) fn flush(&self) -> Result<(), String> {
        match self.conn.flush() {
            // A full socket: SDL's next pump flushes the rest.
            Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(()),
            r => r.map_err(|e| failed("the connection", e)),
        }
    }

    fn dispatch_pending(&mut self) -> Result<(), String> {
        self.queue.dispatch_pending(&mut self.events).map(|_| ()).map_err(|e| failed("the connection", e))
    }

    /// Run the events already read; the keys of done frame callbacks.
    pub(crate) fn done(&mut self) -> Result<Vec<u64>, String> {
        self.dispatch_pending()?;
        Ok(std::mem::take(&mut self.events.done))
    }

    /// Announce a read of the socket, to wait for it and read without the
    /// link; `None` when there are events to run first. The read queues the
    /// link's events and runs none of them: [`Link::done`] does.
    pub(crate) fn prepare_read(&self) -> Option<ReadEventsGuard> {
        // Held until the other is made: nobody can read in between, so no
        // event comes that this look at the queue misses.
        let _none_queued = self.queue.prepare_read()?;
        self.reads.prepare_read()
    }
}

impl Wayland {
    /// The wire on `display`: a registry on the presenter's queue, then
    /// `wl_shm` (version 2 at most) and its formats, in two roundtrips.
    ///
    /// # Safety
    ///
    /// As for [`Link::open`].
    pub(crate) unsafe fn open(display: NonNull<c_void>) -> Result<Wayland, String> {
        // SAFETY: the caller's contract, passed on.
        let mut link = unsafe { Link::open(display) }?;
        let Link { conn, queue, qh, events, .. } = &mut link;
        let registry = conn.display().get_registry(qh, ());
        queue.roundtrip(events).map_err(|e| failed("the registry's roundtrip", e))?;
        let Some((name, version)) = events.shm else {
            return Err("wl_shm presenter: the compositor has no wl_shm global".into());
        };
        let shm: wl_shm::WlShm = registry.bind(name, version.min(2), qh, ());
        queue.roundtrip(events).map_err(|e| failed("wl_shm's roundtrip", e))?;
        if !(events.argb && events.xrgb) {
            return Err(
                "wl_shm presenter: the compositor announced no argb8888 or xrgb8888, which wl_shm requires".into()
            );
        }
        Ok(Wayland { link, shm })
    }

    /// The connection whose queue has the releases and the frame callbacks.
    pub(crate) fn connection(&self) -> Connection {
        self.link.conn.clone()
    }
}

impl Wire for Wayland {
    type Surface = wl_surface::WlSurface;
    type Pool = wl_shm_pool::WlShmPool;
    type Buffer = wl_buffer::WlBuffer;
    type Callback = wl_callback::WlCallback;

    unsafe fn surface(&mut self, ptr: NonNull<c_void>) -> Result<Self::Surface, String> {
        // SAFETY: the caller's contract, passed on.
        unsafe { self.link.surface(ptr) }
    }

    fn version(&self, surface: &Self::Surface) -> u32 {
        surface.version()
    }

    fn pool(&mut self, fd: BorrowedFd<'_>, size: i32) -> Self::Pool {
        self.shm.create_pool(fd, size, &self.link.qh, ())
    }

    fn buffer(&mut self, pool: &Self::Pool, width: i32, height: i32, alpha: bool, key: u64) -> Self::Buffer {
        let format = if alpha { wl_shm::Format::Argb8888 } else { wl_shm::Format::Xrgb8888 };
        pool.create_buffer(0, width, height, width * 4, format, &self.link.qh, key)
    }

    fn destroy_buffer(&mut self, buffer: Self::Buffer) {
        buffer.destroy();
    }

    fn destroy_pool(&mut self, pool: Self::Pool) {
        pool.destroy();
    }

    fn frame(&mut self, surface: &Self::Surface, key: u64) -> Self::Callback {
        self.link.frame(surface, key)
    }

    fn drop_callback(&mut self, callback: Self::Callback) {
        self.link.drop_callback(&callback);
    }

    fn commit(&mut self, surface: &Self::Surface, buffer: &Self::Buffer, damage: Damage) {
        surface.attach(Some(buffer), 0, 0);
        match damage {
            Damage::Buffer(r) => surface.damage_buffer(r.x0, r.y0, r.x1 - r.x0, r.y1 - r.y0),
            Damage::Everything => surface.damage(0, 0, i32::MAX, i32::MAX),
        }
        surface.commit();
    }

    fn flush(&mut self) -> Result<(), String> {
        self.link.flush()
    }

    fn dispatch(&mut self, released: &mut Vec<u64>, done: &mut Vec<u64>) -> Result<(), String> {
        let r = self.link.dispatch_pending();
        released.append(&mut self.link.events.released);
        done.append(&mut self.link.events.done);
        r
    }

    fn reads_once(&self) -> bool {
        self.link.events.gamescope
    }

    fn close(&mut self) {
        if self.shm.version() >= 2 {
            self.shm.release();
        }
        let _ = self.flush();
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for Events {
    fn event(
        e: &mut Self,
        _: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global { name, interface, version } = event else { return };
        match interface.as_str() {
            "wl_shm" if e.shm.is_none() => e.shm = Some((name, version)),
            "wp_fifo_manager_v1" => e.fifo = true,
            i if i.starts_with("gamescope_") => e.gamescope = true,
            _ => {}
        }
    }
}

impl Dispatch<wl_shm::WlShm, ()> for Events {
    fn event(e: &mut Self, _: &wl_shm::WlShm, event: wl_shm::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_shm::Event::Format { format: WEnum::Value(f) } = event {
            match f {
                wl_shm::Format::Argb8888 => e.argb = true,
                wl_shm::Format::Xrgb8888 => e.xrgb = true,
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_shm_pool::WlShmPool, ()> for Events {
    fn event(
        _: &mut Self,
        _: &wl_shm_pool::WlShmPool,
        _: wl_shm_pool::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // wl_shm_pool has no events.
    }
}

impl Dispatch<wl_buffer::WlBuffer, u64> for Events {
    fn event(
        e: &mut Self,
        _: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        key: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            e.released.push(*key);
        }
    }
}

impl Dispatch<wl_callback::WlCallback, u64> for Events {
    fn event(
        e: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        key: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            e.done.push(*key);
        }
    }
}
