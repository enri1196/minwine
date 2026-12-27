//! Marshaling between the apartments of the process (D320, D1481, runs r3 to
//! r5 and D2): an interface pointer on its way ([`Crossing`]), and the data in a
//! stream that stands for one. `IUnknown`, `IClassFactory`,
//! `ISequentialStream` and `IStream` cross through stubs and proxies, any
//! interface of an object with the free-threaded marshaler as itself.

use com::hr;
use com::objref::{self, Form, FreeData, ObjRef};
use guest_common::com::{Com, Guid, IClassFactory, ISequentialStream, IStream, IUnknown, Identified, stream_seek};
use guest_common::object::{Answer, OK, Shared, check, code};

use crate::apt::{self, Apt};
use crate::base::List;
use crate::ftm;
use crate::imports::RwLock;
use crate::proxy::{self, Proxy};
use crate::ptr::GuestPtr;
use crate::security;
use crate::stream;
use crate::stub::{self, Held, Kind, Reference, Stub, Why};

// ------------------------------------------------------------ from one apartment to another

/// An interface pointer that leaves its apartment for another one.
#[derive(Debug)]
pub enum Crossing {
    /// An object with the free-threaded marshaler: it is used from any
    /// apartment.
    Free(Com<IUnknown>),
    Stub(Reference),
}

/// The interfaces that have stubs and proxies (D320).
fn has_proxies(iid: &Guid) -> bool {
    [IUnknown::IID, IClassFactory::IID, ISequentialStream::IID, IStream::IID].contains(iid)
}

/// A reference to the stub of `object`, of apartment `here`, for its interface
/// `iid`. A proxy of ours stands for its own object.
fn reference(object: GuestPtr<IUnknown>, iid: &Guid, here: Apt, kind: Kind) -> Result<Reference, u32> {
    if let Some(proxy) = Proxy::of(object) {
        return Reference::new(proxy.stub(), kind).map_err(Why::hr);
    }
    if !has_proxies(iid) {
        return Err(hr::REGDB_E_IIDNOTREG);
    }
    drop(object.query_as(iid)?);
    stub::of(object.query()?, here, kind)
}

/// Take interface `iid` of `object` out of the calling apartment.
pub fn cross(object: GuestPtr<IUnknown>, iid: &Guid) -> Result<Crossing, u32> {
    let here = apt::current().ok_or(hr::CO_E_NOTINITIALIZED)?;
    security::begun();
    if ftm::is_free(object) {
        return object.query_as(iid).map(Crossing::Free);
    }
    reference(object, iid, here, Kind::Counted).map(Crossing::Stub)
}

impl Crossing {
    /// Its interface `iid` in the calling apartment.
    pub fn arrive(self, iid: &Guid) -> Result<Com<IUnknown>, u32> {
        match self {
            Crossing::Free(object) => object.ptr().query_as(iid),
            Crossing::Stub(reference) => arrived(reference, iid),
        }
    }
}

/// Interface `iid` of a stub's object in the calling apartment: the object
/// itself in its own (run r3), else a proxy.
pub fn arrived(reference: Reference, iid: &Guid) -> Result<Com<IUnknown>, u32> {
    let here = apt::current().ok_or(hr::CO_E_NOTINITIALIZED)?;
    let home = reference.stub().home();
    let held = reference.stub().held().map_err(Why::hr)?;
    if home == here {
        return held.object().query_as(iid);
    }
    drop(held);
    let proxy = proxy::of(reference, if home == Apt::NEUTRAL { home } else { here })?;
    proxy::query(&proxy, iid)
}

// ------------------------------------------------------------ the data that waits

/// What is known here of marshal data in a stream.
#[derive(Debug)]
struct Data {
    /// Its number, which never comes back.
    id: u64,
    share: Share,
}

