//! The sessions, connections and requests behind the `HINTERNET` handles, and
//! the table that finds them.

use alloc::boxed::Box;
use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::handles::{HandleTable, Locked, Owner};
use http_host::host::{HostObject, HostRequest, HostSession, RequestId, SessionId};
use http_host::text::{Bytes, bytes, copy};
use nt_types::http::Timeouts;

use crate::handle::{Context, HInternet};
use crate::imports::ProcessHeap;
use crate::{ERROR_INCORRECT_HANDLE_STATE, ERROR_INCORRECT_HANDLE_TYPE, ERROR_INVALID_HANDLE, ERROR_NOT_ENOUGH_MEMORY};

/// The live handles. Nothing calls the host, reads or writes the program's
/// memory, or waits while they are locked.
pub(crate) static HANDLES: Handles = Handles(HandleTable::new());

/// Which object: a handle can be a later object's, since it is an address, and
/// a serial number never is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Key {
    handle: HInternet,
    serial: u64,
}

/// What an `HINTERNET` names. It is reached only through [`HANDLES`].
pub(crate) struct Inet {
    pub common: Common,
    pub object: Object,
}

/// What every kind of handle has.
pub(crate) struct Common {
    pub key: Key,
    /// What this was made from: closed before it (D835 item 1).
    parent: Option<Key>,
    pub context: Context,
    /// A request's own, as the host has them; else those that the requests made
    /// from this get.
    pub timeouts: Timeouts,
}

pub(crate) enum Object {
    Session(Session),
    Connect(Connect),
    Request(Request),
}

pub(crate) struct Session {
    /// Closed with the handle.
    pub host: HostSession,
    /// The user agent, in UTF-8.
    pub agent: Bytes,
}

/// A server that requests go to.
pub(crate) struct Connect {
    /// The session's.
    pub host: SessionId,
    /// Its name in UTF-8.
    pub server: Bytes,
    /// 0: the scheme's default.
    pub port: u16,
}

pub(crate) struct Request {
    /// Closed with the handle: a call that waits on it ends with
    /// `ERROR_INTERNET_OPERATION_CANCELLED` (D751 item 5).
    pub host: HostRequest,
    /// `INTERNET_FLAG_SECURE`.
    pub secure: bool,
    /// The `INTERNET_OPTION_SECURITY_FLAGS` it was given.
    pub security: u32,
    /// The headers from `HttpAddRequestHeaders`, and those that
    /// `HttpSendRequest` was given: `Name: value` lines, each ended by CRLF.
    pub added: Bytes,
    /// The host's `HEADERS` answer, once the response arrived.
    pub headers: Option<Bytes>,
    /// A [`Claim`] is live.
    claimed: bool,
}

impl Request {
    pub(crate) fn new(host: HostRequest, secure: bool) -> Request {
        Request { host, secure, security: 0, added: bytes(), headers: None, claimed: false }
    }
}

/// Every object gets the next one, and 64 bits do not run out.
static SERIAL: AtomicU64 = AtomicU64::new(0);

impl Inet {
    pub(crate) fn new(
        parent: Option<Key>,
        context: Context,
        timeouts: Timeouts,
        object: Object,
    ) -> Result<Box<Inet, ProcessHeap>, u32> {
        let key = Key { handle: HInternet::NULL, serial: SERIAL.fetch_add(1, Ordering::Relaxed) };
        let inet = Inet { common: Common { key, parent, context, timeouts }, object };
        let mut inet = guest_common::try_box!(inet, ProcessHeap::new()).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
        inet.common.key.handle = HInternet::from_wide(Owner::handle(&inet));
        Ok(inet)
    }

