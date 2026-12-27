//! Stubs (D320, D1481): how other apartments have an object of one. A stub
//! holds the object for the references that marshal data, proxies and
//! `CoLockObjectExternal` have, and makes their calls in its apartment.
//!
//! A lock here is never held while a program's object is released: whatever is
//! taken out of a table or a stub drops after the lock is let go.

use core::sync::atomic::{AtomicU64, Ordering};

use com::hr;
use guest_common::class;
use guest_common::com::{
    Com, Guid, IClassFactory, IExternalConnection, ISequentialStream, IStream, IUnknown, Identified,
};
use guest_common::object::{Shared, create};
use guest_common::sync::SpinLock;
use nt_types::abi::StatStg;

use crate::apt::{self, Apt, MtaUser};
use crate::base::{self, List, made, ts};
use crate::call::{Reply, called};
use crate::imports::{ProcessHeap, RwLock};
use crate::marshal;
use crate::ptr::GuestPtr;

// ------------------------------------------------------------ an object held

/// A reference to an object that anybody may let go of: that is done in the
/// object's apartment.
#[derive(Debug)]
pub struct Held {
    /// The reference; `end` takes it back.
    object: GuestPtr<IUnknown>,
    home: Apt,
}

class! { Held in ProcessHeap { IUnknown }
    fn end(&self) {
        if let Some(object) = Com::from_raw(self.object) {
            apt::release_at(self.home, object);
        }
    }
}

impl Held {
    pub fn new(object: Com<IUnknown>, home: Apt) -> Result<Shared<Held>, u32> {
        create(Held { object: object.into_raw(), home })
    }

    /// The object, for as long as this is held.
    pub fn object(&self) -> GuestPtr<IUnknown> {
        self.object
    }

    pub fn home(&self) -> Apt {
        self.home
    }
}

// ------------------------------------------------------------ a stub

/// An object's stub in its apartment. There is one for each object that has
/// references of others, from the first to the last.
#[derive(Debug)]
pub struct Stub {
    /// Its number, which never comes back.
    oid: u64,
    /// The object's `IUnknown`, to know it by.
    identity: GuestPtr<IUnknown>,
    home: Apt,
    state: SpinLock<State>,
}

class! { Stub in ProcessHeap { IUnknown } }

#[derive(Debug)]
enum State {
    Live {
        held: Shared<Held>,
        /// The stub of an object that a call's thread made keeps the
        /// multithreaded apartment, which nobody else may be in (D322). It
        /// drops after the object.
        _member: Option<MtaUser>,
        counted: u32,
        weak: u32,
    },
    Closed(Why),
}

/// Why a stub no longer has its object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The last reference is gone (native run D2, 52150303458: weak marshal
    /// data that outlived it).
    Gone,
    /// `CoDisconnectObject`.
    Disconnected,
    /// The apartment ended.
    ApartmentEnded,
}

impl Why {
    pub fn hr(self) -> u32 {
        match self {
            Why::Gone => hr::CO_E_OBJNOTREG,
            Why::Disconnected => hr::CO_E_OBJNOTCONNECTED,
            Why::ApartmentEnded => hr::RPC_E_SERVER_DIED_DNE,
        }
    }
}

/// How a reference keeps the object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The object stays as long as one of these is there.
    Counted,
    /// Weak marshal data's: it keeps an object that has no counted reference
    /// yet, and none once the last counted one is gone.
    Weak,
}

/// A reference to a stub's object, given back when it drops.
#[derive(Debug)]
#[must_use = "the reference is given back when it drops"]
pub struct Reference {
    stub: Shared<Stub>,
    kind: Kind,
}

impl Reference {
    pub fn new(stub: &Shared<Stub>, kind: Kind) -> Result<Reference, Why> {
        stub.state.with(|state| match state {
            State::Live { counted, weak, .. } => {
                match kind {
                    Kind::Counted => *counted += 1,
                    Kind::Weak => *weak += 1,
                }
                Ok(())
            }
            State::Closed(why) => Err(*why),
        })?;
        Ok(Reference { stub: stub.clone(), kind })
    }

    pub fn stub(&self) -> &Shared<Stub> {
        &self.stub
    }
}