/// What marshal data has of its object.
#[derive(Debug)]
enum Share {
    /// Whoever unmarshals it takes it.
    Normal(Reference),
    /// The object stays until the data is released, disconnected or not (D322,
    /// run r5); `held` is `None` once its apartment has ended.
    Strong {
        reference: Reference,
        held: Option<Shared<Held>>,
    },
    Weak(Reference),
}

impl Share {
    fn stub(&self) -> &Shared<Stub> {
        match self {
            Share::Normal(r) | Share::Weak(r) | Share::Strong { reference: r, .. } => r.stub(),
        }
    }
}

struct Waiting {
    last: u64,
    all: List<Data>,
}

static DATA: RwLock<Waiting> = RwLock::new(Waiting { last: 0, all: List::new() });

impl Waiting {
    fn place(&self, id: u64) -> Option<usize> {
        // In the order of their numbers.
        self.all.binary_search_by_key(&id, |d| d.id).ok()
    }

    fn add(&mut self, share: Share) -> Result<u64, Share> {
        self.last += 1;
        self.all.push(Data { id: self.last, share }).map_err(|d| d.share)?;
        Ok(self.last)
    }
}

/// Keep `share` for the data that gets the number this gives.
fn keep(share: Share) -> Result<u64, u32> {
    let kept = {
        let mut data = DATA.write();
        data.add(share)
    };
    // Without memory the share drops here, with no lock held.
    kept.map_err(|_share| hr::E_OUTOFMEMORY)
}

/// The share of data `id`, which is no data any more.
fn take(id: u64) -> Option<Share> {
    let mut data = DATA.write();
    let i = data.place(id)?;
    Some(data.all.remove(i).share)
}

/// Apartment `a` has ended: the objects that strong data keeps go too.
pub fn apartment_ended(a: Apt) {
    loop {
        let next = {
            let mut data = DATA.write();
            data.all.iter_mut().find_map(|d| match &mut d.share {
                Share::Strong { held, .. } => held.take_if(|h| h.home() == a),
                _ => None,
            })
        };
        let Some(held) = next else { break };
        drop(held);
    }
}

// ------------------------------------------------------------ standard marshal data

/// The data's number and its stub's: the data's IPID.
fn ipid(id: u64, oid: u64) -> Guid {
    (u128::from(id) | u128::from(oid) << 64).to_le_bytes()
}

fn id_of(ipid: &Guid) -> u64 {
    u128::from_le_bytes(*ipid) as u64
}

/// Marshal interface `iid` of `object` into `stream` for `flags`, a
/// `MSHLFLAGS`, through its stub.
fn marshal_standard(stream: GuestPtr<IStream>, object: GuestPtr<IUnknown>, iid: &Guid, flags: u32) -> Answer {
    let here = apt::current().ok_or(hr::CO_E_NOTINITIALIZED)?;
    let (is_weak, is_strong) = (flags & objref::MSHLFLAGS_TABLEWEAK != 0, flags & objref::MSHLFLAGS_TABLESTRONG != 0);
    let reference = reference(object, iid, here, if is_weak { Kind::Weak } else { Kind::Counted })?;
    let (home, oid) = (reference.stub().home(), reference.stub().oid());
    let share = if is_weak {
        Share::Weak(reference)
    } else if is_strong {
        let held = Some(reference.stub().held().map_err(Why::hr)?);
        Share::Strong { reference, held }
    } else {
        Share::Normal(reference)
    };
    let id = keep(share)?;
    let (std_flags, refs) = ObjRef::for_flags(flags);
    let data = ObjRef { iid: *iid, flags: std_flags, refs, oxid: home.oxid(), oid, ipid: ipid(id, oid) };
    // Nobody can release data that is not in the stream.
    write(stream, data.encode()).inspect_err(|_| drop(take(id)))
}

/// What [`unmarshal_standard`] finds.
enum Found {
    /// Normal data's, which is taken out.
    Taken(Reference),
    /// The stub of data that stays; and what strong data keeps.
    Table(Shared<Stub>, Option<Shared<Held>>),
}

