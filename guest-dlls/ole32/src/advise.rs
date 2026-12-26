//! Who wants to hear of an object: the advise holders (P14, D1319).

use com::guid::{IID_IDATAADVISEHOLDER, IID_IENUMSTATDATA, IID_IOLEADVISEHOLDER};
use com::hr;
use guest_common::interface;
use guest_common::invoke;
use guest_common::object::{Answer, Class, Com, Item, OK, code, create};
use nt_types::abi::{
    IAdviseSinkVtbl, IDataAdviseHolderVtbl, IDataObjectVtbl, IOleAdviseHolderVtbl, StatData, StgMedium,
};
use nt_types::{Ptr, narrow, wide};

use crate::base::{HEAP, Vector, enumerate, give, push};
use crate::clipboard::asked;
use crate::enums::Format;
use crate::imports::{CoTaskBlock, ProcessHeap};
use crate::medium::Medium;
use crate::ptr::{self, GuestPtr, Monitor, addr_of};

pub const ADVF_NODATA: u32 = 1;
pub const ADVF_PRIMEFIRST: u32 = 2;
pub const ADVF_ONLYONCE: u32 = 4;
pub const ADVFCACHE_ONSAVE: u32 = 0x20;
pub const ADVF_DATAONSTOP: u32 = 0x40;

/// An `IAdviseSink` method; they answer nothing.
macro_rules! tell {
    ($sink:expr, $m:ident ( $($a:expr),* )) => {
        // What is in the register is no result.
        let _: Answer = invoke!($sink.addr(), IAdviseSinkVtbl.$m($($a),*));
    };
}
pub(crate) use tell;

// ------------------------------------------------------------ changes of the data

/// A connection of `IDataObject::DAdvise`.
struct Wish {
    id: u32,
    format: Format,
    advf: u32,
    sink: Com,
    /// Its connection with the running object, or 0.
    there: u32,
}

#[derive(Default)]
struct Ids(u32);

impl Ids {
    fn next(&mut self) -> u32 {
        self.0 += 1;
        self.0
    }
}

/// The connections for data.
pub struct DataSinks(Monitor<(Ids, Vector<Wish>)>);

/// One connection's copy, so that a sink is called while the list is free.
fn copy(w: &Wish) -> Result<Wish, u32> {
    Ok(Wish { id: w.id, format: w.format.try_clone()?, advf: w.advf, sink: w.sink.clone(), there: w.there })
}

/// Tell `w`'s sink, with the data unless it does not want it.
fn notify(object: u64, w: &Wish, with_data: bool) {
    let mut etc = w.format.in_place();
    let data = Com::of(object).filter(|_| with_data).and_then(|o| Medium::get(&o, &etc).ok());
    let mut none = StgMedium::default();
    let medium = data.as_ref().map_or(addr_of(&mut none), Medium::at);
    tell!(w.sink, on_data_change(addr_of(&mut etc), medium));
}

impl Default for DataSinks {
    fn default() -> DataSinks {
        DataSinks(Monitor::new((Ids(0), Vector::new_in(HEAP))))
    }
}

impl core::fmt::Debug for DataSinks {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("DataSinks")
    }
}

impl DataSinks {
    fn list<R>(&self, f: impl FnOnce(&mut (Ids, Vector<Wish>)) -> R) -> Result<R, u32> {
        self.0.with(f).ok_or(hr::E_UNEXPECTED)
    }

    /// A new connection's number. `object` is the data object to ask for
    /// the first data, or 0 while there is none.
    pub fn add(&self, object: u64, etc: u64, advf: u32, sink: u64) -> Result<u32, u32> {
        let format = Format::of(asked(etc)?)?;
        let sink = Com::of(sink).ok_or(hr::E_INVALIDARG)?;
        let id = self.list(|l| l.0.next())?;
        let w = Wish { id, format, advf, sink, there: 0 };
        if advf & ADVF_PRIMEFIRST != 0 && object != 0 {
            notify(object, &w, advf & ADVF_NODATA == 0);
            if advf & ADVF_ONLYONCE != 0 {
                return Ok(id);
            }
        }
        self.list(|l| push(&mut l.1, w))??;
        Ok(id)
    }

    pub fn remove(&self, id: u32) -> Answer {
        let gone = self.list(|l| l.1.iter().position(|w| w.id == id).map(|i| l.1.remove(i)))?;
        gone.map(|_| 0).ok_or(hr::OLE_E_NOCONNECTION)
    }

    fn all(&self) -> Result<Vector<Wish>, u32> {
        self.list(|l| {
            let mut v = Vector::new_in(HEAP);
            l.1.iter().try_for_each(|w| push(&mut v, copy(w)?))?;
            Ok(v)
        })?
    }