impl Drop for Reference {
    fn drop(&mut self) {
        let last = self.stub.state.with(|state| {
            let State::Live { counted, weak, .. } = state else { return None };
            let last = match self.kind {
                Kind::Counted => {
                    *counted -= 1;
                    *counted == 0
                }
                Kind::Weak => {
                    *weak -= 1;
                    *weak == 0 && *counted == 0
                }
            };
            last.then(|| core::mem::replace(state, State::Closed(Why::Gone)))
        });
        self.stub.closed(last);
    }
}

impl Stub {
    pub fn oid(&self) -> u64 {
        self.oid
    }

    pub fn home(&self) -> Apt {
        self.home
    }

    /// The object's address, for the program to look at; it may be gone.
    pub fn identity(&self) -> GuestPtr<IUnknown> {
        self.identity
    }

    pub fn is_live(&self) -> bool {
        self.state.with(|state| matches!(state, State::Live { .. }))
    }

    /// The object, which stays while the answer is held.
    pub fn held(&self) -> Result<Shared<Held>, Why> {
        self.state.with(|state| match state {
            State::Live { held, .. } => Ok(held.clone()),
            State::Closed(why) => Err(*why),
        })
    }

    /// Let go of the object, whatever references there are.
    fn close(&self, why: Why) {
        let was = self
            .state
            .with(|state| matches!(state, State::Live { .. }).then(|| core::mem::replace(state, State::Closed(why))));
        self.closed(was);
    }

    /// The stub was closed if there is a state that it `was` in before.
    fn closed(&self, was: Option<State>) {
        if was.is_some() {
            let entry = {
                let mut all = STUBS.write();
                all.take(|s| s.oid == self.oid)
            };
            drop(entry);
        }
        drop(was);
    }

    fn is_of(&self, identity: GuestPtr<IUnknown>, home: Apt) -> bool {
        self.identity == identity && self.home == home
    }
}

/// The stubs that are live, or were a moment ago.
static STUBS: RwLock<List<Shared<Stub>>> = RwLock::new(List::new());

/// A reference to the stub that `all` has for an object.
fn known(all: &[Shared<Stub>], identity: GuestPtr<IUnknown>, home: Apt, kind: Kind) -> Option<Reference> {
    all.iter().filter(|s| s.is_of(identity, home)).find_map(|s| Reference::new(s, kind).ok())
}

/// A reference to the stub, made if there is none, of the object of apartment
/// `home` whose `IUnknown` is `identity`.
pub fn of(identity: Com<IUnknown>, home: Apt, kind: Kind) -> Result<Reference, u32> {
    let there = {
        let all = STUBS.read();
        known(&all, identity.ptr(), home, kind)
    };
    match there {
        Some(reference) => Ok(reference),
        None => of_held(Held::new(identity, home)?, kind),
    }
}

/// [`of`], for an object that is held already.
pub fn of_held(held: Shared<Held>, kind: Kind) -> Result<Reference, u32> {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let (identity, home) = (held.object, held.home);
    let member = if home.is_mta() && base::ts_get(ts::worker) != 0 {
        Some(MtaUser::join(Some(home), true).ok_or(hr::RPC_E_SERVER_DIED_DNE)?)
    } else {
        None
    };
    let new = create(Stub {
        oid: LAST.fetch_add(1, Ordering::Relaxed) + 1,
        identity,
        home,
        state: SpinLock::new(State::Live { held, _member: member, counted: 0, weak: 0 }),
    })?;
    // It is there before others can find the stub, whose last reference may be
    // one of theirs. If it is not the answer, it closes the new stub.
    let first = Reference::new(&new, kind).map_err(Why::hr)?;
    let mut all = STUBS.write();
    // Another thread may have made one since.
    if let Some(theirs) = known(&all, identity, home, kind) {
        drop(all);
        return Ok(theirs);
    }
    // Asked with the lock held: an apartment that ends later finds the stub.
    let entered = if apt::is_alive(home) {
        // What comes back is only the table's reference.
        all.push(new).map_err(|_entry| hr::E_OUTOFMEMORY)
    } else {
        Err(hr::RPC_E_SERVER_DIED_DNE)
    };
    drop(all);
    entered.map(|()| first)
}