    /// The host's object that has this handle's timeouts too; a connection has
    /// none there.
    pub(crate) fn on_host(&self) -> Option<HostObject> {
        match &self.object {
            Object::Session(s) => Some(HostObject::Session(s.host.id())),
            Object::Request(r) => Some(HostObject::Request(r.host.id())),
            Object::Connect(_) => None,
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

    /// Hand `inet` out, unless what it was made from was closed since. If it is
    /// not handed out it is dropped, and what it has on the host closes.
    pub(crate) fn insert(&self, inet: Box<Inet, ProcessHeap>) -> Result<HInternet, u32> {
        let refused = {
            let mut handles = self.lock();
            // In one step with the insertion: a close takes the parent out
            // first, and then everything made from it.
            if let Some(parent) = inet.common.parent
                && let Err(e) = handles.again(parent)
            {
                (inet, e)
            } else {
                match handles.0.insert(inet) {
                    Ok(h) => return Ok(h),
                    Err(inet) => (inet, ERROR_NOT_ENOUGH_MEMORY),
                }
            }
        };
        Err(refused.1)
    }

    /// Close `h`, and before it all that was made from it (D835 item 1).
    pub(crate) fn close(&self, h: HInternet) -> Result<(), u32> {
        let inet = self.0.remove(h).ok_or(ERROR_INVALID_HANDLE)?;
        self.close_children(inet.common.key);
        Ok(())
    }

    fn close_children(&self, parent: Key) {
        loop {
            // The table is not locked while the child closes on the host.
            let child = self.lock().0.take(|inet| inet.common.parent == Some(parent));
            let Some(child) = child else { return };
            self.close_children(child.common.key);
        }
    }

    /// Use the request `h` for one call of the program, from its first host
    /// operation to its last. Another call that sends or reads meanwhile gets
    /// `ERROR_INTERNET_INCORRECT_HANDLE_STATE`, as the host answers for a
    /// single operation. `ready` looks at the request first.
    pub(crate) fn claim(&self, h: HInternet, ready: impl FnOnce(&Request) -> Result<(), u32>) -> Result<Claim, u32> {
        let mut handles = self.lock();
        let (common, request) = handles.request(h)?;
        if request.claimed {
            return Err(ERROR_INCORRECT_HANDLE_STATE);
        }
        ready(request)?;
        request.claimed = true;
        Ok(Claim { key: common.key, id: request.host.id() })
    }
}

impl LiveHandles<'_> {
    pub(crate) fn any(&mut self, h: HInternet) -> Result<&mut Inet, u32> {
        self.0.get(h).map(|inet| &mut **inet).ok_or(ERROR_INVALID_HANDLE)
    }

    /// What `key` names, for a call that found it before: a handle that is
    /// another object's now is an invalid one.
    pub(crate) fn again(&mut self, key: Key) -> Result<&mut Inet, u32> {
        self.any(key.handle).ok().filter(|inet| inet.common.key == key).ok_or(ERROR_INVALID_HANDLE)
    }

    pub(crate) fn session(&mut self, h: HInternet) -> Result<(&mut Common, &mut Session), u32> {
        let Inet { common, object } = self.any(h)?;
        if let Object::Session(s) = object { Ok((common, s)) } else { Err(ERROR_INCORRECT_HANDLE_TYPE) }
    }

    pub(crate) fn connect(&mut self, h: HInternet) -> Result<(&mut Common, &mut Connect), u32> {
        let Inet { common, object } = self.any(h)?;
        if let Object::Connect(c) = object { Ok((common, c)) } else { Err(ERROR_INCORRECT_HANDLE_TYPE) }
    }

    pub(crate) fn request(&mut self, h: HInternet) -> Result<(&mut Common, &mut Request), u32> {
        let Inet { common, object } = self.any(h)?;
        if let Object::Request(r) = object { Ok((common, r)) } else { Err(ERROR_INCORRECT_HANDLE_TYPE) }
    }

    /// The user agent of the session that `h` is or was made from.
    pub(crate) fn agent_of(&mut self, h: HInternet) -> Result<Bytes, u32> {
        let mut inet = self.any(h)?;
        loop {
            match (&inet.object, inet.common.parent) {
                (Object::Session(s), _) => return copy(&s.agent),
                (_, Some(parent)) => inet = self.again(parent)?,
                (_, None) => return Ok(bytes()),
            }
        }
    }
}

/// A request that one call uses, until this drops.
#[must_use = "the request is free when this drops"]
pub(crate) struct Claim {
    key: Key,
    pub id: RequestId,
}

impl Claim {
    /// `f` on the request, if the program has not closed it.
    pub(crate) fn update<R>(&self, f: impl FnOnce(&mut Request) -> R) -> Result<R, u32> {
        match HANDLES.lock().again(self.key)?.object {
            Object::Request(ref mut request) => Ok(f(request)),
            _ => Err(ERROR_INVALID_HANDLE),
        }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        // Closed since: there is nothing to give back.
        let _ = self.update(|request| request.claimed = false);
    }
}
