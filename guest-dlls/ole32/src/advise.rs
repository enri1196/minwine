//! Who wants to hear of an object: the advise holders (P14, D1319, D1484).
//!
//! A sink is called while the list is free, so that it can end its own
//! connection, or make one. It is not asked for another reference for that,
//! as Windows' holders do not either (native run 52162518846): the list and
//! the call share the one it was given with.

use com::hr;
use guest_common::com::{Com, IAdviseSink, IDataAdviseHolder, IDataObject, IEnumSTATDATA, IMoniker, IOleAdviseHolder};
use guest_common::object::{Answer, Item, OK, Shared, check, code, create};
use guest_common::{class, implement};
use nt_types::abi::{FormatEtc, StatData, StgMedium};
use nt_types::wide;

use crate::base::{HEAP, Kept, Vector, cleared, enumerate, give, make_room, push, touch_object};
use crate::clipboard::asked;
use crate::enums::Format;
use crate::imports::{ProcessHeap, RwLock};
use crate::medium::Medium;
use crate::ptr::GuestPtr;

pub const ADVF_NODATA: u32 = 1;
pub const ADVF_PRIMEFIRST: u32 = 2;
pub const ADVF_ONLYONCE: u32 = 4;
pub const ADVFCACHE_ONSAVE: u32 = 0x20;
pub const ADVF_DATAONSTOP: u32 = 0x40;

/// A sink of the program's.
pub type Sink = Shared<Kept<IAdviseSink>>;

/// Connections, each with the number that was given for it.
struct List<T> {
    entries: Vector<(u32, T)>,
    /// The last number that was given.
    last: u32,
}

impl<T> List<T> {
    fn new() -> List<T> {
        List { entries: Vector::new_in(HEAP), last: 0 }
    }

    /// A number that no connection has.
    fn number(&mut self) -> u32 {
        loop {
            self.last = self.last.wrapping_add(1).max(1);
            if !self.entries.iter().any(|(id, _)| *id == self.last) {
                return self.last;
            }
        }
    }

    fn get(&self, id: u32) -> Option<&T> {
        self.entries.iter().find(|(i, _)| *i == id).map(|(_, t)| t)
    }

    fn get_mut(&mut self, id: u32) -> Option<&mut T> {
        self.entries.iter_mut().find(|(i, _)| *i == id).map(|(_, t)| t)
    }

    fn take(&mut self, id: u32) -> Option<T> {
        let i = self.entries.iter().position(|(i, _)| *i == id)?;
        Some(self.entries.remove(i).1)
    }
}

// ------------------------------------------------------------ changes of the data

/// What a connection of `IDataObject::DAdvise` is for.
struct Wish {
    format: Format,
    advf: u32,
    sink: Sink,
    /// Its connection with the running object, or 0.
    there: u32,
}

impl Wish {
    fn try_clone(&self) -> Result<Wish, u32> {
        Ok(Wish { format: self.format.try_clone()?, advf: self.advf, sink: self.sink.clone(), there: self.there })
    }

    /// Tell the sink, with the data of `object` unless it does not want it.
    fn notify(&self, object: GuestPtr<IDataObject>, with_data: bool) {
        let mut etc = self.format.in_place();
        let data = if with_data && !object.is_null() { Medium::get(object, &etc).ok() } else { None };
        let mut none = StgMedium::default();
        let medium = data.as_ref().map_or(GuestPtr::of(&mut none), Medium::at);
        self.sink.ptr().on_data_change(GuestPtr::of(&mut etc), medium);
    }
}

/// The connections for data.
pub struct DataSinks(RwLock<List<Wish>>);

impl Default for DataSinks {
    fn default() -> DataSinks {
        DataSinks(RwLock::new(List::new()))
    }
}

impl core::fmt::Debug for DataSinks {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("DataSinks")
    }
}

impl DataSinks {
    /// A new connection's number. `object` is the data object to ask for
    /// the first data, or NULL while there is none.
    pub fn add(&self, object: GuestPtr<IDataObject>, format: Format, advf: u32, sink: Sink) -> Result<u32, u32> {
        let id = {
            let mut list = self.0.write();
            list.number()
        };
        let wish = Wish { format, advf, sink, there: 0 };
        if advf & ADVF_PRIMEFIRST != 0 && !object.is_null() {
            wish.notify(object, advf & ADVF_NODATA == 0);
            if advf & ADVF_ONLYONCE != 0 {
                return Ok(id);
            }
        }
        let mut list = self.0.write();
        make_room(&mut list.entries)?;
        list.entries.push((id, wish));
        Ok(id)
    }

    /// End connection `id`: its number at the running object, or 0.
    pub fn remove(&self, id: u32) -> Result<u32, u32> {
        let gone = {
            let mut list = self.0.write();
            list.take(id)
        };
        Ok(gone.ok_or(hr::OLE_E_NOCONNECTION)?.there)
    }