/// Apartment `a` has ended: nobody reaches its objects any more, and they are
/// let go of here.
pub fn apartment_ended(a: Apt) {
    loop {
        let next = {
            let all = STUBS.read();
            all.iter().find(|s| s.home == a && s.is_live()).cloned()
        };
        let Some(stub) = next else { break };
        stub.close(Why::ApartmentEnded);
    }
    unlock_all(|stub| stub.home == a);
    marshal::apartment_ended(a);
}

// ------------------------------------------------------------ what the program does with an object's stub

/// `CoLockObjectExternal`'s references.
static LOCKS: RwLock<List<Reference>> = RwLock::new(List::new());

fn unlock_one(wanted: impl Fn(&Stub) -> bool) -> Option<Reference> {
    let mut all = LOCKS.write();
    all.take(|lock| wanted(&lock.stub))
}

fn unlock_all(wanted: impl Fn(&Stub) -> bool) {
    while let Some(lock) = unlock_one(&wanted) {
        drop(lock);
    }
}

/// `HRESULT CoDisconnectObject(LPUNKNOWN pUnk, DWORD dwReserved)`: the
/// object's stub in the calling apartment goes (native run D2, 52150303458:
/// another apartment's stays); proxies keep the interfaces they have, new calls
/// are `CO_E_OBJNOTCONNECTED` (run r5).
#[unsafe(no_mangle)]
pub extern "system" fn CoDisconnectObject(object: GuestPtr<IUnknown>, _reserved: u32) -> u32 {
    if object.is_null() {
        return hr::E_INVALIDARG;
    }
    if let (Some(here), Ok(identity)) = (apt::current(), object.query::<IUnknown>()) {
        disconnect(identity.ptr(), here);
    }
    hr::S_OK
}

/// The stub goes that the object of apartment `here` whose `IUnknown` is
/// `identity` has. The object itself is not called for it.
pub fn disconnect(identity: GuestPtr<IUnknown>, here: Apt) {
    let stub = {
        let all = STUBS.read();
        all.iter().find(|s| s.is_of(identity, here)).cloned()
    };
    if let Some(stub) = stub {
        stub.close(Why::Disconnected);
    }
    // The locks of CoLockObjectExternal do not outlive it.
    unlock_all(|stub| stub.is_of(identity, here));
}

/// `HRESULT CoLockObjectExternal(LPUNKNOWN pUnk, BOOL fLock, BOOL
/// fLastUnlockReleases)`: a reference to the object's stub, so that the object
/// lives until it is unlocked, disconnected or its apartment ends; an
/// object with `IExternalConnection` is told.
#[unsafe(no_mangle)]
pub extern "system" fn CoLockObjectExternal(object: GuestPtr<IUnknown>, lock: u32, last_closes: u32) -> u32 {
    if object.is_null() {
        return hr::E_INVALIDARG;
    }
    let Some(here) = apt::current() else { return hr::CO_E_NOTINITIALIZED };
    let identity = match object.query::<IUnknown>() {
        Ok(identity) => identity,
        Err(e) => return e,
    };
    const EXTCONN_STRONG: u32 = 1;
    if lock == 0 {
        let Some(lock) = unlock_one(|stub| stub.identity == identity.ptr()) else {
            // More unlocks than locks are no error (native run r1).
            return hr::S_OK;
        };
        if let Ok(connection) = object.query::<IExternalConnection>() {
            connection.ptr().release_connection(EXTCONN_STRONG, 0, last_closes);
        }
        drop(lock);
        return hr::S_OK;
    }
    let refused = match of(identity, here, Kind::Counted) {
        Ok(reference) => {
            let mut all = LOCKS.write();
            all.push(reference).err()
        }
        Err(e) => return e,
    };
    if refused.is_some() {
        return hr::E_OUTOFMEMORY;
    }
    if let Ok(connection) = object.query::<IExternalConnection>() {
        connection.ptr().add_connection(EXTCONN_STRONG, 0);
    }
    hr::S_OK
}

// ------------------------------------------------------------ calls

