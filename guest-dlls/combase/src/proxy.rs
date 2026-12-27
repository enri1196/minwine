//! Proxies (D320, D1481, runs r3 to r5 and D2): an object of another apartment
//! as the program calls it here. There is one for each object and apartment,
//! with a pointer for each of the interfaces that can cross.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use com::guid::CLSID_STDMARSHAL;
use com::hr;
use com::objref;
use guest_common::com::{
    Com, Guid, IClassFactory, IClassFactoryVtbl, IClientSecurity, IClientSecurityVtbl, IMarshal, IMarshalVtbl,
    ISequentialStream, ISequentialStreamVtbl, IStream, IStreamVtbl, IUnknown, Identified, Interface,
};
use guest_common::object::{
    Answer, Class, OK, Shared, Weak, add_reference, at, check, code, create, release_reference,
};
use nt_types::Ptr;
use nt_types::abi::{ServerInformation, StatStg};

use crate::apt::{self, Apt};
use crate::base::{List, table};
use crate::call::{self, Ask, Reply, To};
use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::marshal::{self, give_class, give_size};
use crate::ptr::{Arg64, GuestPtr};
use crate::security;
use crate::stub::{Method, Reference, Stub, Why};

/// A proxy; the program has its [`head`]s.
#[derive(Debug)]
pub struct Proxy {
    reference: Reference,
    /// The apartment whose threads can use it. That of an object in the neutral
    /// apartment is used from every one, and calls on the caller's thread
    /// (D319).
    apt: Apt,
    /// Its number, which never comes back.
    id: u64,
    /// The interfaces that the object is known to have, bits of [`cached`].
    cached: AtomicU32,
}

/// The place of each interface pointer in a proxy.
mod head {
    pub const UNKNOWN: usize = 0;
    pub const FACTORY: usize = 1;
    pub const STREAM: usize = 2;
    pub const MARSHAL: usize = 3;
    pub const SECURITY: usize = 4;
    pub const COUNT: usize = 5;
}

mod cached {
    pub const FACTORY: u32 = 1;
    pub const SEQUENTIAL: u32 = 2;
    pub const STREAM: u32 = 4;
}

impl Class for Proxy {
    type Heads = [Ptr; head::COUNT];
    type Heap = ProcessHeap;
    fn heads() -> Self::Heads {
        [UNKNOWN.addr(), FACTORY.addr(), STREAM.addr(), MARSHAL.addr(), SECURITY.addr()]
    }
    /// Its `QueryInterface` is its own: this is not asked.
    fn find(&self, _iid: &Guid) -> Option<usize> {
        None
    }
    fn end(&self) {
        let mut all = PROXIES.write();
        let _entry = all.take(|p| p.id == self.id);
    }
}

// ------------------------------------------------------------ which there are

/// A proxy that somebody has.
#[derive(Debug)]
struct Entry {
    id: u64,
    oid: u64,
    apt: Apt,
    /// Where its pointers are.
    address: u64,
    proxy: Weak<Proxy>,
}

static PROXIES: RwLock<List<Entry>> = RwLock::new(List::new());

/// The proxy of stub `oid` in `apt`.
fn known(all: &[Entry], oid: u64, apt: Apt) -> Option<Shared<Proxy>> {
    all.iter().filter(|p| p.oid == oid && p.apt == apt).find_map(|p| p.proxy.get())
}

/// The proxy in `apt` of the object that `reference` is to.
pub fn of(reference: Reference, apt: Apt) -> Result<Shared<Proxy>, u32> {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let oid = reference.stub().oid();
    let there = {
        let all = PROXIES.read();
        known(&all, oid, apt)
    };
    if let Some(proxy) = there {
        return Ok(proxy);
    }
    let id = LAST.fetch_add(1, Ordering::Relaxed) + 1;
    let new = create(Proxy { reference, apt, id, cached: AtomicU32::new(0) })?;
    let entry = Entry { id, oid, apt, address: new.head(0), proxy: Weak::new() };
    entry.proxy.set(&new);
    let refused = {
        let mut all = PROXIES.write();
        // Another thread may have made one since.
        if let Some(theirs) = known(&all, oid, apt) {
            return Ok(theirs);
        }
        all.push(entry).err()
    };
    if refused.is_some() { Err(hr::E_OUTOFMEMORY) } else { Ok(new) }
}