    fn all(&self) -> Result<Vector<(u32, Wish)>, u32> {
        let mut copies = Vector::new_in(HEAP);
        let list = self.0.read();
        for (id, wish) in &list.entries {
            push(&mut copies, (*id, wish.try_clone()?))?;
        }
        Ok(copies)
    }

    /// `SendOnDataChange`. The last notice, with `ADVF_DATAONSTOP`, goes to
    /// those that asked for it (inferred), and has the data. One that wants
    /// to hear only once is told before its connection ends, so a change that
    /// it makes itself reaches it too (native run 52162518846).
    pub fn changed(&self, object: GuestPtr<IDataObject>, advf: u32) -> Answer {
        let stop = advf & ADVF_DATAONSTOP;
        for (id, wish) in self.all()?.iter().filter(|(_, w)| w.advf & stop == stop) {
            wish.notify(object, stop != 0 || wish.advf & ADVF_NODATA == 0);
            if wish.advf & ADVF_ONLYONCE != 0 {
                let _gone = self.remove(*id);
            }
        }
        OK
    }

    pub fn list_all(&self, out: GuestPtr<GuestPtr<IEnumSTATDATA>>) -> Answer {
        let mut v = Vector::new_in(HEAP);
        for (connection, Wish { format, advf, sink, .. }) in self.all()? {
            push(&mut v, Stat { format: Some(format), advf, sink: Some(sink), connection })?;
        }
        give(enumerate(v), out)
    }

    /// Connect the sinks with the data object `there`, which now runs.
    pub fn attach(&self, there: GuestPtr<IDataObject>) -> Result<(), u32> {
        for (id, wish) in &self.all()? {
            if wish.there == 0 {
                self.connect(there, *id, wish);
            }
        }
        Ok(())
    }

    pub fn attach_one(&self, there: GuestPtr<IDataObject>, id: u32) -> Result<(), u32> {
        let wish = {
            let list = self.0.read();
            list.get(id).map(Wish::try_clone).transpose()?
        };
        if let Some(wish) = wish {
            self.connect(there, id, &wish);
        }
        Ok(())
    }

    fn connect(&self, there: GuestPtr<IDataObject>, id: u32, wish: &Wish) {
        let (mut etc, mut number) = (wish.format.in_place(), 0u32);
        let answer = there.d_advise(GuestPtr::of(&mut etc), wish.advf, wish.sink.ptr(), GuestPtr::of(&mut number));
        if check(answer).is_err() {
            // One that refuses the format has nothing to say of it.
            return;
        }
        let ours = {
            let mut list = self.0.write();
            match list.get_mut(id).filter(|w| w.there == 0) {
                Some(wish) => {
                    wish.there = number;
                    true
                }
                None => false,
            }
        };
        if !ours {
            // The connection ended meanwhile, or another thread was first.
            let _ = there.d_unadvise(number);
        }
    }

    /// The end of a connection with `there`.
    pub fn detach(&self, there: GuestPtr<IDataObject>) -> Result<(), u32> {
        let mut numbers = Vector::new_in(HEAP);
        {
            let mut list = self.0.write();
            numbers.try_reserve(list.entries.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
            numbers.extend(list.entries.iter_mut().map(|(_, w)| core::mem::take(&mut w.there)));
        }
        for number in numbers.into_iter().filter(|n| *n != 0) {
            let _ = there.d_unadvise(number);
        }
        Ok(())
    }
}

/// A `STATDATA`. A cache's has no sink, an advise sink's no format.
#[derive(Debug)]
pub struct Stat {
    pub format: Option<Format>,
    pub advf: u32,
    pub sink: Option<Sink>,
    pub connection: u32,
}

impl Item for Stat {
    type Enumerates = IEnumSTATDATA;
    type Heap = ProcessHeap;
    fn give(&self) -> Result<StatData, u32> {
        let format = self.format.as_ref().map(Format::for_program).transpose()?.unwrap_or_default();
        let sink = self.sink.as_ref().map_or(GuestPtr::null(), |s| s.com().into_raw());
        Ok(StatData { format, advf: self.advf, sink: sink.arg(), connection: self.connection, ..Default::default() })
    }
    fn undo(s: StatData) {
        Format::undo(s.format);
        drop(Com::<IAdviseSink>::from_raw(GuestPtr::new(wide(s.sink))));
    }
}

/// `CreateDataAdviseHolder`'s object.
#[derive(Debug)]
struct DataHolder(DataSinks);

class! { DataHolder in ProcessHeap { IDataAdviseHolder } }

implement! {
    IDataAdviseHolder for DataHolder {
        fn advise(
            s: Uncounted, data: GuestPtr<IDataObject>, format: GuestPtr<FormatEtc>, advf: u32,
            sink: GuestPtr<IAdviseSink>, connection: GuestPtr<u32>,
        ) {
            if connection.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            connection.write(0);
            let format = Format::of(asked(format)?)?;
            touch_object(sink);
            if advf & ADVF_PRIMEFIRST != 0 {
                touch_object(data);
            }
            let s = s.shared();
            connection.write(s.0.add(data, format, advf, Kept::of(sink)?)?);
            OK
        }

        fn unadvise(s, connection: u32) {
            s.0.remove(connection)?;
            OK
        }

        fn enum_advise(s: Uncounted, out: GuestPtr<GuestPtr<IEnumSTATDATA>>) {
            cleared(out)?;
            s.0.list_all(out)
        }

        fn send_on_data_change(s, data: GuestPtr<IDataObject>, _reserved: u32, advf: u32) {
            s.0.changed(data, advf)
        }
    }
}

/// `HRESULT CreateDataAdviseHolder(LPDATAADVISEHOLDER *ppDAHolder)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateDataAdviseHolder(out: GuestPtr<GuestPtr<IDataAdviseHolder>>) -> u32 {
    code(cleared(out).and_then(|()| give(create(DataHolder(DataSinks::default())).map(Shared::into_com), out)))
}