fn find(id: u64, oid: u64) -> Option<Found> {
    let mut data = DATA.write();
    let i = data.place(id)?;
    // The bytes were the program's meanwhile. Strong data that was connected
    // again has another stub than they say.
    if data.all[i].share.stub().oid() != oid && matches!(data.all[i].share, Share::Normal(_)) {
        return None;
    }
    Some(match &data.all[i].share {
        Share::Weak(reference) => Found::Table(reference.stub().clone(), None),
        Share::Strong { reference, held } => Found::Table(reference.stub().clone(), held.clone()),
        Share::Normal(_) => {
            let Share::Normal(reference) = data.all.remove(i).share else { return None };
            Found::Taken(reference)
        }
    })
}

fn unmarshal_standard(data: &ObjRef, iid: &Guid) -> Result<Com<IUnknown>, u32> {
    let here = apt::current().ok_or(hr::CO_E_NOTINITIALIZED)?;
    security::begun();
    let id = id_of(&data.ipid);
    let (stub, held) = match find(id, data.oid).ok_or(hr::CO_E_OBJNOTCONNECTED)? {
        Found::Taken(reference) => return arrived(reference, iid),
        Found::Table(stub, held) => (stub, held),
    };
    // At home it takes no counted reference, whose end would close the stub of
    // weak data that has no other (native run D2, 52150303458).
    if stub.home() == here
        && let Ok(object) = stub.held()
    {
        return object.object().query_as(iid);
    }
    let reference = match (Reference::new(&stub, Kind::Counted), held) {
        (Ok(reference), _) => reference,
        (Err(Why::Disconnected), Some(held)) => reconnect(id, held)?,
        (Err(why), _) => return Err(why.hr()),
    };
    arrived(reference, iid)
}

/// The object that strong data `id` keeps gets a stub again, after
/// `CoDisconnectObject` (run r5).
fn reconnect(id: u64, held: Shared<Held>) -> Result<Reference, u32> {
    let mut theirs = stub::of_held(held, Kind::Counted)?;
    let ours = Reference::new(theirs.stub(), Kind::Counted).map_err(Why::hr)?;
    {
        let mut data = DATA.write();
        if let Some(i) = data.place(id)
            && let Share::Strong { reference, .. } = &mut data.all[i].share
            && !reference.stub().is_live()
        {
            core::mem::swap(reference, &mut theirs);
        }
    }
    // The data's old one, or the new one if the data has another by now.
    drop(theirs);
    Ok(ours)
}

// ------------------------------------------------------------ data in a stream

/// Write `data`. The stream is not asked how much of it it took.
pub fn write<const N: usize>(stream: GuestPtr<IStream>, mut data: [u8; N]) -> Answer {
    check(stream.base().write_bytes(GuestPtr::of(&mut data).cast(), N as u32, GuestPtr::null()))
}

/// The next `N` bytes of `stream`; `nothing` is the error if there are none.
fn read<const N: usize>(stream: GuestPtr<IStream>, nothing: u32) -> Result<[u8; N], u32> {
    let mut data = [0; N];
    let mut got = 0;
    check(stream.base().read_bytes(GuestPtr::of(&mut data).cast(), N as u32, GuestPtr::of(&mut got)))?;
    match got as usize {
        0 => Err(nothing),
        got if got < N => Err(hr::RPC_E_INVALID_OBJREF),
        _ => Ok(data),
    }
}

/// The free-threaded marshaler's data, which its class reads from a stream.
pub fn read_free(stream: GuestPtr<IStream>) -> Result<FreeData, u32> {
    let data = read(stream, hr::RPC_E_INVALID_OBJREF)?;
    FreeData::decode(&data).ok_or(hr::RPC_E_INVALID_OBJREF)
}

/// Marshal data that a stream holds.
enum Marshaled {
    Standard(ObjRef),
    Free(FreeData),
}