/// The proxy that has the interface pointer `address`.
fn at_address(address: u64) -> Option<Shared<Proxy>> {
    let word = size_of::<Ptr>() as u64;
    let all = PROXIES.read();
    let is_head =
        |p: &&Entry| address.checked_sub(p.address).is_some_and(|at| at % word == 0 && at / word < head::COUNT as u64);
    all.iter().find(is_head)?.proxy.get()
}

// ------------------------------------------------------------ what it does

impl Proxy {
    /// The proxy of ours that `p` is a pointer to.
    pub fn of(p: GuestPtr<IUnknown>) -> Option<Shared<Proxy>> {
        let vtable = p.cast::<Ptr>().read();
        let this = p.arg();
        match Proxy::heads().iter().position(|head| *head == vtable)? {
            head::UNKNOWN => Some(at::<Proxy, { head::UNKNOWN }>(this)),
            head::FACTORY => Some(at::<Proxy, { head::FACTORY }>(this)),
            head::STREAM => Some(at::<Proxy, { head::STREAM }>(this)),
            head::MARSHAL => Some(at::<Proxy, { head::MARSHAL }>(this)),
            _ => Some(at::<Proxy, { head::SECURITY }>(this)),
        }
    }

    pub fn stub(&self) -> &Shared<Stub> {
        self.reference.stub()
    }

    fn is_neutral(&self) -> bool {
        self.apt == Apt::NEUTRAL
    }

    /// Whether the calling thread can use it. A proxy whose apartment has ended
    /// is no other's (native run D2, 52150303458).
    fn usable(&self) -> Result<(), u32> {
        let here = apt::current();
        if self.is_neutral() || here == Some(self.apt) {
            Ok(())
        } else if apt::is_alive(self.apt) || here.is_none() && self.apt.is_sta() {
            Err(hr::RPC_E_WRONG_THREAD)
        } else {
            Err(hr::CO_E_OBJNOTCONNECTED)
        }
    }

    /// Call `method` of the object.
    fn call(&self, method: Method) -> Result<Reply, u32> {
        self.usable()?;
        let stub = self.stub();
        if self.is_neutral() {
            return stub.serve(&method);
        }
        // Without its object nothing is sent.
        drop(stub.held().map_err(Why::hr)?);
        call::make(To::Apartment(stub.home()), Ask::Method { stub: stub.clone(), method })
    }

    fn answer(&self, method: Method) -> Answer {
        self.call(method).map(|reply| reply.hr)
    }

    /// The object that `method` makes, as interface `iid`.
    fn object(&self, method: Method, iid: &Guid) -> Result<Com<IUnknown>, u32> {
        self.call(method)?.object.ok_or(hr::E_UNEXPECTED)?.arrive(iid)
    }

    /// Where interface `iid` is. Even an answer that is known is refused in
    /// another apartment (run r5).
    fn place(&self, iid: &Guid) -> Result<usize, u32> {
        self.usable()?;
        let (place, bit) = match *iid {
            IUnknown::IID => return Ok(head::UNKNOWN),
            IMarshal::IID => return Ok(head::MARSHAL),
            IClientSecurity::IID if !self.is_neutral() => return Ok(head::SECURITY),
            IClassFactory::IID => (Some(head::FACTORY), cached::FACTORY),
            ISequentialStream::IID => (Some(head::STREAM), cached::SEQUENTIAL),
            IStream::IID => (Some(head::STREAM), cached::STREAM),
            _ => (None, 0),
        };
        if let Some(place) = place
            && self.cached.load(Ordering::Relaxed) & bit != 0
        {
            return Ok(place);
        }
        // Ask the object (run r3: the object sees the question).
        self.answer(Method::Query(*iid))?;
        let place = place.ok_or(if self.is_neutral() { hr::REGDB_E_IIDNOTREG } else { hr::E_NOINTERFACE })?;
        self.cached.fetch_or(bit, Ordering::Relaxed);
        Ok(place)
    }
}

/// Interface `iid` of a proxy.
pub fn query(proxy: &Shared<Proxy>, iid: &Guid) -> Result<Com<IUnknown>, u32> {
    let p = GuestPtr::new(proxy.head(proxy.place(iid)?));
    Com::of(p).ok_or(hr::E_NOINTERFACE)
}