    /// `SendOnDataChange`. The last notice, with `ADVF_DATAONSTOP`, goes to
    /// those that asked for it (inferred), and has the data.
    pub fn changed(&self, object: u64, advf: u32) -> Answer {
        let stop = advf & ADVF_DATAONSTOP;
        for w in self.all()?.iter().filter(|w| w.advf & stop == stop) {
            notify(object, w, stop != 0 || w.advf & ADVF_NODATA == 0);
            if w.advf & ADVF_ONLYONCE != 0 {
                let _gone = self.remove(w.id);
            }
        }
        OK
    }

    pub fn list_all(&self, out: u64) -> Answer {
        let mut v = Vector::new_in(HEAP);
        for w in self.all()? {
            push(&mut v, Stat { format: Some(w.format), advf: w.advf, sink: Some(w.sink), connection: w.id })?;
        }
        give(enumerate(v), out)
    }

    /// Connect the sinks with the data object `there`, which now runs.
    pub fn attach(&self, there: &Com) -> Result<(), u32> {
        for w in self.all()?.iter().filter(|w| w.there == 0) {
            self.attach_one(there, w.id)?;
        }
        Ok(())
    }

    pub fn attach_one(&self, there: &Com, id: u32) -> Result<(), u32> {
        let Some(w) = self.all()?.into_iter().find(|w| w.id == id) else { return Ok(()) };
        let (mut etc, mut n) = (w.format.in_place(), 0u32);
        // One that refuses the format has nothing to say of it.
        let r = invoke!(there.addr(), IDataObjectVtbl.d_advise(addr_of(&mut etc), w.advf, &w.sink, addr_of(&mut n)));
        if r.is_ok() {
            self.list(|l| l.1.iter_mut().filter(|w| w.id == id).for_each(|w| w.there = n))?;
        }
        Ok(())
    }

    /// The end of a connection with `there`.
    pub fn detach(&self, there: &Com) -> Result<(), u32> {
        let ids = self.list(|l| {
            let mut v = Vector::new_in(HEAP);
            l.1.iter_mut().try_for_each(|w| push(&mut v, core::mem::take(&mut w.there)))?;
            Ok::<_, u32>(v)
        })??;
        for n in ids.into_iter().filter(|n| *n != 0) {
            let _gone = invoke!(there.addr(), IDataObjectVtbl.d_unadvise(n));
        }
        Ok(())
    }

    /// The connection `id` has with the running object.
    pub fn there(&self, id: u32) -> u32 {
        self.list(|l| l.1.iter().find(|w| w.id == id).map_or(0, |w| w.there)).unwrap_or(0)
    }
}

/// A `STATDATA`. A cache's has no sink, an advise sink's no format.
#[derive(Debug)]
pub struct Stat {
    pub format: Option<Format>,
    pub advf: u32,
    pub sink: Option<Com>,
    pub connection: u32,
}

impl Clone for Stat {
    fn clone(&self) -> Stat {
        // Only `Item` asks for this trait.
        Stat { format: self.format.clone(), advf: self.advf, sink: self.sink.clone(), connection: self.connection }
    }
}

impl Item for Stat {
    const IID: [u8; 16] = IID_IENUMSTATDATA;
    const SIZE: usize = size_of::<StatData>();
    type Heap = ProcessHeap;
    fn give(&self, at: u64) -> Result<(), u32> {
        let format = self.format.as_ref().map(Format::for_program).transpose()?.unwrap_or_default();
        let sink = self.sink.clone().map_or(0, |s| narrow(s.into_raw()));
        let s = StatData { format, advf: self.advf, sink, connection: self.connection, ..Default::default() };
        GuestPtr::<StatData>::new(at).write(s);
        Ok(())
    }
    fn undo(at: u64) {
        let s = GuestPtr::<StatData>::new(at).read();
        drop(CoTaskBlock::from_raw(wide(s.format.ptd)));
        drop(Com::from_raw(wide(s.sink)));
    }
}

/// `CreateDataAdviseHolder`'s object.
#[derive(Debug)]
struct DataHolder(DataSinks);

impl Class for DataHolder {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [DataHolderVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_IDATAADVISEHOLDER).then_some(0)
    }
}