/// The marshal data that `stream` is at. Only as many bytes are read as it has,
/// so that what follows stays.
fn read_marshaled(stream: GuestPtr<IStream>) -> Result<Marshaled, u32> {
    const BAD: u32 = hr::RPC_E_INVALID_OBJREF;
    let head: [u8; objref::HEAD] = read(stream, hr::STG_E_READFAULT)?;
    match objref::form(&head).ok_or(BAD)? {
        Form::Standard => {
            let mut all = [0; objref::SIZE];
            let (start, rest) = all.split_at_mut(objref::HEAD);
            start.copy_from_slice(&head);
            rest.copy_from_slice(&read::<{ objref::SIZE - objref::HEAD }>(stream, BAD)?);
            ObjRef::decode(&all).map(Marshaled::Standard).ok_or(BAD)
        }
        Form::Custom => {
            let mut all = [0; objref::CUSTOM_SIZE];
            let (start, rest) = all.split_at_mut(objref::HEAD);
            start.copy_from_slice(&head);
            rest.copy_from_slice(&read::<{ objref::CUSTOM_SIZE - objref::HEAD }>(stream, BAD)?);
            // The marshalers of the program's own are not called: D320's
            // subset has only this one.
            if objref::custom_class(&all) != Some((com::guid::CLSID_FREEMARSHALER, objref::FREE_SIZE as u32)) {
                return Err(BAD);
            }
            read_free(stream).map(Marshaled::Free)
        }
    }
}

/// How many bytes `CoMarshalInterface` writes at most for interface `iid` of
/// `object`, if it can marshal it. Whether the object has the interface is not
/// asked (native run r2).
pub fn size_max(object: GuestPtr<IUnknown>, iid: &Guid) -> Result<u32, u32> {
    if ftm::is_free(object) {
        Ok(objref::CUSTOM_FREE_SIZE as u32)
    } else if Proxy::of(object).is_some() {
        Ok(objref::SIZE as u32)
    } else {
        standard_size(iid).map(|size| size as u32).ok_or(hr::REGDB_E_IIDNOTREG)
    }
}

/// How many bytes interface `iid` of an object that has the standard marshaler
/// takes, if there are proxies for it.
pub fn standard_size(iid: &Guid) -> Option<usize> {
    has_proxies(iid).then_some(objref::SIZE)
}

// ------------------------------------------------------------ the functions

fn marshal(stream: GuestPtr<IStream>, iid: &Guid, object: GuestPtr<IUnknown>, flags: u32) -> Answer {
    if apt::current().is_none() {
        return Err(hr::CO_E_NOTINITIALIZED);
    }
    security::begun();
    if ftm::is_free(object) {
        let (data, object) = ftm::data(object, iid, flags)?;
        write(stream, data.encode_custom(iid))?;
        ftm::written(&data, object);
        return OK;
    }
    marshal_standard(stream, object, iid, flags)
}

/// `HRESULT CoMarshalInterface(LPSTREAM pStm, REFIID riid, LPUNKNOWN pUnk, DWORD dwDestContext,
/// LPVOID pvDestContext, DWORD mshlflags)`
#[unsafe(no_mangle)]
pub extern "system" fn CoMarshalInterface(
    stream: GuestPtr<IStream>,
    iid: GuestPtr<Guid>,
    object: GuestPtr<IUnknown>,
    context: u32,
    _dest: GuestPtr<u8>,
    flags: u32,
) -> u32 {
    let null = stream.is_null() || object.is_null() || iid.is_null();
    if null || !objref::context_known(context) || !objref::flags_known(flags) {
        return hr::E_INVALIDARG;
    }
    code(marshal(stream, &iid.read(), object, flags))
}

/// `HRESULT CoUnmarshalInterface(LPSTREAM pStm, REFIID riid, LPVOID *ppv)`
#[unsafe(no_mangle)]
pub extern "system" fn CoUnmarshalInterface(
    stream: GuestPtr<IStream>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if stream.is_null() || iid.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    let object = read_marshaled(stream).and_then(|data| match data {
        Marshaled::Standard(data) => unmarshal_standard(&data, &iid.read()),
        Marshaled::Free(data) => ftm::unmarshal(&data, &iid.read()),
    });
    code(object.map(|object| {
        object.give(out);
        hr::S_OK
    }))
}