// ------------------------------------------------------------ its interfaces

/// The proxy whose method was called with `this`, its interface at `PLACE`.
fn own<const PLACE: usize, I: Interface>(this: GuestPtr<I>) -> Shared<Proxy> {
    at::<Proxy, PLACE>(this.arg())
}

/// `QueryInterface`. `implement!` has another one, which knows only
/// `E_NOINTERFACE`.
extern "system" fn query_interface<const PLACE: usize>(
    this: GuestPtr<IUnknown>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    let own = own::<PLACE, _>(this);
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(GuestPtr::null());
    if iid.is_null() {
        return hr::E_INVALIDARG;
    }
    code(query(&own, &iid.read()).and_then(|p| {
        p.give(out);
        OK
    }))
}

/// The `IUnknown` of the proxy's interface at `$place`, and its other methods.
macro_rules! head {
    ($name:ident: $iface:ident at $place:path { $($methods:tt)* }) => {
        table!($name: $iface [
            query_interface::<{ $place }>, add_reference::<Proxy, { $place }>, release_reference::<Proxy, { $place }>
        ] { $($methods)* });
    };
}

head!(UNKNOWN: IUnknown at head::UNKNOWN {});

head!(FACTORY: IClassFactory at head::FACTORY {
    IClassFactoryVtbl::create_instance(factory::create_instance),
    IClassFactoryVtbl::lock_server(factory::lock_server),
});

mod factory {
    use super::*;

    fn own(this: GuestPtr<IClassFactory>) -> Shared<Proxy> {
        super::own::<{ head::FACTORY }, _>(this)
    }

    pub extern "system" fn create_instance(
        this: GuestPtr<IClassFactory>,
        outer: GuestPtr<IUnknown>,
        iid: GuestPtr<Guid>,
        out: GuestPtr<GuestPtr<IUnknown>>,
    ) -> u32 {
        if out.is_null() {
            return hr::E_POINTER;
        }
        out.write(GuestPtr::null());
        if !outer.is_null() {
            return hr::CLASS_E_NOAGGREGATION;
        }
        let iid = iid.read();
        code(own(this).object(Method::CreateInstance(iid), &iid).and_then(|new| {
            new.give(out);
            OK
        }))
    }

    /// Answered by the proxy: the class object never hears of it, and no
    /// message filter of its thread is asked (native runs r2 and D2).
    pub extern "system" fn lock_server(_this: GuestPtr<IClassFactory>, _lock: u32) -> u32 {
        hr::S_OK
    }
}

head!(STREAM: IStream at head::STREAM {
    ISequentialStreamVtbl::read_bytes(stream::read_bytes),
    ISequentialStreamVtbl::write_bytes(stream::write_bytes),
    IStreamVtbl::seek(stream::seek),
    IStreamVtbl::set_size(stream::set_size),
    IStreamVtbl::copy_to(stream::copy_to),
    IStreamVtbl::commit(stream::commit),
    IStreamVtbl::revert(stream::revert),
    IStreamVtbl::lock_region(stream::lock_region),
    IStreamVtbl::unlock_region(stream::unlock_region),
    IStreamVtbl::stat(stream::stat),
    IStreamVtbl::clone(stream::clone),
});

/// The program's buffers are passed on: all is in one process.
mod stream {
    use super::*;

    fn own<I: Interface>(this: GuestPtr<I>) -> Shared<Proxy> {
        super::own::<{ head::STREAM }, _>(this)
    }

    pub extern "system" fn read_bytes(
        this: GuestPtr<ISequentialStream>,
        data: GuestPtr<u8>,
        len: u32,
        read: GuestPtr<u32>,
    ) -> u32 {
        code(own(this).answer(Method::Read { data, len, read }))
    }

    pub extern "system" fn write_bytes(
        this: GuestPtr<ISequentialStream>,
        data: GuestPtr<u8>,
        len: u32,
        written: GuestPtr<u32>,
    ) -> u32 {
        code(own(this).answer(Method::Write { data, len, written }))
    }

    pub extern "system" fn seek(this: GuestPtr<IStream>, distance: Arg64, origin: u32, position: GuestPtr<u64>) -> u32 {
        code(own(this).answer(Method::Seek { distance: distance.0 as i64, origin, position }))
    }

