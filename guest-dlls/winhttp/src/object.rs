//! The sessions, connections and requests behind the `HINTERNET` handles, and
//! the table that finds them.

use alloc::boxed::Box;

use guest_common::handles::{HandleTable, Locked, Owner};
use nt_types::http::{self as nh, Timeouts, op};

use crate::callback::Callback;
use crate::handle::{HInternet, Handle};
use crate::host::{HostRequest, HostSession, RequestId, SessionId};
use crate::imports::{ProcessHeap, RwLock};
use crate::ptr::{GuestPtr, GuestSlice};
use crate::text::{Bytes, bytes};
use crate::{
    ERROR_INVALID_HANDLE, ERROR_NOT_ENOUGH_MEMORY, ERROR_WINHTTP_INCORRECT_HANDLE_STATE,
    ERROR_WINHTTP_INCORRECT_HANDLE_TYPE,
};

/// The live handles. Nothing calls the host or the program, reads or writes
/// the program's memory, or waits while they are locked.
pub(crate) static HANDLES: Handles = Handles(HandleTable::new());

/// Held to change a handle's timeouts or redirect policy, on the host and
/// here, and shared by a new request while it copies its session's: the two
/// sides stay the same whatever other threads change.
pub(crate) static SETTINGS: RwLock<()> = RwLock::new(());

/// What an `HINTERNET` names. It is reached only through [`HANDLES`].
pub(crate) struct Inet {
    pub common: Common,
    pub object: Object,
}

/// What every kind of handle has.
pub(crate) struct Common {
    /// The session was opened with `WINHTTP_FLAG_ASYNC`.
    pub asynchronous: bool,
    pub callback: Callback,
    /// `WinHttpCloseHandle` was called: the program cannot use the handle any
    /// more, but callbacks for it may still run.
    pub closing: bool,
    /// `HANDLE_CLOSING` was delivered: no callback follows (Learn).
    pub ended: bool,
}

pub(crate) enum Object {
    Session(Session),
    Connect(Connect),
    Request(Request),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Settings {
    /// As the host has them (D835).
    pub timeouts: Timeouts,
    /// An `nh::redirect` policy (D835).
    pub redirects: u32,
}

impl Settings {
    pub(crate) const DEFAULT: Settings = Settings { timeouts: Timeouts::DEFAULT, redirects: nh::redirect::NOT_TO_HTTP };
}

pub(crate) struct Session {
    /// Closed with the handle.
    pub host: HostSession,
    pub settings: Settings,
}

/// A server that requests go to.
pub(crate) struct Connect {
    /// The session it was made from, which may have been closed.
    pub session: SessionKey,
    /// Its name in UTF-8.
    pub server: Bytes,
    pub port: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Open,
    Sent,
    Received,
}

pub(crate) struct Request {
    pub id: RequestId,
    /// `None` once the program closed the handle.
    host: Option<HostRequest>,
    pub settings: Settings,
    pub phase: Phase,
    /// The asynchronous operation that was accepted and has not completed
    /// (D750 item 9's busy rule), with all that its completion needs. Whoever
    /// takes it, a completion or a close, tells the program how it ended.
    pub running: Option<Operation>,
    /// The one that a close took.
    pub cancelled: Option<Operation>,
    /// The headers from `WinHttpAddRequestHeaders`: `Name: value` lines, each
    /// ended by CRLF, sent before each send's own (D835).
    pub added: Bytes,
    /// The host's `HEADERS` answer, once the response arrived.
    pub headers: Option<Bytes>,
    pub calls: Calls,
}

/// An asynchronous operation, with the program's buffers, which stay valid
/// until it completes (Learn).
#[derive(Clone, Copy, Debug)]
pub(crate) enum Operation {
    /// `lpOptional`, which the callback gets back.
    Send {
        optional: GuestPtr<u8>,
    },
    Receive,
    /// `lpdwNumberOfBytesAvailable`, written when it completes (D1017).
    Available {
        count: GuestPtr<u32>,
    },
    /// The buffer and `lpdwNumberOfBytesRead`, written when it completes
    /// (D1017).
    Read {
        buffer: GuestPtr<u8>,
        count: GuestPtr<u32>,
    },
    /// The bytes not yet given to the host, and how many it wrote (D962).
    Write {
        left: GuestSlice<u8>,
        written: u32,
    },
}

impl Operation {
    /// The host's name for it.
    pub(crate) fn code(self) -> u32 {
        match self {
            Operation::Send { .. } => op::SEND,
            Operation::Receive => op::RECEIVE,
            Operation::Available { .. } => op::AVAILABLE,
            Operation::Read { .. } => op::READ,
            Operation::Write { .. } => op::WRITE,
        }
    }

