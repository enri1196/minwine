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

use std::ffi::c_void;
use std::os::fd::BorrowedFd;
use std::ptr::NonNull;

use wayland_client::backend::{Backend, ObjectId, WaylandError};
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
}

/// The connection, the queue and `wl_shm`, for the process (D1031).
#[derive(Debug)]
pub(crate) struct Wayland {
    conn: Connection,
    queue: EventQueue<Events>,
    qh: QueueHandle<Events>,
    shm: wl_shm::WlShm,
    events: Events,
}

fn failed(what: &str, e: impl std::fmt::Display) -> String {
    format!("wl_shm presenter: {what}: {e}")
}

impl Wayland {
    /// The wire on `display`: a registry on the presenter's queue, then
    /// `wl_shm` (version 2 at most) and its formats, in two roundtrips.
    ///
    /// # Safety
    ///
    /// `display` is SDL's live `wl_display`, and stays live while this
    /// value exists (the owner drops it before SDL's video quits).
    pub(crate) unsafe fn open(display: NonNull<c_void>) -> Result<Wayland, String> {
        if !wayland_sys::client::is_lib_available() {
            return Err("wl_shm presenter: libwayland-client could not be loaded".into());
        }
        // SAFETY: the caller's contract: a live `wl_display` that outlives
        // the backend. A foreign display's backend never disconnects it
        // (module documentation).
        let backend = unsafe { Backend::from_foreign_display(display.as_ptr().cast()) };
        let conn = Connection::from_backend(backend);
        let mut queue = conn.new_event_queue::<Events>();
        let qh = queue.handle();
        let registry = conn.display().get_registry(&qh, ());
        let mut events = Events::default();
        queue.roundtrip(&mut events).map_err(|e| failed("the registry's roundtrip", e))?;
        let Some((name, version)) = events.shm else {
            return Err("wl_shm presenter: the compositor has no wl_shm global".into());
        };
        let shm: wl_shm::WlShm = registry.bind(name, version.min(2), &qh, ());
        queue.roundtrip(&mut events).map_err(|e| failed("wl_shm's roundtrip", e))?;
        if !(events.argb && events.xrgb) {
            return Err(
                "wl_shm presenter: the compositor announced no argb8888 or xrgb8888, which wl_shm requires".into()
            );
        }
        Ok(Wayland { conn, queue, qh, shm, events })
    }
}

impl Wire for Wayland {
    type Surface = wl_surface::WlSurface;
    type Pool = wl_shm_pool::WlShmPool;
    type Buffer = wl_buffer::WlBuffer;
    type Callback = wl_callback::WlCallback;

    unsafe fn surface(&mut self, ptr: NonNull<c_void>) -> Result<Self::Surface, String> {
        // SAFETY: the caller's contract: `ptr` is SDL's live `wl_surface`
        // proxy on this display. `from_ptr` checks its class and takes no
        // ownership of it (module documentation).
        let id = unsafe { ObjectId::from_ptr(wl_surface::WlSurface::interface(), ptr.as_ptr().cast()) }
            .map_err(|_| "wl_shm presenter: SDL's window surface is not a wl_surface".to_string())?;
        wl_surface::WlSurface::from_id(&self.conn, id).map_err(|e| failed("SDL's wl_surface", e))
    }

    fn version(&self, surface: &Self::Surface) -> u32 {
        surface.version()
    }

    fn pool(&mut self, fd: BorrowedFd<'_>, size: i32) -> Self::Pool {
        self.shm.create_pool(fd, size, &self.qh, ())
    }

    fn buffer(&mut self, pool: &Self::Pool, width: i32, height: i32, alpha: bool, key: u64) -> Self::Buffer {
        let format = if alpha { wl_shm::Format::Argb8888 } else { wl_shm::Format::Xrgb8888 };
        pool.create_buffer(0, width, height, width * 4, format, &self.qh, key)
    }

    fn destroy_buffer(&mut self, buffer: Self::Buffer) {
        buffer.destroy();
    }

    fn destroy_pool(&mut self, pool: Self::Pool) {
        pool.destroy();
    }

    fn frame(&mut self, surface: &Self::Surface, key: u64) -> Self::Callback {
        surface.frame(&self.qh, key)
    }

    fn drop_callback(&mut self, callback: Self::Callback) {
        // A callback already done is no longer known: nothing to do then.
        let _ = self.conn.backend().destroy_object(&callback.id());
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
        match self.conn.flush() {
            // A full socket: SDL's next pump flushes the rest.
            Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(()),
            r => r.map_err(|e| failed("the connection", e)),
        }
    }

    fn dispatch(&mut self, released: &mut Vec<u64>, done: &mut Vec<u64>) -> Result<(), String> {
        let r = self.queue.dispatch_pending(&mut self.events);
        released.append(&mut self.events.released);
        done.append(&mut self.events.done);
        r.map(|_| ()).map_err(|e| failed("the connection", e))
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
        if let wl_registry::Event::Global { name, interface, version } = event
            && interface == "wl_shm"
            && e.shm.is_none()
        {
            e.shm = Some((name, version));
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
