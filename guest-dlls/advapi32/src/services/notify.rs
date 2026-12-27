//! `NotifyServiceStatusChange`: a thread asks to be told of one event, and is
//! told by an APC.
//!
//! What the APC needs is allocated when the thread asks, so an event cannot fail
//! for want of memory. The thread is held by a handle from then on: its number
//! may be another thread's later. The program's buffer is written on the thread
//! that asked and on no other: at once when the event is there already, else by
//! the APC. The APC does nothing when the handle has been closed meanwhile.

use alloc::boxed::Box;

use guest_common::field;
use guest_common::sync::SpinLock;
use nt_types::abi::ServiceNotify;
use rtl::scm;

use super::{OPEN, Object, SERVICE_MARKED_FOR_DELETE, control, database};
use crate::error::Win32;
use crate::handle::{Owned, ScHandle};
use crate::imports::{self as k, HeapBlock, LocalBlock, ProcessHeap};
use crate::ptr::{self, FnPtr, GuestPtr, Notice, NotifyApc, NotifyCallback};

/// `SERVICE_NOTIFY_*`.
pub mod event {
    pub const STOPPED: u32 = 0x1;
    /// The seven states, `STOPPED` the first.
    pub const STATES: u32 = 0x7F;
    pub const CREATED: u32 = 0x80;
    pub const DELETED: u32 = 0x100;
    pub const DELETE_PENDING: u32 = 0x200;
    /// What a handle to the manager is told of, and one to a service.
    pub const OF_MANAGER: u32 = CREATED | DELETED;
    pub const OF_SERVICE: u32 = STATES | DELETE_PENDING;
}

/// Room for `pszServiceNames`: a slash, the name and two NULs.
const NAMES: usize = scm::MAX_NAME + 3;

/// What an event is told with. Both blocks go to the APC.
struct Mail {
    /// A [`Notice`].
    notice: HeapBlock,
    /// A `LocalAlloc` block of [`NAMES`] units, for a request about the
    /// manager.
    names: Option<LocalBlock>,
}

/// A request for one of the events of `mask`.
struct Request {
    id: u64,
    mask: u32,
    thread: Owned,
    /// `None` once it was sent: the request then waits for its APC.
    mail: Option<Mail>,
    next: Requests,
}

/// A handle's requests; it may have several (native run 52144912557, D1421).
/// They are linked, so that adding one allocates nothing.
#[derive(Default)]
pub struct Requests(Option<Box<Request, ProcessHeap>>);

impl Requests {
    fn add(&mut self, mut request: Box<Request, ProcessHeap>) {
        request.next = Requests(self.0.take());
        self.0 = Some(request);
    }

    /// Take out the first that `wanted` accepts.
    fn take(&mut self, mut wanted: impl FnMut(&Request) -> bool) -> Option<Box<Request, ProcessHeap>> {
        let mut at = &mut self.0;
        while at.as_ref().is_some_and(|r| !wanted(r)) {
            at = &mut at.as_mut()?.next.0;
        }
        let mut found = at.take()?;
        *at = found.next.0.take();
        Some(found)
    }

    /// Send the first that waits for `event`; false when there is none.
    fn send(&mut self, event: u32, ty: u32, name: &[u16]) -> bool {
        let mut at = &mut self.0;
        while let Some(r) = at {
            if r.mail.is_some() && r.mask & event != 0 {
                r.send(event, ty, name);
                return true;
            }
            at = &mut r.next.0;
        }
        false
    }
}

impl Request {
    /// A request of this thread for `buffer`.
    fn new(
        h: ScHandle,
        mask: u32,
        buffer: GuestPtr<ServiceNotify>,
        version: u32,
    ) -> Result<Box<Request, ProcessHeap>, Win32> {
        /// `THREAD_SET_CONTEXT`, which queueing an APC takes.
        const SET_CONTEXT: u32 = 0x10;
        static LAST: SpinLock<u64> = SpinLock::new(0);
        let no_memory = Win32::NOT_ENOUGH_MEMORY;
        let thread = Owned::new(k::OpenThread(SET_CONTEXT, 0, k::GetCurrentThreadId()))?;
        let notice = HeapBlock::new(size_of::<Notice>() as u64).ok_or(no_memory)?;
        let of_manager = mask & event::OF_MANAGER != 0;
        let names = if of_manager { Some(LocalBlock::new(2 * NAMES as u64).ok_or(no_memory)?) } else { None };
        let id = {
            let mut last = LAST.lock();
            *last += 1;
            *last
        };
        let names_at = names.as_ref().map_or(GuestPtr::null(), ptr::block_at);
        let n = Notice { id, handle: h, buffer, names: names_at, version, event: 0, ty: 0 };
        ptr::block_at(&notice).write(n);
        let request = Request { id, mask, thread, mail: Some(Mail { notice, names }), next: Requests(None) };
        guest_common::try_box!(request, ProcessHeap::new()).map_err(|_| no_memory)
    }

    /// Queue the APC that tells of `event`, about a service of type `ty` and
    /// with this `name`. Nothing is allocated or freed: the table of handles is
    /// locked. A request whose thread has ended stays in the list unsent, for
    /// nothing, until the handle is closed.
    fn send(&mut self, event: u32, ty: u32, name: &[u16]) {
        self.mask = 0;
        let Some(mail) = &self.mail else { return };
        let notice = ptr::block_at::<_, Notice>(&mail.notice);
        if let Some(names) = &mail.names {
            // Learn: a created service's name comes after a slash.
            let slash = (event == event::CREATED).then_some(u16::from(b'/'));
            let units = slash.into_iter().chain(name.iter().copied().take(scm::MAX_NAME)).chain([0, 0]);
            units.enumerate().for_each(|(i, u)| ptr::block_at::<_, u16>(names).add(i).write(u));
        }
        field!(notice, Notice.event).write(event);
        // A service that is gone has no type (native run 52146788941, D1421).
        field!(notice, Notice.ty).write(if event == event::DELETED { 0 } else { ty });
        if k::QueueUserAPC(FnPtr::of(deliver as NotifyApc), self.thread.handle(), notice) != 0
            && let Some(mail) = self.mail.take()
        {
            mail.notice.into_raw();
            mail.names.map(LocalBlock::into_raw);
        }
    }
}

