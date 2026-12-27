//! Connection points: who listens to a font or a picture (D1320).

use com::guid::of;
use com::hr;
use guest_common::interface;
use guest_common::object::{self, Class, Com, Item, OK, Shared, create, write_guid};
use guest_common::ptr::{GuestPtr, write_ptr, write_u32};
use guest_common::sync::SpinLock;
use nt_types::Ptr;
use nt_types::abi::{ConnectData, IConnectionPointVtbl};

use crate::base::{HEAP, Vector, clear, enumerate, place, push};
use crate::imports::ProcessHeap;

pub const IID_ICONNECTIONPOINTCONTAINER: [u8; 16] = in_ocidl(0xB196_B284);
const IID_ICONNECTIONPOINT: [u8; 16] = in_ocidl(0xB196_B286);
const IID_IENUMCONNECTIONPOINTS: [u8; 16] = in_ocidl(0xB196_B285);
const IID_IENUMCONNECTIONS: [u8; 16] = in_ocidl(0xB196_B287);

const fn in_ocidl(d1: u32) -> [u8; 16] {
    of(d1, 0xBAB4, 0x101A, [0xB6, 0x9C, 0x00, 0xAA, 0x00, 0x34, 0x1D, 0x07])
}

const CONNECT_E_NOCONNECTION: u32 = 0x8004_0200;
const CONNECT_E_CANNOTCONNECT: u32 = 0x8004_0202;

/// One listener. It is counted by itself, so that a list of them is copied
/// without a call to any.
struct Listener(Com);
impl Class for Listener {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [object::inner_vtable::<Self>()]
    }
    fn find(&self, _iid: &[u8; 16]) -> Option<usize> {
        None
    }
}

struct List {
    last: u32,
    all: Vector<(u32, Shared<Listener>)>,
}

/// The listeners of one interface.
pub struct Listeners {
    iid: [u8; 16],
    list: SpinLock<List>,
}

impl Class for Listeners {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [object::inner_vtable::<Self>()]
    }
    fn find(&self, _iid: &[u8; 16]) -> Option<usize> {
        None
    }
}

impl Listeners {
    pub fn of(iid: [u8; 16]) -> Result<Shared<Listeners>, u32> {
        create(Listeners { iid, list: SpinLock::new(List { last: 0, all: Vector::new_in(HEAP) }) })
    }

    fn all(&self) -> Result<Vector<(u32, Shared<Listener>)>, u32> {
        self.list.with(|l| {
            let mut v = Vector::new_in(HEAP);
            v.try_reserve_exact(l.all.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
            v.extend(l.all.iter().cloned());
            Ok(v)
        })
    }

    /// Call `tell` with each listener there is now.
    pub fn each(&self, mut tell: impl FnMut(u64)) {
        for (_, l) in self.all().into_iter().flatten() {
            tell(l.0.addr());
        }
    }
}

/// What a class whose objects have listeners shows: `IConnectionPointContainer`
/// as interface `$i`.
macro_rules! container {
    ($name:ident for $class:ty[$i:literal]) => {
        guest_common::interface! {
            /// Its `IConnectionPointContainer`.
            pub $name: IConnectionPointContainerVtbl for $class[$i] {
                fn enum_connection_points(s, out: P) {
                    let out = $crate::base::clear(out)?;
                    $crate::connect::points(&s.points, &s.interface($i))?.give(out);
                    guest_common::object::OK
                }
                fn find_connection_point(s, iid: P, out: P) {
                    let out = $crate::base::clear(out)?;
                    $crate::connect::find(&s.points, &s.interface($i), $crate::base::place(iid)?)?.give(out);
                    guest_common::object::OK
                }
            }
        }
    };
}
pub(crate) use container;

/// `EnumConnectionPoints`.
pub fn points(all: &[Shared<Listeners>], container: &Com) -> Result<Com, u32> {
    let mut v = Vector::new_in(HEAP);
    for l in all {
        push(&mut v, OnePoint(point(l, container)?))?;
    }
    enumerate(v)
}

/// `FindConnectionPoint`.
pub fn find(all: &[Shared<Listeners>], container: &Com, iid: u64) -> Result<Com, u32> {
    let iid = object::read_guid(iid);
    point(all.iter().find(|l| l.iid == iid).ok_or(CONNECT_E_NOCONNECTION)?, container)
}

fn point(l: &Shared<Listeners>, container: &Com) -> Result<Com, u32> {
    Ok(create(Point { listeners: l.clone(), container: container.clone() })?.into_interface(0))
}

/// A connection point as a program has it: it keeps the object.
struct Point {
    listeners: Shared<Listeners>,
    container: Com,
}

impl Class for Point {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [PointVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_ICONNECTIONPOINT).then_some(0)
    }
}

interface! {
    PointVt: IConnectionPointVtbl for Point[0] {
        fn get_connection_interface(s, iid: P) {
            write_guid(place(iid)?, &s.listeners.iid);
            OK
        }
        fn get_connection_point_container(s, out: P) {
            s.container.clone().give(clear(out)?);
            OK
        }
        fn advise(s, sink: P, cookie: P) {
            let (sink, cookie) = (place(sink)?, place(cookie)?);
            write_u32(cookie, 0);
            let sink = object::query(sink, &s.listeners.iid).map_err(|_| CONNECT_E_CANNOTCONNECT)?;
            let sink = create(Listener(sink))?;
            let id = s.listeners.list.with(|l| {
                l.last = l.last.checked_add(1).ok_or(hr::E_OUTOFMEMORY)?;
                push(&mut l.all, (l.last, sink)).map(|()| l.last)
            })?;
            write_u32(cookie, id);
            OK
        }
        fn unadvise(s, cookie: u32) {
            // It is released after the list is let go.
            let gone = s.listeners.list.with(|l| {
                l.all.iter().position(|(id, _)| *id == cookie).map(|i| l.all.remove(i))
            });
            gone.map(|_| 0).ok_or(CONNECT_E_NOCONNECTION)
        }
        fn enum_connections(s, out: P) {
            let out = clear(out)?;
            let mut v = Vector::new_in(HEAP);
            for (cookie, l) in s.listeners.all()? {
                push(&mut v, Connection(cookie, l.0.clone()))?;
            }
            enumerate(v)?.give(out);
            OK
        }
    }
}

#[derive(Clone)]
struct OnePoint(Com);
impl Item for OnePoint {
    const IID: [u8; 16] = IID_IENUMCONNECTIONPOINTS;
    const SIZE: usize = size_of::<Ptr>();
    type Heap = ProcessHeap;
    fn give(&self, at: u64) -> Result<(), u32> {
        self.0.clone().give(at);
        Ok(())
    }
    fn undo(at: u64) {
        drop(Com::from_raw(guest_common::ptr::read_ptr(at)));
        write_ptr(at, 0);
    }
}

#[derive(Clone)]
struct Connection(u32, Com);
impl Item for Connection {
    const IID: [u8; 16] = IID_IENUMCONNECTIONS;
    const SIZE: usize = size_of::<ConnectData>();
    type Heap = ProcessHeap;
    fn give(&self, at: u64) -> Result<(), u32> {
        let sink = nt_types::narrow(self.1.clone().into_raw());
        GuestPtr::<ConnectData>::new(at).write(ConnectData { sink, cookie: self.0, ..Default::default() });
        Ok(())
    }
    fn undo(at: u64) {
        drop(Com::from_raw(nt_types::wide(GuestPtr::<ConnectData>::new(at).read().sink)));
    }
}