    /// `WINHTTP_ASYNC_RESULT::dwResult`'s, an `API_*` value (SDK).
    pub(crate) fn api(self) -> u32 {
        match self {
            Operation::Receive => 1,
            Operation::Available { .. } => 2,
            Operation::Read { .. } => 3,
            Operation::Write { .. } => 4,
            Operation::Send { .. } => 5,
        }
    }
}

/// The most operations completing inline at once on one request (D1025,
/// minwine's choice). A `READ_COMPLETE` callback that starts the next read
/// nests a callback frame, a `WinHttpReadData` frame and a
/// [`deliver`](crate::callback::deliver) frame on the program's stack per
/// level. Four levels cover the patterns seen (God of War Ragnarök needs one;
/// OpenTTD's DATA_AVAILABLE and READ_COMPLETE chain takes two per chunk)
/// while keeping that stack small on any thread: past them, a ready operation
/// goes to the callback thread and the stack unwinds.
const MAX_INLINE: usize = 4;

/// The callbacks that run for a request now.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Calls {
    /// On the callback thread, or inline on a calling thread (D1025).
    running: u32,
    /// One of them is for a completion that the callback thread took from the
    /// queue, not an inline one.
    drained: bool,
    /// The threads that complete an operation inline, one entry for each
    /// nested call.
    inline: [Option<u32>; MAX_INLINE],
    /// The event that a closing thread waits on: set when a callback ends.
    pub waiter: Option<Handle>,
    /// The close is left to the last callback (D1059).
    pub deferred: bool,
}

impl Calls {
    pub(crate) fn begin(&mut self, drained: bool) {
        self.running += 1;
        self.drained |= drained;
    }

    /// The end of [`begin`](Self::begin). True if the close is left to it.
    pub(crate) fn end(&mut self, drained: bool) -> bool {
        self.running -= 1;
        if drained {
            self.drained = false;
        }
        // Nothing starts a callback on a closing handle: 0 comes once.
        self.deferred && self.running == 0
    }

    /// Note that `thread` may complete an operation inline, unless there are
    /// [`MAX_INLINE`] already: the entry to give back.
    pub(crate) fn enter(&mut self, thread: u32) -> Option<usize> {
        let free = self.inline.iter().position(Option::is_none)?;
        self.inline[free] = Some(thread);
        Some(free)
    }

    pub(crate) fn leave(&mut self, entry: usize) {
        self.inline[entry] = None;
    }

    /// Does a thread other than `me` run a callback? `callback_thread` is the
    /// callback thread's id.
    pub(crate) fn elsewhere(&self, me: u32, callback_thread: u32) -> bool {
        let mine = self.inline.iter().filter(|&&t| t == Some(me)).count() as u32;
        self.running > mine + u32::from(self.drained && me == callback_thread)
    }
}

impl Request {
    /// One that the host has not made yet: [`attach`](Self::attach) follows,
    /// before the program has the handle.
    pub(crate) fn new() -> Request {
        Request {
            id: RequestId::NONE,
            host: None,
            settings: Settings::DEFAULT,
            phase: Phase::Open,
            running: None,
            cancelled: None,
            added: bytes(),
            headers: None,
            calls: Calls { running: 0, drained: false, inline: [None; MAX_INLINE], waiter: None, deferred: false },
        }
    }

    pub(crate) fn attach(&mut self, host: HostRequest, settings: Settings) {
        self.id = host.id();
        self.host = Some(host);
        self.settings = settings;
    }

    /// The close takes the host's request, to drop once nothing is locked, and
    /// the operation in progress, whose completion finds nothing then.
    pub(crate) fn close(&mut self) -> Option<HostRequest> {
        self.cancelled = self.running.take();
        self.host.take()
    }

    fn check(&self, ready: bool) -> Result<(), u32> {
        if ready && self.running.is_none() { Ok(()) } else { Err(ERROR_WINHTTP_INCORRECT_HANDLE_STATE) }
    }

    /// Nothing is in progress.
    pub(crate) fn idle(&self) -> Result<(), u32> {
        self.check(true)
    }

    /// Nothing is in progress, and the request is in `phase`.
    pub(crate) fn ready(&self, phase: Phase) -> Result<(), u32> {
        self.check(self.phase == phase)
    }

    /// It can be sent, for the first time or again.
    pub(crate) fn can_send(&self) -> Result<(), u32> {
        self.check(self.phase != Phase::Sent)
    }
}

/// Which session: a handle can be a later one's, the host's id never is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SessionKey {
    pub handle: HInternet,
    pub id: SessionId,
}

/// Which request, likewise: what a thread keeps while the table is not
/// locked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RequestKey {
    pub handle: HInternet,
    pub id: RequestId,
}