    pub extern "system" fn set_size(this: GuestPtr<IStream>, size: Arg64) -> u32 {
        code(own(this).answer(Method::SetSize(size.0)))
    }

    /// Reads through the proxy and writes to `to` here.
    pub extern "system" fn copy_to(
        this: GuestPtr<IStream>,
        to: GuestPtr<IStream>,
        len: Arg64,
        read: GuestPtr<u64>,
        written: GuestPtr<u64>,
    ) -> u32 {
        if to.is_null() {
            return hr::STG_E_INVALIDPOINTER;
        }
        let own = own(this);
        let (mut all_read, mut all_written) = (0, 0);
        let mut copy = || {
            let mut data = [0u8; 4096];
            while all_read < len.0 {
                let part = (len.0 - all_read).min(data.len() as u64) as u32;
                let (mut got, mut put) = (0, 0);
                let bytes = GuestPtr::of(&mut data).cast();
                own.answer(Method::Read { data: bytes, len: part, read: GuestPtr::of(&mut got) })?;
                if got == 0 {
                    break;
                }
                all_read += u64::from(got);
                let answer = check(to.base().write_bytes(bytes, got, GuestPtr::of(&mut put)));
                all_written += u64::from(put);
                answer?;
                if put < got {
                    break;
                }
            }
            OK
        };
        let answer = copy();
        for (out, n) in [(read, all_read), (written, all_written)] {
            if !out.is_null() {
                out.write(n);
            }
        }
        code(answer)
    }

    pub extern "system" fn commit(this: GuestPtr<IStream>, flags: u32) -> u32 {
        code(own(this).answer(Method::Commit(flags)))
    }

    pub extern "system" fn revert(this: GuestPtr<IStream>) -> u32 {
        code(own(this).answer(Method::Revert))
    }

    pub extern "system" fn lock_region(this: GuestPtr<IStream>, at: Arg64, len: Arg64, kind: u32) -> u32 {
        code(own(this).answer(Method::LockRegion { at: at.0, len: len.0, kind }))
    }

    pub extern "system" fn unlock_region(this: GuestPtr<IStream>, at: Arg64, len: Arg64, kind: u32) -> u32 {
        code(own(this).answer(Method::UnlockRegion { at: at.0, len: len.0, kind }))
    }

    pub extern "system" fn stat(this: GuestPtr<IStream>, out: GuestPtr<StatStg>, flag: u32) -> u32 {
        code(own(this).answer(Method::Stat { out, flag }))
    }

    pub extern "system" fn clone(this: GuestPtr<IStream>, out: GuestPtr<GuestPtr<IStream>>) -> u32 {
        if out.is_null() {
            return hr::E_POINTER;
        }
        out.write(GuestPtr::null());
        code(own(this).object(Method::Clone, &IStream::IID).and_then(|new| {
            out.write(new.into_raw().cast());
            OK
        }))
    }
}

head!(MARSHAL: IMarshal at head::MARSHAL {
    IMarshalVtbl::get_unmarshal_class(standard::get_unmarshal_class),
    IMarshalVtbl::get_marshal_size_max(standard::get_marshal_size_max),
    IMarshalVtbl::marshal_interface(standard::marshal_interface),
    IMarshalVtbl::unmarshal_interface(standard::unmarshal_interface),
    IMarshalVtbl::release_marshal_data(standard::release_marshal_data),
    IMarshalVtbl::disconnect_object(standard::disconnect_object),
});

/// The proxy marshals as its object: standard marshaling.
mod standard {
    use super::*;

    pub extern "system" fn get_unmarshal_class(
        _this: GuestPtr<IMarshal>,
        _iid: GuestPtr<Guid>,
        _object: GuestPtr<IUnknown>,
        _context: u32,
        _dest: GuestPtr<u8>,
        _flags: u32,
        out: GuestPtr<Guid>,
    ) -> u32 {
        code(give_class(out, CLSID_STDMARSHAL))
    }

    pub extern "system" fn get_marshal_size_max(
        _this: GuestPtr<IMarshal>,
        _iid: GuestPtr<Guid>,
        _object: GuestPtr<IUnknown>,
        _context: u32,
        _dest: GuestPtr<u8>,
        _flags: u32,
        out: GuestPtr<u32>,
    ) -> u32 {
        code(give_size(out, objref::SIZE))
    }