interface! {
    DataHolderVt: IDataAdviseHolderVtbl for DataHolder[0] {
        fn advise(s, object: P, etc: P, advf: u32, sink: P, connection: P) {
            if connection == 0 {
                return Err(hr::E_INVALIDARG);
            }
            ptr::write_u32(connection, 0);
            ptr::write_u32(connection, s.0.add(object, etc, advf, sink)?);
            OK
        }
        fn unadvise(s, connection: u32) {
            s.0.remove(connection)
        }
        fn enum_advise(s, out: P) {
            s.0.list_all(clear(out)?)
        }
        fn send_on_data_change(s, object: P, _reserved: u32, advf: u32) {
            s.0.changed(object, advf)
        }
    }
}

/// `out`, NULL until there is something to give.
pub fn clear(out: u64) -> Result<u64, u32> {
    if out == 0 {
        return Err(hr::E_INVALIDARG);
    }
    ptr::write_ptr(out, 0);
    Ok(out)
}

/// `HRESULT CreateDataAdviseHolder(LPDATAADVISEHOLDER *ppDAHolder)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateDataAdviseHolder(out: Ptr) -> u32 {
    code(clear(wide(out)).and_then(|o| give(create(DataHolder(DataSinks::default())).map(|h| h.into_interface(0)), o)))
}

// ------------------------------------------------------------ closing, saving, renaming

/// The connections of `IOleObject::Advise`.
pub struct OleSinks(Monitor<(Ids, Vector<(u32, Com)>)>);

impl Default for OleSinks {
    fn default() -> OleSinks {
        OleSinks(Monitor::new((Ids(0), Vector::new_in(HEAP))))
    }
}

impl core::fmt::Debug for OleSinks {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("OleSinks")
    }
}

impl OleSinks {
    pub fn add(&self, sink: u64) -> Result<u32, u32> {
        let sink = Com::of(sink).ok_or(hr::E_INVALIDARG)?;
        self.0
            .with(|l| {
                let id = l.0.next();
                push(&mut l.1, (id, sink)).map(|()| id)
            })
            .ok_or(hr::E_UNEXPECTED)?
    }

    pub fn remove(&self, id: u32) -> Answer {
        let gone = self.0.with(|l| l.1.iter().position(|(i, _)| *i == id).map(|i| l.1.remove(i)));
        gone.ok_or(hr::E_UNEXPECTED)?.map(|_| 0).ok_or(hr::OLE_E_NOCONNECTION)
    }

    fn all(&self) -> Result<Vector<(u32, Com)>, u32> {
        self.0
            .with(|l| {
                let mut v = Vector::new_in(HEAP);
                l.1.iter().try_for_each(|w| push(&mut v, w.clone())).map(|()| v)
            })
            .ok_or(hr::E_UNEXPECTED)?
    }

    pub fn list_all(&self, out: u64) -> Answer {
        let mut v = Vector::new_in(HEAP);
        for (connection, sink) in self.all()? {
            push(&mut v, Stat { format: None, advf: 0, sink: Some(sink), connection })?;
        }
        give(enumerate(v), out)
    }

    pub fn renamed(&self, moniker: u64) -> Answer {
        for (_, sink) in self.all()? {
            tell!(sink, on_rename(moniker));
        }
        OK
    }

    pub fn saved(&self) -> Answer {
        for (_, sink) in self.all()? {
            tell!(sink, on_save());
        }
        OK
    }

    pub fn closed(&self) -> Answer {
        for (_, sink) in self.all()? {
            tell!(sink, on_close());
        }
        OK
    }
}

/// `CreateOleAdviseHolder`'s object.
#[derive(Debug)]
struct OleHolder(OleSinks);

impl Class for OleHolder {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [OleHolderVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_IOLEADVISEHOLDER).then_some(0)
    }
}

interface! {
    OleHolderVt: IOleAdviseHolderVtbl for OleHolder[0] {
        fn advise(s, sink: P, connection: P) {
            if connection == 0 {
                return Err(hr::E_INVALIDARG);
            }
            ptr::write_u32(connection, 0);
            ptr::write_u32(connection, s.0.add(sink)?);
            OK
        }
        fn unadvise(s, connection: u32) {
            s.0.remove(connection)
        }
        // Learn says OLE's own does not have it; `E_NOTIMPL` is inferred.
        fn enum_advise(s, out: P) {
            clear(out)?;
            Err(hr::E_NOTIMPL)
        }
        fn send_on_rename(s, moniker: P) {
            s.0.renamed(moniker)
        }
        fn send_on_save(s) {
            s.0.saved()
        }
        fn send_on_close(s) {
            s.0.closed()
        }
    }
}

/// `HRESULT CreateOleAdviseHolder(LPOLEADVISEHOLDER *ppOAHolder)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateOleAdviseHolder(out: Ptr) -> u32 {
    code(clear(wide(out)).and_then(|o| give(create(OleHolder(OleSinks::default())).map(|h| h.into_interface(0)), o)))
}
