//! Connection points: who listens to a font or a picture (D1320, D1491).
//!
//! A program's listener is called and released while no lock is held. The list
//! is gone through as it is at each step, as on Windows (native run D24): who
//! leaves while the others are told is not told, and who joins is.

use com::hr;
use guest_common::com::{
    Com, Guid, IConnectionPoint, IConnectionPointContainer, IDispatch, IEnumConnectionPoints, IEnumConnections,
    IFontEventsDisp, IPropertyNotifySink, IUnknown, Identified,
};
use guest_common::object::{Answer, Item, OK, Shared, Weak, check, create};
use guest_common::ptr::GuestPtr;
use guest_common::sync::SpinLock;
use guest_common::{class, implement};
use nt_types::abi::{ConnectData, DispParams};

use crate::base::{HEAP, Vector, cleared, enumerate, push, there, with_room};
use crate::bstr::Bstr;
use crate::font::Font;
use crate::imports::ProcessHeap;
use crate::picture::Picture;
use crate::variant::Held;

const CONNECT_E_NOCONNECTION: u32 = 0x8004_0200;
const CONNECT_E_CANNOTCONNECT: u32 = 0x8004_0202;

/// What a connection point's listeners are told through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Properties,
    FontEvents,
}

impl Kind {
    const fn iid(self) -> Guid {
        match self {
            Kind::Properties => IPropertyNotifySink::IID,
            Kind::FontEvents => IFontEventsDisp::IID,
        }
    }

    /// The program's object as a listener.
    fn sink(self, p: GuestPtr<IUnknown>) -> Result<Sink, u32> {
        match self {
            Kind::Properties => p.query().map(Sink::Properties),
            Kind::FontEvents => p.query().map(Sink::FontEvents),
        }
    }
}

enum Sink {
    Properties(Com<IPropertyNotifySink>),
    FontEvents(Com<IFontEventsDisp>),
}

impl Sink {
    /// Tell it that the property `id`, of this name, changed. What it answers is
    /// of no interest.
    fn changed(&self, id: i32, name: &str) {
        match self {
            Sink::Properties(sink) => _ = sink.ptr().on_changed(id),
            Sink::FontEvents(sink) => _ = font_changed(sink.ptr().base(), name),
        }
    }

    fn unknown(&self) -> Com<IUnknown> {
        match self {
            Sink::Properties(sink) => sink.clone().into_base(),
            Sink::FontEvents(sink) => sink.clone().into_base().into_base(),
        }
    }
}

/// `IFontEventsDisp::FontChanged(PropertyName)`. It gets no place for a result, an
/// exception or the number of a wrong argument (native run D24).
fn font_changed(sink: GuestPtr<IDispatch>, name: &str) -> Answer {
    const DISPID_FONT_CHANGED: i32 = 9;
    const DISPATCH_METHOD: u16 = 1;
    let mut name = Held::of_text(Bstr::new(&crate::class::text(name)?)?);
    let mut params = DispParams { args: name.at().arg(), arg_count: 1, ..DispParams::default() };
    let mut iid = Guid::default();
    check(sink.invoke(
        DISPID_FONT_CHANGED,
        GuestPtr::of(&mut iid),
        0,
        DISPATCH_METHOD,
        GuestPtr::of(&mut params),
        GuestPtr::null(),
        GuestPtr::null(),
        GuestPtr::null(),
    ))
}

/// One listener. It is counted by itself, so that taking one from the list calls
/// none of the program's code.
struct Listener(Sink);

class! { Listener in ProcessHeap { IUnknown } }

/// What a listener is known by, from 1 on; none comes back.
type Cookie = u32;

struct List {
    /// Its object is there.
    open: bool,
    last: Cookie,
    /// By their cookies, the lowest first.
    all: Vector<(Cookie, Shared<Listener>)>,
}

/// The object that is listened to. A connection point does not keep it (native run
/// D24).
#[derive(Debug)]
pub enum Owner {
    Font(Weak<Font>),
    Picture(Weak<Picture>),
}

impl Owner {
    fn container(&self) -> Option<Com<IConnectionPointContainer>> {
        match self {
            Owner::Font(font) => font.get().map(Shared::into_com),
            Owner::Picture(picture) => picture.get().map(Shared::into_com),
        }
    }

    fn clear(&self) {
        match self {
            Owner::Font(font) => font.clear(),
            Owner::Picture(picture) => picture.clear(),
        }
    }
}

/// The listeners of one kind that an object has.
#[derive(Debug)]
pub struct Listeners {
    kind: Kind,
    owner: Owner,
    list: SpinLock<List>,
}

class! { Listeners in ProcessHeap { IUnknown } }

impl Listeners {
    /// Those of an object that is not there yet: `owner` points at nothing.
    pub fn of(kind: Kind, owner: Owner) -> Result<Shared<Listeners>, u32> {
        let list = List { open: true, last: 0, all: Vector::new_in(HEAP) };
        create(Listeners { kind, owner, list: SpinLock::new(list) })
    }

    pub fn owner(&self) -> &Owner {
        &self.owner
    }

    /// The object goes: its listeners are released, and there are no more.
    pub fn close(&self) {
        self.owner.clear();
        let gone = self.list.with(|l| {
            l.open = false;
            core::mem::replace(&mut l.all, Vector::new_in(HEAP))
        });
        drop(gone);
    }

    /// The first listener after the one known by `last`.
    fn after(&self, last: Cookie) -> Option<(Cookie, Shared<Listener>)> {
        self.list.with(|l| l.all.iter().find(|(cookie, _)| *cookie > last).cloned())
    }