    pub extern "system" fn marshal_interface(
        this: GuestPtr<IMarshal>,
        stream: GuestPtr<IStream>,
        iid: GuestPtr<Guid>,
        _object: GuestPtr<IUnknown>,
        context: u32,
        dest: GuestPtr<u8>,
        flags: u32,
    ) -> u32 {
        marshal::CoMarshalInterface(stream, iid, this.base(), context, dest, flags)
    }

    pub extern "system" fn unmarshal_interface(
        _this: GuestPtr<IMarshal>,
        stream: GuestPtr<IStream>,
        iid: GuestPtr<Guid>,
        out: GuestPtr<GuestPtr<IUnknown>>,
    ) -> u32 {
        marshal::CoUnmarshalInterface(stream, iid, out)
    }

    pub extern "system" fn release_marshal_data(_this: GuestPtr<IMarshal>, stream: GuestPtr<IStream>) -> u32 {
        marshal::CoReleaseMarshalData(stream)
    }

    pub extern "system" fn disconnect_object(_this: GuestPtr<IMarshal>, _reserved: u32) -> u32 {
        hr::S_OK
    }
}

head!(SECURITY: IClientSecurity at head::SECURITY {
    IClientSecurityVtbl::query_blanket(blanket::query_blanket),
    IClientSecurityVtbl::set_blanket(blanket::set_blanket),
    IClientSecurityVtbl::copy_proxy(blanket::copy_proxy),
});

mod blanket {
    use super::*;

    pub extern "system" fn query_blanket(
        _this: GuestPtr<IClientSecurity>,
        _proxy: GuestPtr<IUnknown>,
        authn: GuestPtr<u32>,
        authz: GuestPtr<u32>,
        name: GuestPtr<GuestPtr<u16>>,
        level: GuestPtr<u32>,
        imp: GuestPtr<u32>,
        identity: GuestPtr<GuestPtr<u8>>,
        caps: GuestPtr<u32>,
    ) -> u32 {
        code(security::give_blanket([authn, authz, level, imp, caps], name, identity))
    }

    pub extern "system" fn set_blanket(
        _this: GuestPtr<IClientSecurity>,
        _proxy: GuestPtr<IUnknown>,
        _authn: u32,
        _authz: u32,
        _name: GuestPtr<u16>,
        _level: u32,
        _imp: u32,
        _identity: GuestPtr<u8>,
        _caps: u32,
    ) -> u32 {
        hr::S_OK
    }

    pub extern "system" fn copy_proxy(
        _this: GuestPtr<IClientSecurity>,
        proxy: GuestPtr<IUnknown>,
        out: GuestPtr<GuestPtr<IUnknown>>,
    ) -> u32 {
        if out.is_null() {
            return hr::E_POINTER;
        }
        code(Com::of(proxy).ok_or(hr::E_INVALIDARG).and_then(|copy| {
            copy.give(out);
            OK
        }))
    }
}

// ------------------------------------------------------------ what the program asks of a proxy

/// `BOOL CoIsHandlerConnected(LPUNKNOWN pUnk)`: FALSE for a proxy whose
/// object is gone; anything that is not a proxy is connected.
#[unsafe(no_mangle)]
pub extern "system" fn CoIsHandlerConnected(p: GuestPtr<IUnknown>) -> u32 {
    u32::from(!p.is_null() && Proxy::of(p).is_none_or(|proxy| proxy.stub().is_live()))
}

/// `HRESULT CoDecodeProxy(DWORD dwClientPid, UINT64 ui64ProxyAddress,
/// PServerInformation pServerInformation)`: of this process's proxies;
/// another process's COM cannot be looked into: `E_ACCESSDENIED`. The address
/// is a number, that of any process's memory.
#[unsafe(no_mangle)]
pub extern "system" fn CoDecodeProxy(pid: u32, address: u64, out: GuestPtr<ServerInformation>) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    if pid != k::GetCurrentProcessId() {
        return hr::E_ACCESSDENIED;
    }
    let Some(proxy) = at_address(address) else { return hr::RPC_E_INVALID_IPID };
    let stub = proxy.stub();
    let object = if stub.is_live() { stub.identity() } else { GuestPtr::null() };
    out.write(ServerInformation { pid, tid: apt::tid_of(stub.home()), address: object.addr() });
    hr::S_OK
}
