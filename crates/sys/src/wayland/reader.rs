//! The thread that reads the connection, so that the owner can sleep until
//! something has come for it.
//!
//! The graphics driver and the presenters read the same socket for queues of
//! their own. libwayland's rule for that is kept: a read is announced while
//! nothing is queued, then the socket is waited for, then all who announced
//! one read. So an event that another thread reads for the owner is seen here,
//! and one for the driver does not wake the owner. The events are only queued
//! here and never run, as an event that runs may destroy its object while the
//! owner uses it (D1099).

use std::io::ErrorKind;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use rustix::event::{PollFd, PollFlags};
use wayland_client::Connection;
use wayland_client::backend::{ReadEventsGuard, WaylandError};

use crate::notify;
use crate::window::Ring;

#[derive(Debug)]
struct Shared {
    /// The owner's connection and the presenter's: a queue each.
    queues: Mutex<Vec<Connection>>,
    ring: Ring,
    /// The owner was rung for and has not run its events since.
    rang: AtomicBool,
    stop: AtomicBool,
    /// Wakes the thread.
    go: OwnedFd,
}

impl Shared {
    fn queues(&self) -> MutexGuard<'_, Vec<Connection>> {
        self.queues.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wake(&self) {
        let _ = notify::signal(&self.go);
    }

    /// Announce a read; `None` when one of the queues has events.
    fn announce(&self) -> Option<ReadEventsGuard> {
        let mut read = None;
        for conn in self.queues().iter() {
            // The one before is held until this one is made: nobody can read in
            // between, so no event comes that these looks miss.
            read = Some(conn.prepare_read()?);
        }
        read
    }

    fn ring(&self) {
        self.rang.store(true, Ordering::SeqCst);
        (self.ring.0)();
    }

    fn run(&self) {
        loop {
            let _ = notify::drain(&self.go);
            if self.stop.load(Ordering::SeqCst) {
                return;
            }
            let Some(read) = self.announce() else {
                self.ring();
                let _ = notify::wait_readable(&self.go, None);
                continue;
            };
            let mut fds =
                [PollFd::from_borrowed_fd(read.connection_fd(), PollFlags::IN), PollFd::new(&self.go, PollFlags::IN)];
            let _ = rustix::event::poll(&mut fds, None);
            if fds[0].revents().is_empty() {
                continue;
            }
            match read.read_without_dispatch() {
                Err(WaylandError::Io(e)) if e.kind() == ErrorKind::WouldBlock => {}
                Ok(()) => {}
                // The connection is lost. The owner learns why when it sends.
                Err(_) => return self.ring(),
            }
        }
    }
}

/// Dropping it ends the thread, which has to be before the connection goes.
#[derive(Debug)]
pub(super) struct Reader {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Reader {
    /// Read for `conn` and `ring` when it has events to run.
    pub(super) fn start(conn: Connection, ring: Ring) -> Result<Reader, String> {
        let failed = |e: std::io::Error| format!("own windows: the thread that reads the connection: {e}");
        let shared = Arc::new(Shared {
            queues: Mutex::new(vec![conn]),
            ring,
            rang: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            go: notify::wake_eventfd().map_err(failed)?,
        });
        let its = shared.clone();
        let thread =
            std::thread::Builder::new().name("minwine-wayland".into()).spawn(move || its.run()).map_err(failed)?;
        Ok(Reader { shared, thread: Some(thread) })
    }

    /// Read for `conn`'s queue too.
    pub(super) fn add(&self, conn: Connection) {
        self.shared.queues().push(conn);
        self.shared.wake();
    }

    /// The owner has run the events of every queue.
    pub(super) fn ran(&self) {
        if self.shared.rang.swap(false, Ordering::SeqCst) {
            self.shared.wake();
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.wake();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    use wayland_client::protocol::wl_callback;
    use wayland_client::{Dispatch, EventQueue, QueueHandle};

    use super::*;

    #[derive(Default)]
    struct Done(u32);

    impl Dispatch<wl_callback::WlCallback, ()> for Done {
        fn event(
            s: &mut Self,
            _: &wl_callback::WlCallback,
            event: wl_callback::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let wl_callback::Event::Done { callback_data } = event {
                s.0 += callback_data;
            }
        }
    }

    /// `wl_callback.done` for object `id`, as a compositor sends it.
    fn done(id: u32, data: u32) -> Vec<u8> {
        [id, 12 << 16, data].iter().flat_map(|w| w.to_ne_bytes()).collect()
    }

    fn rung(rx: &Receiver<()>) -> bool {
        rx.recv_timeout(Duration::from_secs(10)).is_ok()
    }

    fn quiet(rx: &Receiver<()>) -> bool {
        rx.recv_timeout(Duration::from_millis(50)).is_err()
    }

    #[test]
    fn it_rings_for_its_queues_once_until_they_are_run() {
        if !wayland_sys::client::is_lib_available() {
            return;
        }
        let (ours, mut compositor) = UnixStream::pair().unwrap();
        let conn = Connection::from_socket(ours).unwrap();
        let queue = || {
            let backend = conn.backend();
            // SAFETY: `conn` lives until the end of the test, after the
            // reader and the queues.
            let other = unsafe { wayland_client::backend::Backend::from_foreign_display(backend.display_ptr()) };
            Connection::from_backend(other)
        };
        let (presenter, driver) = (queue(), queue());
        let mut queues: Vec<EventQueue<Done>> =
            [&conn, &presenter, &driver].into_iter().map(|c| c.new_event_queue()).collect();
        // Objects 2, 3 and 4.
        let _callbacks: Vec<_> =
            [&conn, &presenter, &driver].iter().zip(&queues).map(|(c, q)| c.display().sync(&q.handle(), ())).collect();

        let (tx, rx) = channel();
        let ring = Ring(Arc::new(move || {
            let _ = tx.send(());
        }));
        let reader = Reader::start(conn.clone(), ring).unwrap();
        reader.add(presenter.clone());
        assert!(quiet(&rx), "nothing has come");

        compositor.write_all(&done(4, 4)).unwrap();
        assert!(quiet(&rx), "it is the driver's");
        for (at, id) in [(0, 2), (1, 3)] {
            compositor.write_all(&done(id, id)).unwrap();
            assert!(rung(&rx) && quiet(&rx), "once");
            let mut state = Done::default();
            queues[at].dispatch_pending(&mut state).unwrap();
            assert_eq!(state.0, id);
            reader.ran();
        }
        let mut state = Done::default();
        queues[2].dispatch_pending(&mut state).unwrap();
        assert_eq!(state.0, 4, "read for the driver");

        drop(compositor);
        assert!(rung(&rx) && quiet(&rx), "the connection is lost");
        assert!(conn.flush().is_err());
        drop(reader);
    }
}