// ------------------------------------------------------------ closing, saving, renaming

/// The connections of `IOleObject::Advise`.
pub struct OleSinks(RwLock<List<Sink>>);

impl Default for OleSinks {
    fn default() -> OleSinks {
        OleSinks(RwLock::new(List::new()))
    }
}

impl core::fmt::Debug for OleSinks {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("OleSinks")
    }
}

impl OleSinks {
    pub fn add(&self, sink: Sink) -> Result<u32, u32> {
        let mut list = self.0.write();
        let id = list.number();
        make_room(&mut list.entries)?;
        list.entries.push((id, sink));
        Ok(id)
    }

    pub fn remove(&self, id: u32) -> Answer {
        let gone = {
            let mut list = self.0.write();
            list.take(id)
        };
        if gone.is_some() { OK } else { Err(hr::OLE_E_NOCONNECTION) }
    }

    fn all(&self) -> Result<Vector<(u32, Sink)>, u32> {
        let mut copies = Vector::new_in(HEAP);
        let list = self.0.read();
        for entry in &list.entries {
            push(&mut copies, entry.clone())?;
        }
        Ok(copies)
    }

    /// Tell each sink something.
    fn tell(&self, what: impl Fn(GuestPtr<IAdviseSink>)) -> Answer {
        for (_, sink) in &self.all()? {
            what(sink.ptr());
        }
        OK
    }

    pub fn list_all(&self, out: GuestPtr<GuestPtr<IEnumSTATDATA>>) -> Answer {
        let mut v = Vector::new_in(HEAP);
        for (connection, sink) in self.all()? {
            push(&mut v, Stat { format: None, advf: 0, sink: Some(sink), connection })?;
        }
        give(enumerate(v), out)
    }

    pub fn renamed(&self, name: GuestPtr<IMoniker>) -> Answer {
        self.tell(|sink| sink.on_rename(name))
    }

    pub fn saved(&self) -> Answer {
        self.tell(|sink| sink.on_save())
    }

    pub fn closed(&self) -> Answer {
        self.tell(|sink| sink.on_close())
    }
}

/// `CreateOleAdviseHolder`'s object.
#[derive(Debug)]
struct OleHolder(OleSinks);

class! { OleHolder in ProcessHeap { IOleAdviseHolder } }

implement! {
    IOleAdviseHolder for OleHolder {
        fn advise(s: Uncounted, sink: GuestPtr<IAdviseSink>, connection: GuestPtr<u32>) {
            if connection.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            connection.write(0);
            touch_object(sink);
            let s = s.shared();
            connection.write(s.0.add(Kept::of(sink)?)?);
            OK
        }

        fn unadvise(s, connection: u32) {
            s.0.remove(connection)
        }

        // Learn says OLE's own does not have it; `E_NOTIMPL` is inferred.
        fn enum_advise(s: Uncounted, out: GuestPtr<GuestPtr<IEnumSTATDATA>>) {
            cleared(out)?;
            Err(hr::E_NOTIMPL)
        }

        fn send_on_rename(s, name: GuestPtr<IMoniker>) {
            s.0.renamed(name)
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
pub extern "system" fn CreateOleAdviseHolder(out: GuestPtr<GuestPtr<IOleAdviseHolder>>) -> u32 {
    code(cleared(out).and_then(|()| give(create(OleHolder(OleSinks::default())).map(Shared::into_com), out)))
}