    /// Tell the listeners that the property `id`, of this name, changed.
    pub fn changed(&self, id: i32, name: &str) {
        let mut last = 0;
        while let Some((cookie, listener)) = self.after(last) {
            listener.0.changed(id, name);
            last = cookie;
        }
    }

    fn add(&self, sink: Sink) -> Result<Cookie, u32> {
        // A listener that is not added is released after the lock.
        let mut listener = Some(create(Listener(sink))?);
        with_room(
            &self.list,
            |l| &mut l.all,
            |l| {
                if !l.open {
                    return Err(CONNECT_E_CANNOTCONNECT);
                }
                l.last = l.last.checked_add(1).ok_or(hr::E_OUTOFMEMORY)?;
                l.all.extend(listener.take().map(|listener| (l.last, listener)));
                Ok(l.last)
            },
        )?
    }

    fn remove(&self, cookie: Cookie) -> Option<Shared<Listener>> {
        self.list.with(|l| {
            let i = l.all.iter().position(|(c, _)| *c == cookie)?;
            Some(l.all.remove(i).1)
        })
    }

    fn connections(&self) -> Result<Vector<Connection>, u32> {
        let (mut v, mut last) = (Vector::new_in(HEAP), 0);
        while let Some((cookie, listener)) = self.after(last) {
            push(&mut v, Connection(cookie, listener))?;
            last = cookie;
        }
        Ok(v)
    }
}

/// `IConnectionPointContainer` of a class whose objects have `points`.
macro_rules! container {
    ($class:ident) => {
        guest_common::implement! {
            /// Its `IConnectionPointContainer`.
            IConnectionPointContainer for $class {
                fn enum_connection_points(s, out: GuestPtr<GuestPtr<guest_common::com::IEnumConnectionPoints>>) {
                    $crate::connect::enumerate_points(&s.points, out)
                }
                fn find_connection_point(
                    s, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<guest_common::com::IConnectionPoint>>,
                ) {
                    $crate::connect::find_point(&s.points, iid, out)
                }
            }
        }
    };
}
pub(crate) use container;

/// `EnumConnectionPoints`.
pub fn enumerate_points(points: &[Shared<Listeners>], out: GuestPtr<GuestPtr<IEnumConnectionPoints>>) -> Answer {
    cleared(out)?;
    let mut v = Vector::new_in(HEAP);
    points.iter().try_for_each(|l| push(&mut v, OnePoint(point(l)?)))?;
    enumerate(v)?.give(out);
    OK
}

/// `FindConnectionPoint`.
pub fn find_point(
    points: &[Shared<Listeners>],
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IConnectionPoint>>,
) -> Answer {
    cleared(out)?;
    let iid = there(iid)?.read();
    point(points.iter().find(|l| l.kind.iid() == iid).ok_or(CONNECT_E_NOCONNECTION)?)?.give(out);
    OK
}

fn point(l: &Shared<Listeners>) -> Result<Com<IConnectionPoint>, u32> {
    Ok(create(Point(l.clone()))?.into_com())
}

/// A connection point as a program has it.
struct Point(Shared<Listeners>);

class! { Point in ProcessHeap { IConnectionPoint } }

implement! {
    IConnectionPoint for Point {
        fn get_connection_interface(s, out: GuestPtr<Guid>) {
            there(out)?.write(s.0.kind.iid());
            OK
        }
        fn get_connection_point_container(s, out: GuestPtr<GuestPtr<IConnectionPointContainer>>) {
            cleared(out)?;
            // The object is gone (inferred: no run has asked).
            s.0.owner.container().ok_or(hr::E_UNEXPECTED)?.give(out);
            OK
        }
        fn advise(s, sink: GuestPtr<IUnknown>, cookie: GuestPtr<u32>) {
            let (sink, cookie) = (there(sink)?, there(cookie)?);
            cookie.write(0);
            let sink = s.0.kind.sink(sink).map_err(|_| CONNECT_E_CANNOTCONNECT)?;
            cookie.write(s.0.add(sink)?);
            OK
        }
        fn unadvise(s, cookie: u32) { s.0.remove(cookie).map(|_| 0).ok_or(CONNECT_E_NOCONNECTION) }
        fn enum_connections(s, out: GuestPtr<GuestPtr<IEnumConnections>>) {
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            cleared(out)?;
            enumerate(s.0.connections()?)?.give(out);
            OK
        }
    }
}

struct OnePoint(Com<IConnectionPoint>);
impl Item for OnePoint {
    type Enumerates = IEnumConnectionPoints;
    type Heap = ProcessHeap;
    fn give(&self) -> Result<GuestPtr<IConnectionPoint>, u32> {
        Ok(self.0.clone().into_raw())
    }
    fn undo(point: GuestPtr<IConnectionPoint>) {
        drop(Com::from_raw(point));
    }
}

struct Connection(Cookie, Shared<Listener>);
impl Item for Connection {
    type Enumerates = IEnumConnections;
    type Heap = ProcessHeap;
    fn give(&self) -> Result<ConnectData, u32> {
        let sink = self.1.0.unknown().into_raw();
        Ok(ConnectData { sink: sink.arg(), cookie: self.0, ..Default::default() })
    }
    fn undo(c: ConnectData) {
        drop(Com::<IUnknown>::from_raw(GuestPtr::new(nt_types::wide(c.sink))));
    }
}