/// A method of a stub's object that a proxy calls. The pointers are the
/// caller's own: all is in one process.
#[derive(Clone, Debug)]
pub enum Method {
    /// Whether it has an interface.
    Query(Guid),
    CreateInstance(Guid),
    Read {
        data: GuestPtr<u8>,
        len: u32,
        read: GuestPtr<u32>,
    },
    Write {
        data: GuestPtr<u8>,
        len: u32,
        written: GuestPtr<u32>,
    },
    Seek {
        distance: i64,
        origin: u32,
        position: GuestPtr<u64>,
    },
    SetSize(u64),
    Commit(u32),
    Revert,
    LockRegion {
        at: u64,
        len: u64,
        kind: u32,
    },
    UnlockRegion {
        at: u64,
        len: u64,
        kind: u32,
    },
    Stat {
        out: GuestPtr<StatStg>,
        flag: u32,
    },
    Clone,
}

impl Method {
    /// The interface and the method's place in it, as a message filter hears of
    /// it; `None` for COM's own question, which none sees.
    pub fn slot(&self) -> Option<(Guid, u16)> {
        let slot = match self {
            Method::Query(_) => return None,
            Method::CreateInstance(_) => return Some((IClassFactory::IID, 3)),
            Method::Read { .. } => 3,
            Method::Write { .. } => 4,
            Method::Seek { .. } => 5,
            Method::SetSize(_) => 6,
            Method::Commit(_) => 8,
            Method::Revert => 9,
            Method::LockRegion { .. } => 10,
            Method::UnlockRegion { .. } => 11,
            Method::Stat { .. } => 12,
            Method::Clone => 13,
        };
        Some((IStream::IID, slot))
    }
}

/// `QueryInterface` of a program's object in a call: an exception is
/// `RPC_E_SERVERFAULT`.
fn ask<I: Identified>(object: GuestPtr<IUnknown>) -> Result<Com<I>, u32> {
    let mut iid = I::IID;
    let iid = GuestPtr::of(&mut iid);
    made(|out| called(|| object.query_interface(iid, out)))
}

impl Stub {
    /// Make a call of a proxy's, on a thread of the object's apartment.
    pub fn serve(&self, method: &Method) -> Result<Reply, u32> {
        let held = self.held().map_err(Why::hr)?;
        let object = held.object;
        let stream = || ask::<IStream>(object);
        let answer = match *method {
            Method::Query(mut iid) => {
                let mut out = GuestPtr::<IUnknown>::null();
                let (iid, to) = (GuestPtr::of(&mut iid), GuestPtr::of(&mut out));
                let answer = called(|| object.query_interface(iid, to))?;
                drop(Com::from_raw(out));
                answer
            }
            Method::CreateInstance(mut iid) => {
                let factory = ask::<IClassFactory>(object)?;
                let (factory, wanted) = (factory.ptr(), GuestPtr::of(&mut iid));
                let new = made(|out| called(|| factory.create_instance(GuestPtr::null(), wanted, out)))?;
                return marshal::cross(new.ptr(), &iid).map(Reply::from);
            }
            Method::Clone => {
                let stream = stream()?;
                let new = made(|out| called(|| stream.ptr().clone(out)))?;
                return marshal::cross(new.ptr().cast(), &IStream::IID).map(Reply::from);
            }
            Method::Read { data, len, read } => {
                let stream = ask::<ISequentialStream>(object)?;
                called(|| stream.ptr().read_bytes(data, len, read))?
            }
            Method::Write { data, len, written } => {
                let stream = ask::<ISequentialStream>(object)?;
                called(|| stream.ptr().write_bytes(data, len, written))?
            }
            Method::Seek { distance, origin, position } => {
                let stream = stream()?;
                called(|| stream.ptr().seek(distance, origin, position))?
            }
            Method::SetSize(size) => {
                let stream = stream()?;
                called(|| stream.ptr().set_size(size))?
            }
            Method::Commit(flags) => {
                let stream = stream()?;
                called(|| stream.ptr().commit(flags))?
            }
            Method::Revert => {
                let stream = stream()?;
                called(|| stream.ptr().revert())?
            }
            Method::LockRegion { at, len, kind } => {
                let stream = stream()?;
                called(|| stream.ptr().lock_region(at, len, kind))?
            }
            Method::UnlockRegion { at, len, kind } => {
                let stream = stream()?;
                called(|| stream.ptr().unlock_region(at, len, kind))?
            }
            Method::Stat { out, flag } => {
                let stream = stream()?;
                called(|| stream.ptr().stat(out, flag))?
            }
        };
        Ok(answer.into())
    }
}