/// Which of the host's objects a handle's settings are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HostObject {
    Session(SessionId),
    Request(RequestId),
}

impl HostObject {
    pub(crate) fn set_timeouts(self, t: Timeouts) -> Result<(), u32> {
        match self {
            HostObject::Session(s) => s.set_timeouts(t),
            HostObject::Request(r) => r.set_timeouts(t),
        }
    }
}

impl Inet {
    pub(crate) fn new(asynchronous: bool, callback: Callback, object: Object) -> Result<Box<Inet, ProcessHeap>, u32> {
        let common = Common { asynchronous, callback, closing: false, ended: false };
        guest_common::try_box!(Inet { common, object }, ProcessHeap::new()).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)
    }

    /// A session's or a request's settings, and whose they are.
    pub(crate) fn settings(&mut self) -> Result<(HostObject, &mut Settings), u32> {
        match &mut self.object {
            Object::Session(s) => Ok((HostObject::Session(s.host.id()), &mut s.settings)),
            Object::Request(r) => Ok((HostObject::Request(r.id), &mut r.settings)),
            Object::Connect(_) => Err(ERROR_WINHTTP_INCORRECT_HANDLE_TYPE),
        }
    }
}

type Table = HandleTable<Box<Inet, ProcessHeap>, 512, HInternet>;

pub(crate) struct Handles(Table);

/// The handles, locked until this drops.
pub(crate) struct LiveHandles<'a>(Locked<'a, Box<Inet, ProcessHeap>, 512, HInternet>);

impl Handles {
    pub(crate) fn lock(&self) -> LiveHandles<'_> {
        LiveHandles(self.0.lock())
    }

    /// The handle that `inet` gets when it is inserted.
    pub(crate) fn handle_of(inet: &impl Owner) -> HInternet {
        HInternet::from_wide(Owner::handle(inet))
    }

    /// Hand `inet` out. If the table is full it is dropped, and what it has on
    /// the host closes.
    pub(crate) fn insert(&self, inet: Box<Inet, ProcessHeap>) -> Result<HInternet, u32> {
        self.0.insert(inet).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)
    }

    /// Take `h` out of the table, to drop once it is not locked.
    pub(crate) fn remove(&self, h: HInternet) -> Option<Box<Inet, ProcessHeap>> {
        self.0.remove(h)
    }
}

impl LiveHandles<'_> {
    /// What `h` names, closing or not.
    pub(crate) fn any(&mut self, h: HInternet) -> Option<&mut Inet> {
        self.0.get(h).map(|inet| &mut **inet)
    }

    /// What `h` names, for a call of the program.
    pub(crate) fn open(&mut self, h: HInternet) -> Result<&mut Inet, u32> {
        self.any(h).filter(|inet| !inet.common.closing).ok_or(ERROR_INVALID_HANDLE)
    }

    pub(crate) fn session(&mut self, h: HInternet) -> Result<(&mut Common, &mut Session), u32> {
        let Inet { common, object } = self.open(h)?;
        if let Object::Session(s) = object { Ok((common, s)) } else { Err(ERROR_WINHTTP_INCORRECT_HANDLE_TYPE) }
    }

    pub(crate) fn connect(&mut self, h: HInternet) -> Result<(&mut Common, &mut Connect), u32> {
        let Inet { common, object } = self.open(h)?;
        if let Object::Connect(c) = object { Ok((common, c)) } else { Err(ERROR_WINHTTP_INCORRECT_HANDLE_TYPE) }
    }

    pub(crate) fn request(&mut self, h: HInternet) -> Result<(&mut Common, &mut Request), u32> {
        let Inet { common, object } = self.open(h)?;
        if let Object::Request(r) = object { Ok((common, r)) } else { Err(ERROR_WINHTTP_INCORRECT_HANDLE_TYPE) }
    }

    /// The settings of the session `key`; a session that is closed since has
    /// none.
    pub(crate) fn settings_of(&mut self, key: SessionKey) -> Option<Settings> {
        match &self.any(key.handle)?.object {
            Object::Session(s) if s.host.id() == key.id => Some(s.settings),
            _ => None,
        }
    }

    /// The request `key`, closing or not. None once it is gone, whatever its
    /// handle names now.
    pub(crate) fn find(&mut self, key: RequestKey) -> Option<(&mut Common, &mut Request)> {
        let Inet { common, object } = self.any(key.handle)?;
        match object {
            Object::Request(r) if r.id == key.id => Some((common, r)),
            _ => None,
        }
    }

    /// The request `key` for the call of the program that found it before.
    pub(crate) fn again(&mut self, key: RequestKey) -> Result<(&mut Common, &mut Request), u32> {
        self.find(key).filter(|(common, _)| !common.closing).ok_or(ERROR_INVALID_HANDLE)
    }
}