/// `HRESULT CoReleaseMarshalData(LPSTREAM pStm)`: once per data; a second
/// release does nothing (run r5).
#[unsafe(no_mangle)]
pub extern "system" fn CoReleaseMarshalData(stream: GuestPtr<IStream>) -> u32 {
    if stream.is_null() {
        return hr::E_INVALIDARG;
    }
    code(read_marshaled(stream).and_then(|data| match data {
        Marshaled::Standard(data) => {
            drop(take(id_of(&data.ipid)));
            OK
        }
        Marshaled::Free(data) => ftm::release(&data),
    }))
}

/// `HRESULT CoMarshalInterThreadInterfaceInStream(REFIID riid, LPUNKNOWN pUnk, LPSTREAM *ppStm)`
#[unsafe(no_mangle)]
pub extern "system" fn CoMarshalInterThreadInterfaceInStream(
    iid: GuestPtr<Guid>,
    object: GuestPtr<IUnknown>,
    out: GuestPtr<GuestPtr<IStream>>,
) -> u32 {
    if object.is_null() || iid.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    // The stream first: without memory for it nothing is marshaled.
    let stream = stream::on_new_hglobal().and_then(|stream| {
        marshal(stream.ptr(), &iid.read(), object, objref::MSHLFLAGS_NORMAL)?;
        check(stream.ptr().seek(0, stream_seek::SET, GuestPtr::null()))?;
        Ok(stream)
    });
    code(stream.map(|stream| {
        stream.give(out);
        hr::S_OK
    }))
}

/// `HRESULT CoGetInterfaceAndReleaseStream(LPSTREAM pStm, REFIID iid, LPVOID *ppv)`
#[unsafe(no_mangle)]
pub extern "system" fn CoGetInterfaceAndReleaseStream(
    stream: GuestPtr<IStream>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let Some(stream) = Com::from_raw(stream) else { return hr::E_INVALIDARG };
    CoUnmarshalInterface(stream.ptr(), iid, out)
}

/// `HRESULT CoGetMarshalSizeMax(ULONG *pulSize, REFIID riid, LPUNKNOWN pUnk,
/// DWORD dwDestContext, LPVOID pvDestContext, DWORD mshlflags)`: an
/// interface `CoMarshalInterface` cannot marshal fails as it does there. Windows
/// answers a larger bound (native run D2, 52150303458: 116 and 304).
#[unsafe(no_mangle)]
pub extern "system" fn CoGetMarshalSizeMax(
    out: GuestPtr<u32>,
    iid: GuestPtr<Guid>,
    object: GuestPtr<IUnknown>,
    context: u32,
    _dest: GuestPtr<u8>,
    flags: u32,
) -> u32 {
    let null = out.is_null() || iid.is_null() || object.is_null();
    if null || !objref::context_known(context) || !objref::flags_known(flags) {
        return hr::E_INVALIDARG;
    }
    if apt::current().is_none() {
        return hr::CO_E_NOTINITIALIZED;
    }
    code(size_max(object, &iid.read()).map(|size| {
        out.write(size);
        hr::S_OK
    }))
}

/// `IMarshal::GetUnmarshalClass` and `GetMarshalSizeMax` of what marshals as
/// `CoMarshalInterface` does.
pub fn give_class(out: GuestPtr<Guid>, class: Guid) -> Answer {
    if out.is_null() {
        return Err(hr::E_POINTER);
    }
    out.write(class);
    OK
}

pub fn give_size(out: GuestPtr<u32>, size: usize) -> Answer {
    if out.is_null() {
        return Err(hr::E_POINTER);
    }
    out.write(size as u32);
    OK
}