impl Drop for Requests {
    /// One after the other: a program may have made any number.
    fn drop(&mut self) {
        while let Some(mut r) = self.0.take() {
            self.0 = r.next.0.take();
        }
    }
}

/// What a request's buffer has of a service that is stopped.
fn fill(buffer: GuestPtr<ServiceNotify>, ty: u32) {
    field!(buffer, ServiceNotify.notification_status).write(0);
    field!(buffer, ServiceNotify.service_status).cast().write(control::stopped(ty));
}

/// The APC: fill the program's buffer and call its function, the one that the
/// buffer names now (native run 52144912557, D1421), on the thread that asked.
/// When the handle has been closed nothing is told (the same run).
extern "system" fn deliver(at: GuestPtr<Notice>) {
    let n = at.read();
    drop(HeapBlock::from_raw(at.addr())); // raw-address: guest-common's blocks have no type
    let names = LocalBlock::from_raw(n.names.addr()); // raw-address: the same
    let request = OPEN.lock().get(n.handle).and_then(|o| o.requests.take(|r| r.id == n.id));
    if request.is_none() {
        return;
    }
    drop(request);
    fill(n.buffer, n.ty);
    // Version 1 ends before the event and the names, which nobody frees then.
    if n.version >= 2 {
        field!(n.buffer, ServiceNotify.triggered).write(n.event);
        field!(n.buffer, ServiceNotify.service_names)
            .write(names.map_or(0, |names| nt_types::narrow(names.into_raw())));
    }
    let callback = FnPtr::<NotifyCallback>::new(nt_types::wide(field!(n.buffer, ServiceNotify.callback).read()));
    if let Some(callback) = callback.get() {
        callback.call((n.buffer,));
    }
}

/// Tell the requests of this process on the service `of`, or on the manager,
/// about `event` to the service `name` of type `ty` (`limit services-notify`:
/// another process's changes are not seen).
pub fn announce(of: Option<&[u16]>, event: u32, name: &[u16], ty: u32) {
    let asked = |o: &&mut super::Boxed| of.map_or(o.service.is_none(), |of| o.is(of));
    OPEN.lock().iter_mut().filter(asked).for_each(|o| while o.requests.send(event, ty, name) {});
}

fn notify(h: ScHandle, mask: u32, buffer: GuestPtr<ServiceNotify>) -> Result<(), Win32> {
    let asked = h.opened()?;
    let of_manager = asked.service.is_none();
    let (access, events, others) = if of_manager {
        (scm::MANAGER_ENUMERATE, event::OF_MANAGER, event::OF_SERVICE)
    } else {
        (scm::QUERY_STATUS, event::OF_SERVICE, event::OF_MANAGER)
    };
    asked.allows(access)?;
    if mask == 0 || mask & !(events | others) != 0 || buffer.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    if mask & others != 0 {
        return Err(Win32::INVALID_HANDLE);
    }
    let version = field!(buffer, ServiceNotify.version).read_once();
    if !matches!(version, 1 | 2) || field!(buffer, ServiceNotify.callback).read_once() == 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    let ty = asked.service.as_ref().map_or(Ok(0), database::type_of)?;
    let request = Request::new(h, mask, buffer, version)?;
    let mut open = OPEN.lock();
    let o: &mut Object = open.get(h).filter(|o| o.id == asked.id).ok_or(Win32::INVALID_HANDLE)?;
    if o.deleted {
        return Err(SERVICE_MARKED_FOR_DELETE);
    }
    o.requests.add(request);
    // A service is stopped: what a request for that state is told, but only once
    // for a handle.
    let now = mask & event::STOPPED != 0 && !o.told;
    if now {
        o.told = true;
        o.requests.send(event::STOPPED, ty, &[]);
    }
    drop(open);
    if now {
        fill(buffer, ty);
    }
    Ok(())
}

/// `DWORD NotifyServiceStatusChangeW(SC_HANDLE hService, DWORD
/// dwNotifyMask, PSERVICE_NOTIFYW pNotifyBuffer)` (Learn): the error is
/// returned. An event of the other kind of handle is `ERROR_INVALID_HANDLE`
/// (native run 52106714478, D1417). A service is stopped, so a request for that
/// state is answered at once, but only once for a handle.
#[unsafe(no_mangle)]
pub extern "system" fn NotifyServiceStatusChangeW(h: ScHandle, mask: u32, buffer: GuestPtr<ServiceNotify>) -> Win32 {
    notify(h, mask, buffer).into()
}

/// The A form: the structures are the same, and the names of
/// `SERVICE_NOTIFY_CREATED` and `_DELETED` stay UTF-16 (`limit
/// services-notify`).
#[unsafe(no_mangle)]
pub extern "system" fn NotifyServiceStatusChangeA(h: ScHandle, mask: u32, buffer: GuestPtr<ServiceNotify>) -> Win32 {
    notify(h, mask, buffer).into()
}

/// The name without a suffix, which no header has: the W form (native
/// run 52144912557, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn NotifyServiceStatusChange(h: ScHandle, mask: u32, buffer: GuestPtr<ServiceNotify>) -> Win32 {
    notify(h, mask, buffer).into()
}
