//! Standard marshaling of IUnknown, IClassFactory, ISequentialStream and
//! IStream between apartments (D320, runs r3 to r5): stubs, marshal data,
//! proxy managers, the server-side dispatcher, the free-threaded
//! marshaler.

use core::mem::{offset_of, size_of};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use com::guid::{
    CLSID_FREEMARSHALER, CLSID_STDMARSHAL, IID_ICLASSFACTORY, IID_ICLIENTSECURITY, IID_IMARSHAL, IID_ISEQUENTIALSTREAM,
    IID_ISTREAM, IID_IUNKNOWN,
};
use com::hr;
use com::objref::{self, ObjRef};
use guest_common::object::Answer;
use guest_common::{field, invoke};
use nt_types::abi::{
    IClassFactoryVtbl, IClientSecurityVtbl, IExternalConnectionVtbl, ISequentialStreamVtbl, IStreamVtbl, IUnknownVtbl,
    ServerInformation,
};

use crate::apt::{self, MTA, NA};
use crate::base::{self, lock, read_guid, write_guid};
use crate::call::{self, CallRecord, rec};
use crate::f;
use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestPtr, addr_of, vtbl, write_ptr, write_u32, write_u64};
use nt_types::Ptr;

// Call methods (call records).
pub const M_ACTIVATE: u64 = 1;
pub const M_RELEASE: u64 = 2;
pub const M_QI: u64 = 3;
pub const M_CF_CREATE: u64 = 4;
pub const M_CF_LOCK: u64 = 5;
pub const M_READ: u64 = 6;
pub const M_WRITE: u64 = 7;
pub const M_SEEK: u64 = 8;
pub const M_SETSIZE: u64 = 9;
pub const M_COMMIT: u64 = 10;
pub const M_REVERT: u64 = 11;
pub const M_LOCK: u64 = 12;
pub const M_UNLOCK: u64 = 13;
pub const M_STAT: u64 = 14;
pub const M_CLONE: u64 = 15;
/// `IContextCallback`: a function and its argument.
pub const M_CALLBACK: u64 = 16;

/// The interface and the vtable slot of a method call of a program's; not
/// of the calls COM makes for itself, which no message filter sees.
pub fn slot_of(method: u64) -> Option<([u8; 16], u16)> {
    let (iid, slot) = match method {
        M_CF_CREATE => (IID_ICLASSFACTORY, 3),
        M_CF_LOCK => (IID_ICLASSFACTORY, 4),
        M_READ => (IID_ISTREAM, 3),
        M_WRITE => (IID_ISTREAM, 4),
        M_SEEK => (IID_ISTREAM, 5),
        M_SETSIZE => (IID_ISTREAM, 6),
        M_COMMIT => (IID_ISTREAM, 8),
        M_REVERT => (IID_ISTREAM, 9),
        M_LOCK => (IID_ISTREAM, 10),
        M_UNLOCK => (IID_ISTREAM, 11),
        M_STAT => (IID_ISTREAM, 12),
        M_CLONE => (IID_ISTREAM, 13),
        _ => return None,
    };
    Some((iid, slot))
}

/// The object a call record is for.
pub fn object_of(r: u64) -> u64 {
    let s = field!(rec(r), CallRecord.stub).read() as usize;
    if s < MAX_STUBS { STUB_OBJ[s].load(Ordering::Acquire) } else { 0 }
}

/// The interfaces this subset marshals (D320).
pub fn in_subset(iid: &[u8; 16]) -> bool {
    [IID_IUNKNOWN, IID_ICLASSFACTORY, IID_ISEQUENTIALSTREAM, IID_ISTREAM].contains(iid)
}

// ------------------------------------------------------------ stubs

const MAX_STUBS: usize = 256;
const S_FREE: u32 = 0;
const S_LIVE: u32 = 1;
const S_DISCONNECTED: u32 = 2;
const S_DEAD: u32 = 3;
static STUB_STATE: [AtomicU32; MAX_STUBS] = [const { AtomicU32::new(0) }; MAX_STUBS];
static STUB_APT: [AtomicU32; MAX_STUBS] = [const { AtomicU32::new(0) }; MAX_STUBS];
static STUB_OBJ: [AtomicU64; MAX_STUBS] = [const { AtomicU64::new(0) }; MAX_STUBS];
static STUB_REFS: [AtomicU32; MAX_STUBS] = [const { AtomicU32::new(0) }; MAX_STUBS];
static STUB_GEN: [AtomicU32; MAX_STUBS] = [const { AtomicU32::new(0) }; MAX_STUBS];
/// The stub holds an MTA user (made by combase's MTA worker, D322).
static STUB_HOLDS: [AtomicU32; MAX_STUBS] = [const { AtomicU32::new(0) }; MAX_STUBS];
/// How many of the stub's references are `CoLockObjectExternal`'s.
static STUB_LOCKS: [AtomicU32; MAX_STUBS] = [const { AtomicU32::new(0) }; MAX_STUBS];

fn oid(i: usize) -> u64 {
    u64::from(STUB_GEN[i].load(Ordering::Relaxed)) << 16 | i as u64
}

fn stub_of_oid(o: u64) -> Option<usize> {
    let i = (o & 0xFFFF) as usize;
    (i < MAX_STUBS && STUB_STATE[i].load(Ordering::Acquire) != S_FREE && oid(i) == o).then_some(i)
}

/// The stub of `identity` (which has a reference this takes or drops) in
/// apartment `a`.
fn stub_for(identity: u64, a: usize) -> Option<usize> {
    let _g = lock();
    if let Some(i) = (0..MAX_STUBS).find(|&i| {
        STUB_STATE[i].load(Ordering::Acquire) == S_LIVE
            && STUB_OBJ[i].load(Ordering::Acquire) == identity
            && STUB_APT[i].load(Ordering::Acquire) as usize == a
    }) {
        drop_ref_unlocked(identity);
        return Some(i);
    }
    let i = (0..MAX_STUBS).find(|&i| STUB_STATE[i].load(Ordering::Acquire) == S_FREE)?;
    STUB_GEN[i].fetch_add(1, Ordering::Relaxed);
    STUB_APT[i].store(a as u32, Ordering::Release);
    STUB_OBJ[i].store(identity, Ordering::Release);
    STUB_REFS[i].store(0, Ordering::Release);
    STUB_LOCKS[i].store(0, Ordering::Release);
    let holds = a == MTA && base::ts_get(base::ts::worker) != 0;
    if holds {
        apt::mta_user_locked(true);
    }
    STUB_HOLDS[i].store(u32::from(holds), Ordering::Release);
    STUB_STATE[i].store(S_LIVE, Ordering::Release);
    Some(i)
}

/// Released references to drop once the lock is gone: a lock-free list
/// of [`DeferredRelease`] nodes.
static DEFERRED: AtomicU64 = AtomicU64::new(0);

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// A node of [`DEFERRED`]: a zeroed 16-byte process-heap block, reached
    /// through `GuestPtr` projections (another thread may pop it).
    #[repr(C)]
    struct DeferredRelease {
        next: u64 = 0,
        obj: u64 = 8,
    }
}

fn deferred(n: u64) -> GuestPtr<DeferredRelease> {
    GuestPtr::new(n)
}

fn drop_ref_unlocked(obj: u64) {
    // A release can run guest code; never under the lock: push it on a
    // list the caller empties after unlocking.
    let Some(owner) = HeapBlock::new_zeroed(size_of::<DeferredRelease>() as u64) else {
        return;
    };
    field!(deferred(owner.addr()), DeferredRelease.obj).write(obj);
    // The list's until `flush_deferred` pops it.
    let node = owner.into_raw();
    let mut head = DEFERRED.load(Ordering::Acquire);
    loop {
        field!(deferred(node), DeferredRelease.next).write(head);
        match DEFERRED.compare_exchange(head, node, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(h) => head = h,
        }
    }
}

/// Run the releases queued under the lock.
fn flush_deferred() {
    let mut n = DEFERRED.swap(0, Ordering::AcqRel);
    while n != 0 {
        let next = field!(deferred(n), DeferredRelease.next).read();
        let obj = field!(deferred(n), DeferredRelease.obj).read();
        drop(HeapBlock::from_raw(n));
        release_in_apartment(obj, None);
        n = next;
    }
}

/// Release `obj`, on the thread of apartment `a` when it is an STA other
/// than the caller's (an asynchronous call).
fn release_in_apartment(obj: u64, a: Option<usize>) {
    match a {
        Some(sta) if sta != MTA && sta != NA && apt::own() != Some(sta) && apt::is_sta(sta) => {
            if let Some(r) = call::new_record(M_RELEASE) {
                call::set_arg(r.addr(), 0, obj);
                call::post_async(sta, r);
            }
        }
        _ => {
            base::release(obj);
        }
    }
}

/// Take one public reference of stub `i`.
fn stub_addref(i: usize) {
    STUB_REFS[i].fetch_add(1, Ordering::AcqRel);
}

/// Drop one public reference; the last releases the object.
fn stub_release(i: usize) {
    let mut mta_end = false;
    let obj = {
        let _g = lock();
        if STUB_STATE[i].load(Ordering::Acquire) == S_FREE {
            return;
        }
        let refs = STUB_REFS[i].load(Ordering::Acquire);
        if refs > 1 {
            STUB_REFS[i].store(refs - 1, Ordering::Release);
            return;
        }
        STUB_REFS[i].store(0, Ordering::Release);
        let live = STUB_STATE[i].load(Ordering::Acquire) == S_LIVE;
        STUB_STATE[i].store(S_FREE, Ordering::Release);
        if STUB_HOLDS[i].swap(0, Ordering::AcqRel) != 0 {
            mta_end = apt::mta_user_locked(false);
        }
        let o = STUB_OBJ[i].swap(0, Ordering::AcqRel);
        if live { Some((o, STUB_APT[i].load(Ordering::Acquire) as usize)) } else { None }
    };
    if let Some((o, a)) = obj {
        release_in_apartment(o, Some(a));
    }
    if mta_end {
        apt::mta_ended();
    }
}

// ------------------------------------------------------------ pending marshal data

const MAX_PEND: usize = 512;
const P_FREE: u32 = 0;
const P_NORMAL: u32 = 1;
const P_STRONG: u32 = 2;
const P_WEAK: u32 = 3;
static PEND_STATE: [AtomicU32; MAX_PEND] = [const { AtomicU32::new(0) }; MAX_PEND];
static PEND_STUB: [AtomicU32; MAX_PEND] = [const { AtomicU32::new(0) }; MAX_PEND];
static PEND_ID: [AtomicU64; MAX_PEND] = [const { AtomicU64::new(0) }; MAX_PEND];
/// Table-strong data: the object's identity (a reference) and apartment,
/// so the data outlives `CoDisconnectObject` (D322, run r5).
static PEND_OBJ: [AtomicU64; MAX_PEND] = [const { AtomicU64::new(0) }; MAX_PEND];
static PEND_APT: [AtomicU32; MAX_PEND] = [const { AtomicU32::new(0) }; MAX_PEND];
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

fn ipid(id: u64, o: u64) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&id.to_le_bytes()); // byte-offset: minwine's IPID: the id, then the object
    b[8..].copy_from_slice(&o.to_le_bytes()); // byte-offset: minwine's IPID: the id, then the object
    b
}

fn pend_of(ipid: &[u8; 16]) -> Option<usize> {
    let id = u64::from_le_bytes(ipid[..8].try_into().ok()?); // byte-offset: minwine's IPID: the id
    (0..MAX_PEND).find(|&i| PEND_STATE[i].load(Ordering::Acquire) != P_FREE && PEND_ID[i].load(Ordering::Acquire) == id)
}

// ------------------------------------------------------------ marshaling

/// The free-threaded marshaler's data: OBJREF_CUSTOM with the object.
fn custom_objref(iid: &[u8; 16], obj: u64) -> [u8; objref::SIZE] {
    objref::encode_custom(iid, &CLSID_FREEMARSHALER, obj)
}

/// The proxy manager an interface pointer belongs to, if it is ours: its
/// first qword (an abi read of any object's vtable pointer) is one of our
/// five, and the manager is `p` less that head's offset.
fn proxy_base(p: u64) -> Option<u64> {
    let vt = vtbl::<IUnknownVtbl>(p).addr();
    let vts = [
        (&PX_VT_UNK, px::UNK),
        (&PX_VT_CF, px::CF),
        (&PX_VT_STREAM, px::STREAM),
        (&PX_VT_MARSHAL, px::MARSHAL),
        (&PX_VT_SEC, px::SEC),
    ];
    vts.iter().find(|(v, _)| v.load(Ordering::Acquire) == vt).map(|&(_, off)| p - off)
}

/// Marshal `obj` as `iid` with `MSHLFLAGS` `flags` from the calling
/// apartment; the 68 bytes of data.
pub fn marshal_core(obj: u64, iid: &[u8; 16], flags: u32) -> Result<[u8; objref::SIZE], u32> {
    let a = apt::current().ok_or(hr::CO_E_NOTINITIALIZED)?;
    SECURITY_SET.store(1, Ordering::Release);
    // The free-threaded marshaler: the object itself crosses.
    if let Ok(m) = base::qi(obj, &IID_IMARSHAL) {
        let is_ftm = vtbl::<IUnknownVtbl>(m).addr() == FTM_VT_MARSHAL.load(Ordering::Acquire);
        base::release(m);
        if is_ftm {
            let p = base::qi(obj, iid)?;
            if flags & (objref::MSHLFLAGS_TABLESTRONG | objref::MSHLFLAGS_TABLEWEAK) != 0 {
                base::release(p);
            }
            return Ok(custom_objref(iid, p));
        }
    }
    // A proxy of ours: its stub, once more.
    let (stub, home) = if let Some(px) = proxy_base(obj) {
        let s = field!(proxy(px), ProxyManager.stub).read() as usize;
        (s, STUB_APT[s].load(Ordering::Acquire) as usize)
    } else {
        if !in_subset(iid) {
            return Err(hr::REGDB_E_IIDNOTREG);
        }
        let check = base::qi(obj, iid)?;
        base::release(check);
        let identity = base::identity(obj)?;
        let s = stub_for(identity, a).ok_or(hr::E_OUTOFMEMORY)?;
        flush_deferred();
        (s, a)
    };
    let (sflags, refs) = ObjRef::for_flags(flags);
    let kind = if flags & objref::MSHLFLAGS_TABLEWEAK != 0 {
        P_WEAK
    } else if flags & objref::MSHLFLAGS_TABLESTRONG != 0 {
        P_STRONG
    } else {
        P_NORMAL
    };
    let id = base::next(&NEXT_ID);
    let keep = if kind == P_STRONG {
        let o = STUB_OBJ[stub].load(Ordering::Acquire);
        if o != 0 {
            base::add_ref(o);
        }
        o
    } else {
        0
    };
    {
        let _g = lock();
        let p = (0..MAX_PEND).find(|&i| PEND_STATE[i].load(Ordering::Acquire) == P_FREE).ok_or(hr::E_OUTOFMEMORY)?;
        PEND_ID[p].store(id, Ordering::Release);
        PEND_STUB[p].store(stub as u32, Ordering::Release);
        PEND_OBJ[p].store(keep, Ordering::Release);
        PEND_APT[p].store(home as u32, Ordering::Release);
        PEND_STATE[p].store(kind, Ordering::Release);
        if kind != P_WEAK {
            stub_addref(stub);
        }
    }
    let o = oid(stub);
    Ok(ObjRef { iid: *iid, flags: sflags, refs, oxid: apt::oxid(home), oid: o, ipid: ipid(id, o) }.encode())
}

/// Read marshal data from a stream: the bytes or the HRESULT.
fn read_objref(stream: u64) -> Result<[u8; objref::SIZE], u32> {
    let mut b = [0u8; objref::SIZE];
    let mut got = 0u32;
    let read = field!(vtbl::<ISequentialStreamVtbl>(stream), ISequentialStreamVtbl.read).read();
    let r = ptr::call4(nt_types::wide(read), stream, addr_of(&mut b), objref::SIZE as u64, addr_of(&mut got)) as u32;
    if base::failed(r) {
        return Err(r);
    }
    if got == 0 {
        return Err(hr::STG_E_READFAULT);
    }
    if (got as usize) < objref::SIZE {
        return Err(hr::RPC_E_INVALID_OBJREF);
    }
    Ok(b)
}

/// Unmarshal 68 bytes of data as `iid` in the calling apartment.
pub fn unmarshal_bytes(b: &[u8; objref::SIZE], iid: &[u8; 16]) -> Result<u64, u32> {
    if let Some((clsid, p)) = objref::decode_custom(b)
        && clsid == CLSID_FREEMARSHALER
    {
        if p == 0 {
            return Err(hr::RPC_E_INVALID_OBJREF);
        }
        let r = base::qi(p, iid);
        base::release(p);
        return r;
    }
    let o = ObjRef::decode(b).ok_or(hr::RPC_E_INVALID_OBJREF)?;
    let here = apt::current().ok_or(hr::CO_E_NOTINITIALIZED)?;
    SECURITY_SET.store(1, Ordering::Release);
    let (p, kind) = {
        let _g = lock();
        let p = pend_of(&o.ipid).ok_or(hr::CO_E_OBJNOTCONNECTED)?;
        (p, PEND_STATE[p].load(Ordering::Acquire))
    };
    let mut stub = PEND_STUB[p].load(Ordering::Acquire) as usize;
    let live = stub_of_oid(o.oid) == Some(stub) && STUB_STATE[stub].load(Ordering::Acquire) == S_LIVE;
    if !live {
        // Table-strong data reconnects its object (run r5).
        let obj = PEND_OBJ[p].load(Ordering::Acquire);
        if kind != P_STRONG || obj == 0 {
            return Err(hr::CO_E_OBJNOTCONNECTED);
        }
        base::add_ref(obj);
        stub = stub_for(obj, PEND_APT[p].load(Ordering::Acquire) as usize).ok_or(hr::E_OUTOFMEMORY)?;
        flush_deferred();
        PEND_STUB[p].store(stub as u32, Ordering::Release);
        stub_addref(stub);
    }
    let home = STUB_APT[stub].load(Ordering::Acquire) as usize;
    {
        let _g = lock();
        if kind == P_NORMAL {
            PEND_STATE[p].store(P_FREE, Ordering::Release);
        } else if home != here {
            // Table data: the unmarshaled reference is a new one.
            stub_addref(stub);
        }
    }
    if home == here {
        // The object itself (run r3). It takes no reference of the stub's,
        // so table-weak data, which has none either, can be used again
        // (P14, D1319).
        let obj = STUB_OBJ[stub].load(Ordering::Acquire);
        let r = base::qi(obj, iid);
        if kind == P_NORMAL {
            stub_release(stub);
        }
        return r;
    }
    // A proxy: this reference is the proxy's.
    let px = proxy_for(stub, if home == NA { NA } else { here }, home == NA)?;
    let r = px_qi(px, iid);
    base::release(px);
    r
}

/// Marshal `obj` as `iid` into a call record's marshal data.
pub fn marshal_into_record(r: u64, obj: u64, iid: &[u8; 16]) -> u32 {
    match marshal_core(obj, iid, objref::MSHLFLAGS_NORMAL) {
        Ok(b) => {
            field!(rec(r), CallRecord.objref).write(b);
            hr::S_OK
        }
        Err(e) => e,
    }
}

pub fn unmarshal_record(r: u64, iid: &[u8; 16]) -> Result<u64, u32> {
    unmarshal_bytes(&field!(rec(r), CallRecord.objref).read(), iid)
}

/// QueryInterface of a new object for its creator: an interface that
/// cannot cross is `E_NOINTERFACE` (D319).
pub fn qi_for_creation(p: u64, iid: &[u8; 16]) -> Result<u64, u32> {
    base::qi(p, iid).map_err(|e| if e == hr::REGDB_E_IIDNOTREG { hr::E_NOINTERFACE } else { e })
}

/// A neutral proxy of `obj` (made in the caller's thread, D319).
pub fn neutral_proxy(obj: u64) -> Result<u64, u32> {
    let identity = base::identity(obj)?;
    let s = stub_for(identity, NA).ok_or(hr::E_OUTOFMEMORY)?;
    flush_deferred();
    stub_addref(s);
    proxy_for(s, NA, true)
}

// ------------------------------------------------------------ the API

fn stream_write(stream: u64, b: &[u8; objref::SIZE]) -> u32 {
    let mut buf = *b;
    let write = field!(vtbl::<ISequentialStreamVtbl>(stream), ISequentialStreamVtbl.write).read();
    ptr::call4(nt_types::wide(write), stream, addr_of(&mut buf), objref::SIZE as u64, 0) as u32
}

/// `HRESULT CoMarshalInterface(LPSTREAM pStm, REFIID riid, LPUNKNOWN pUnk, DWORD dwDestContext,
/// LPVOID pvDestContext, DWORD mshlflags)`
#[unsafe(no_mangle)]
pub extern "system" fn CoMarshalInterface(stream: Ptr, iid: Ptr, unk: Ptr, ctx: u32, _pv: Ptr, flags: u32) -> u32 {
    let stream = nt_types::wide(stream);
    let iid = nt_types::wide(iid);
    let unk = nt_types::wide(unk);
    let _pv = nt_types::wide(_pv);
    if stream == 0 || unk == 0 || iid == 0 || !objref::context_known(ctx) || !objref::flags_known(flags) {
        return hr::E_INVALIDARG;
    }
    match marshal_core(unk, &read_guid(iid), flags) {
        Ok(b) => stream_write(stream, &b),
        Err(e) => e,
    }
}

/// `HRESULT CoUnmarshalInterface(LPSTREAM pStm, REFIID riid, LPVOID *ppv)`
#[unsafe(no_mangle)]
pub extern "system" fn CoUnmarshalInterface(stream: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let stream = nt_types::wide(stream);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if stream == 0 || iid == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    let b = match read_objref(stream) {
        Ok(b) => b,
        Err(e) => return e,
    };
    match unmarshal_bytes(&b, &read_guid(iid)) {
        Ok(p) => {
            write_ptr(out, p);
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// `HRESULT CoReleaseMarshalData(LPSTREAM pStm)`: once per data; a second
/// release does nothing (run r5).
#[unsafe(no_mangle)]
pub extern "system" fn CoReleaseMarshalData(stream: Ptr) -> u32 {
    let stream = nt_types::wide(stream);
    if stream == 0 {
        return hr::E_INVALIDARG;
    }
    let b = match read_objref(stream) {
        Ok(b) => b,
        Err(e) => return e,
    };
    if objref::form(&b) == objref::OBJREF_CUSTOM {
        return hr::S_OK;
    }
    let Some(o) = ObjRef::decode(&b) else { return hr::RPC_E_INVALID_OBJREF };
    let stub = {
        let _g = lock();
        let Some(p) = pend_of(&o.ipid) else { return hr::S_OK };
        let kind = PEND_STATE[p].swap(P_FREE, Ordering::AcqRel);
        let keep = PEND_OBJ[p].swap(0, Ordering::AcqRel);
        (kind != P_WEAK).then(|| (PEND_STUB[p].load(Ordering::Acquire) as usize, keep))
    };
    if let Some((s, keep)) = stub {
        stub_release(s);
        if keep != 0 {
            base::release(keep);
        }
    }
    hr::S_OK
}

/// `HRESULT CoMarshalInterThreadInterfaceInStream(REFIID riid, LPUNKNOWN pUnk, LPSTREAM *ppStm)`
#[unsafe(no_mangle)]
pub extern "system" fn CoMarshalInterThreadInterfaceInStream(iid: Ptr, unk: Ptr, out: Ptr) -> u32 {
    let iid = nt_types::wide(iid);
    let unk = nt_types::wide(unk);
    let out = nt_types::wide(out);
    if unk == 0 || iid == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    let bytes = match marshal_core(unk, &read_guid(iid), objref::MSHLFLAGS_NORMAL) {
        Ok(b) => b,
        Err(e) => return e,
    };
    let mut s = 0u64;
    let r = crate::stream::CreateStreamOnHGlobal(0, 1, nt_types::narrow(addr_of(&mut s)));
    if base::failed(r) {
        return r;
    }
    stream_write(s, &bytes);
    crate::stream::rewind(s);
    write_ptr(out, s);
    hr::S_OK
}

/// `HRESULT CoGetInterfaceAndReleaseStream(LPSTREAM pStm, REFIID iid, LPVOID *ppv)`
#[unsafe(no_mangle)]
pub extern "system" fn CoGetInterfaceAndReleaseStream(stream: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let stream = nt_types::wide(stream);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if stream == 0 {
        return hr::E_INVALIDARG;
    }
    let r = CoUnmarshalInterface(nt_types::narrow(stream), nt_types::narrow(iid), nt_types::narrow(out));
    base::release(stream);
    r
}

/// `HRESULT CoDisconnectObject(LPUNKNOWN pUnk, DWORD dwReserved)`: the
/// object's stubs go; proxies keep their cached interfaces, new calls are
/// `CO_E_OBJNOTCONNECTED` (run r5).
#[unsafe(no_mangle)]
pub extern "system" fn CoDisconnectObject(unk: Ptr, _reserved: u32) -> u32 {
    let unk = nt_types::wide(unk);
    if unk == 0 {
        return hr::E_INVALIDARG;
    }
    let Ok(identity) = base::identity(unk) else { return hr::S_OK };
    let mut drop = [0u64; 8];
    let mut n = 0;
    let mut locks = [(0usize, 0u32); 8];
    {
        let _g = lock();
        for i in 0..MAX_STUBS {
            if STUB_STATE[i].load(Ordering::Acquire) == S_LIVE && STUB_OBJ[i].load(Ordering::Acquire) == identity {
                STUB_STATE[i].store(S_DISCONNECTED, Ordering::Release);
                let o = STUB_OBJ[i].swap(0, Ordering::AcqRel);
                if n < drop.len() {
                    drop[n] = o;
                    locks[n] = (i, STUB_LOCKS[i].swap(0, Ordering::AcqRel));
                    n += 1;
                }
            }
        }
    }
    base::release(identity);
    for &o in &drop[..n] {
        base::release(o);
    }
    // The locks of CoLockObjectExternal do not outlive it.
    for &(i, count) in &locks[..n] {
        (0..count).for_each(|_| stub_release(i));
    }
    hr::S_OK
}

/// `HRESULT CoLockObjectExternal(LPUNKNOWN pUnk, BOOL fLock, BOOL
/// fLastUnlockReleases)`: a reference of the object's stub, so that it
/// lives until it is unlocked, disconnected or its apartment ends; an
/// object with `IExternalConnection` is told. Unlocking one that is not
/// locked is `CO_E_OBJNOTREG` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CoLockObjectExternal(unk: Ptr, set: u32, last_releases: u32) -> u32 {
    let unk = nt_types::wide(unk);
    if unk == 0 {
        return hr::E_INVALIDARG;
    }
    let Some(a) = apt::current() else { return hr::CO_E_NOTINITIALIZED };
    let identity = match base::identity(unk) {
        Ok(i) => i,
        Err(e) => return e,
    };
    const EXTCONN_STRONG: u32 = 1;
    let tell = |call: &dyn Fn(u64) -> Answer| {
        if let Ok(c) = base::qi(unk, &com::guid::IID_IEXTERNALCONNECTION) {
            // The connections left, which nothing here needs.
            let _left = call(c);
            base::release(c);
        }
    };
    if set != 0 {
        let Some(s) = stub_for(identity, a) else { return hr::E_OUTOFMEMORY };
        flush_deferred();
        stub_addref(s);
        STUB_LOCKS[s].fetch_add(1, Ordering::AcqRel);
        tell(&|c| invoke!(c, IExternalConnectionVtbl.add_connection(EXTCONN_STRONG, 0u32)));
        return hr::S_OK;
    }
    let locked = {
        let _g = lock();
        let s = (0..MAX_STUBS).find(|&i| {
            STUB_STATE[i].load(Ordering::Acquire) == S_LIVE
                && STUB_OBJ[i].load(Ordering::Acquire) == identity
                && STUB_LOCKS[i].load(Ordering::Acquire) != 0
        });
        s.inspect(|&i| {
            STUB_LOCKS[i].fetch_sub(1, Ordering::AcqRel);
        })
    };
    let r = match locked {
        Some(s) => {
            tell(&|c| invoke!(c, IExternalConnectionVtbl.release_connection(EXTCONN_STRONG, 0u32, last_releases)));
            stub_release(s);
            hr::S_OK
        }
        // More unlocks than locks are no error (native run r1).
        None => hr::S_OK,
    };
    base::release(identity);
    r
}

/// `BOOL CoIsHandlerConnected(LPUNKNOWN pUnk)`: FALSE for a proxy whose
/// object is gone; anything that is not a proxy is connected.
#[unsafe(no_mangle)]
pub extern "system" fn CoIsHandlerConnected(unk: Ptr) -> u32 {
    let unk = nt_types::wide(unk);
    if unk == 0 {
        return 0;
    }
    u32::from(proxy_base(unk).is_none_or(|p| STUB_STATE[px_stub(p)].load(Ordering::Acquire) == S_LIVE))
}

/// `HRESULT CoDecodeProxy(DWORD dwClientPid, UINT64 ui64ProxyAddress,
/// PServerInformation pServerInformation)`: of this process's proxies;
/// another process's COM cannot be looked into: `E_ACCESSDENIED`.
#[unsafe(no_mangle)]
pub extern "system" fn CoDecodeProxy(pid: u32, address: u64, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    let me = k::GetCurrentProcessId();
    if pid != me {
        return hr::E_ACCESSDENIED;
    }
    let found = {
        let _g = lock();
        let heads = [px::UNK, px::CF, px::STREAM, px::MARSHAL, px::SEC];
        let ours = |p: &u64| *p != 0 && heads.iter().any(|off| *p + off == address);
        PROXY.iter().map(|p| p.load(Ordering::Acquire)).find(ours).map(px_stub)
    };
    let Some(s) = found else { return hr::RPC_E_INVALID_IPID };
    let a = STUB_APT[s].load(Ordering::Acquire) as usize;
    let tid = apt::TID[a].load(Ordering::Acquire);
    let info = ServerInformation { pid: me, tid, address: STUB_OBJ[s].load(Ordering::Acquire) };
    GuestPtr::<ServerInformation>::new(out).write(info);
    hr::S_OK
}

/// Whether `CoMarshalInterface` can marshal `obj` as `iid`.
pub fn can_marshal(obj: u64, iid: &[u8; 16]) -> Result<(), u32> {
    base::release(base::qi(obj, iid)?);
    if proxy_base(obj).is_some() || in_subset(iid) {
        return Ok(());
    }
    let m = base::qi(obj, &IID_IMARSHAL).map_err(|_| hr::REGDB_E_IIDNOTREG)?;
    let is_ftm = vtbl::<IUnknownVtbl>(m).addr() == FTM_VT_MARSHAL.load(Ordering::Acquire);
    base::release(m);
    if is_ftm { Ok(()) } else { Err(hr::REGDB_E_IIDNOTREG) }
}

/// Apartment `a` ended: its stubs are dead and their objects released.
pub fn apartment_ended(a: usize) {
    for i in 0..MAX_STUBS {
        let o = {
            let _g = lock();
            if STUB_STATE[i].load(Ordering::Acquire) != S_LIVE || STUB_APT[i].load(Ordering::Acquire) as usize != a {
                continue;
            }
            STUB_STATE[i].store(S_DEAD, Ordering::Release);
            STUB_OBJ[i].swap(0, Ordering::AcqRel)
        };
        if o != 0 {
            base::release(o);
        }
    }
}

// ------------------------------------------------------------ proxy managers

nt_types::abi_struct! {
    // Before: `px::UNK` 0, `CF` 8, `STREAM` 16, `MARSHAL` 24, `SEC` 32, `REFS`
    // 40, `STUB` 48, `APT` 52, `CACHED` 56, `NEUTRAL` 60 and `SIZE` 64.
    #[layout(size = 64, no_padding)]
    /// A proxy manager: a zeroed 64-byte process-heap block. Its head is
    /// five interface pointers the program holds, in this order (the thunks
    /// find the manager at `this - off`, `proxy_base` at `p - off`); then its
    /// state. Threads of several apartments reach it, so only through
    /// `GuestPtr` projections; `refs` and `cached` change only atomically,
    /// through their fields' addresses.
    #[repr(C)]
    struct ProxyManager {
        unk: u64 = 0,
        cf: u64 = 8,
        stream: u64 = 16,
        marshal: u64 = 24,
        sec: u64 = 32,
        refs: u32 = 40,
        _pad0: u32 = 44,
        /// The stub's index.
        stub: u32 = 48,
        /// The apartment it belongs to.
        apt: u32 = 52,
        /// Interfaces already obtained: 1 IClassFactory, 2 ISequentialStream,
        /// 4 IStream.
        cached: u32 = 56,
        /// 1 for a neutral proxy.
        neutral: u32 = 60,
    }
}

/// The head's interface offsets, which the thunks subtract.
mod px {
    use core::mem::offset_of;

    use super::ProxyManager;

    pub const UNK: u64 = offset_of!(ProxyManager, unk) as u64;
    pub const CF: u64 = offset_of!(ProxyManager, cf) as u64;
    pub const STREAM: u64 = offset_of!(ProxyManager, stream) as u64;
    pub const MARSHAL: u64 = offset_of!(ProxyManager, marshal) as u64;
    pub const SEC: u64 = offset_of!(ProxyManager, sec) as u64;
}

fn proxy(p: u64) -> GuestPtr<ProxyManager> {
    GuestPtr::new(p)
}

fn px_refs(p: u64) -> u64 {
    field!(proxy(p), ProxyManager.refs).addr()
}

fn px_stub(p: u64) -> usize {
    field!(proxy(p), ProxyManager.stub).read() as usize
}

fn px_apt(p: u64) -> usize {
    field!(proxy(p), ProxyManager.apt).read() as usize
}

fn px_neutral(p: u64) -> bool {
    field!(proxy(p), ProxyManager.neutral).read() != 0
}

static PX_VT_UNK: AtomicU64 = AtomicU64::new(0);
static PX_VT_CF: AtomicU64 = AtomicU64::new(0);
static PX_VT_STREAM: AtomicU64 = AtomicU64::new(0);
static PX_VT_MARSHAL: AtomicU64 = AtomicU64::new(0);
static PX_VT_SEC: AtomicU64 = AtomicU64::new(0);

const MAX_PROXIES: usize = 256;
static PROXY: [AtomicU64; MAX_PROXIES] = [const { AtomicU64::new(0) }; MAX_PROXIES];

/// The proxy manager of stub `s` in apartment `a` (one per object and
/// apartment), with a reference; it takes the caller's public reference
/// of the stub (a new manager keeps it, an existing one drops it).
fn proxy_for(s: usize, a: usize, neutral: bool) -> Result<u64, u32> {
    let found = {
        let _g = lock();
        (0..MAX_PROXIES)
            .map(|i| PROXY[i].load(Ordering::Acquire))
            .find(|&p| p != 0 && px_stub(p) == s && px_apt(p) == a)
    };
    if let Some(p) = found {
        ptr::fetch_add_u32(px_refs(p), 1);
        stub_release(s);
        return Ok(p);
    }
    let Some(block) = HeapBlock::new_zeroed(size_of::<ProxyManager>() as u64) else {
        stub_release(s);
        return Err(hr::E_OUTOFMEMORY);
    };
    // Its references counted from here: the last `px_release` frees it.
    let p = block.into_raw();
    let m = proxy(p);
    field!(m, ProxyManager.unk).write(PX_VT_UNK.load(Ordering::Acquire));
    field!(m, ProxyManager.cf).write(PX_VT_CF.load(Ordering::Acquire));
    field!(m, ProxyManager.stream).write(PX_VT_STREAM.load(Ordering::Acquire));
    field!(m, ProxyManager.marshal).write(PX_VT_MARSHAL.load(Ordering::Acquire));
    field!(m, ProxyManager.sec).write(PX_VT_SEC.load(Ordering::Acquire));
    field!(m, ProxyManager.refs).write(1);
    field!(m, ProxyManager.stub).write(s as u32);
    field!(m, ProxyManager.apt).write(a as u32);
    field!(m, ProxyManager.neutral).write(u32::from(neutral));
    let _g = lock();
    if let Some(i) = (0..MAX_PROXIES).find(|&i| PROXY[i].load(Ordering::Acquire) == 0) {
        PROXY[i].store(p, Ordering::Release);
    }
    Ok(p)
}

fn px_addref(p: u64) -> u32 {
    ptr::fetch_add_u32(px_refs(p), 1) + 1
}

fn px_release(p: u64) -> u32 {
    let n = ptr::fetch_add_u32(px_refs(p), u32::MAX).wrapping_sub(1);
    if n == 0 {
        {
            let _g = lock();
            if let Some(i) = (0..MAX_PROXIES).find(|&i| PROXY[i].load(Ordering::Acquire) == p) {
                PROXY[i].store(0, Ordering::Release);
            }
        }
        let s = px_stub(p);
        drop(HeapBlock::from_raw(p));
        stub_release(s);
    }
    n
}

/// Make a call to the proxy's object: the record (for its outputs) or the
/// HRESULT.
fn invoke(p: u64, method: u64, args: &[u64]) -> Result<HeapBlock, u32> {
    let neutral = px_neutral(p);
    if !neutral && apt::current() != Some(px_apt(p)) {
        return Err(hr::RPC_E_WRONG_THREAD);
    }
    let s = px_stub(p);
    match STUB_STATE[s].load(Ordering::Acquire) {
        S_LIVE => {}
        S_DEAD | S_FREE => return Err(hr::RPC_E_SERVER_DIED_DNE),
        _ => return Err(hr::CO_E_OBJNOTCONNECTED),
    }
    let Some(record) = call::new_record(method) else {
        return Err(hr::E_OUTOFMEMORY);
    };
    let r = record.addr();
    field!(rec(r), CallRecord.stub).write(s as u64);
    for (i, &v) in args.iter().enumerate() {
        call::set_arg(r, i as u64, v);
    }
    let result = if neutral { dispatch(r) } else { call::call(STUB_APT[s].load(Ordering::Acquire) as usize, &record) };
    if base::failed(result) && method != M_QI {
        return Err(result);
    }
    field!(rec(r), CallRecord.result).write(result);
    Ok(record)
}

/// Run a call: void and HRESULT methods give their HRESULT.
fn invoke_hr(p: u64, method: u64, args: &[u64]) -> u32 {
    match invoke(p, method, args) {
        Ok(r) => field!(rec(r.addr()), CallRecord.result).read(),
        Err(e) => e,
    }
}

/// The proxy manager's QueryInterface.
fn px_qi(p: u64, iid: &[u8; 16]) -> Result<u64, u32> {
    let neutral = px_neutral(p);
    // Even an answer from the cache is refused in another apartment (run
    // r5).
    if !neutral && apt::current() != Some(px_apt(p)) {
        return Err(hr::RPC_E_WRONG_THREAD);
    }
    let (offset, bit) = match *iid {
        x if x == IID_IUNKNOWN => (Some(px::UNK), 0),
        x if x == IID_IMARSHAL => (Some(px::MARSHAL), 0),
        x if x == IID_ICLIENTSECURITY && !neutral => (Some(px::SEC), 0),
        x if x == IID_ICLASSFACTORY => (Some(px::CF), 1),
        x if x == IID_ISEQUENTIALSTREAM => (Some(px::STREAM), 2),
        x if x == IID_ISTREAM => (Some(px::STREAM), 4),
        _ => (None, 0),
    };
    if let Some(off) = offset
        && (bit == 0 || ptr::load_u32(field!(proxy(p), ProxyManager.cached).addr()) & bit != 0)
    {
        px_addref(p);
        return Ok(p + off);
    }
    // Ask the object (run r3: the object sees the question).
    let mut g = *iid;
    let h = invoke_hr(p, M_QI, &[addr_of(&mut g)]);
    if base::failed(h) {
        return Err(h);
    }
    match offset {
        Some(off) => {
            let cached = field!(proxy(p), ProxyManager.cached).addr();
            let c = ptr::load_u32(cached);
            ptr::store_u32(cached, c | bit);
            px_addref(p);
            Ok(p + off)
        }
        None => Err(if neutral { hr::REGDB_E_IIDNOTREG } else { hr::E_NOINTERFACE }),
    }
}

// The five vtables' IUnknown entries, one set per interface offset.
macro_rules! unknown_thunks {
    ($qi:ident, $ar:ident, $rl:ident, $off:expr) => {
        extern "system" fn $qi(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
            let (this, iid, out) = (nt_types::wide(this), nt_types::wide(iid), nt_types::wide(out));
            if out == 0 {
                return hr::E_POINTER;
            }
            match px_qi(this - $off, &read_guid(iid)) {
                Ok(p) => {
                    write_ptr(out, p);
                    hr::S_OK
                }
                Err(e) => {
                    write_ptr(out, 0);
                    e
                }
            }
        }
        extern "system" fn $ar(this: Ptr) -> u32 {
            px_addref(nt_types::wide(this) - $off)
        }
        extern "system" fn $rl(this: Ptr) -> u32 {
            px_release(nt_types::wide(this) - $off)
        }
    };
}
unknown_thunks!(u_qi, u_ar, u_rl, px::UNK);
unknown_thunks!(c_qi, c_ar, c_rl, px::CF);
unknown_thunks!(s_qi, s_ar, s_rl, px::STREAM);
unknown_thunks!(m_qi, m_ar, m_rl, px::MARSHAL);
unknown_thunks!(e_qi, e_ar, e_rl, px::SEC);

// IClassFactory.
extern "system" fn c_create(this: Ptr, outer: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let outer = nt_types::wide(outer);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    write_ptr(out, 0);
    if outer != 0 {
        return hr::CLASS_E_NOAGGREGATION;
    }
    let p = this - px::CF;
    let want = read_guid(iid);
    let mut g = want;
    match invoke(p, M_CF_CREATE, &[addr_of(&mut g)]) {
        Ok(r) => {
            let res = unmarshal_record(r.addr(), &want);
            drop(r);
            match res {
                Ok(o) => {
                    write_ptr(out, o);
                    hr::S_OK
                }
                Err(e) => e,
            }
        }
        Err(e) => e,
    }
}
extern "system" fn c_lock(this: Ptr, lock_: u32) -> u32 {
    let this = nt_types::wide(this);
    invoke_hr(this - px::CF, M_CF_LOCK, &[u64::from(lock_)])
}

// IStream: the caller's buffers are passed through (one process).
extern "system" fn s_read(this: Ptr, pv: Ptr, cb: u32, got: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let pv = nt_types::wide(pv);
    let got = nt_types::wide(got);
    invoke_hr(this - px::STREAM, M_READ, &[pv, u64::from(cb), got])
}
extern "system" fn s_write(this: Ptr, pv: Ptr, cb: u32, done: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let pv = nt_types::wide(pv);
    let done = nt_types::wide(done);
    invoke_hr(this - px::STREAM, M_WRITE, &[pv, u64::from(cb), done])
}
extern "system" fn s_seek(this: Ptr, mv: u64, origin: u32, pos: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let pos = nt_types::wide(pos);
    invoke_hr(this - px::STREAM, M_SEEK, &[mv, u64::from(origin), pos])
}
extern "system" fn s_setsize(this: Ptr, size: u64) -> u32 {
    let this = nt_types::wide(this);
    invoke_hr(this - px::STREAM, M_SETSIZE, &[size])
}
/// `CopyTo` reads through the proxy and writes to the destination here.
extern "system" fn s_copyto(this: Ptr, dst: Ptr, cb: u64, read: Ptr, written: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let dst = nt_types::wide(dst);
    let read = nt_types::wide(read);
    let written = nt_types::wide(written);
    let mut buf = [0u8; 4096];
    let (mut total_r, mut total_w) = (0u64, 0u64);
    let mut left = cb;
    let mut res = hr::S_OK;
    while left > 0 {
        let want = left.min(buf.len() as u64) as u32;
        let mut got = 0u32;
        let r = s_read(
            nt_types::narrow(this),
            nt_types::narrow(addr_of(&mut buf)),
            want,
            nt_types::narrow(addr_of(&mut got)),
        );
        if base::failed(r) {
            res = r;
            break;
        }
        if got == 0 {
            break;
        }
        total_r += u64::from(got);
        let mut put = 0u32;
        let write = field!(vtbl::<ISequentialStreamVtbl>(dst), ISequentialStreamVtbl.write).read();
        let w = ptr::call4(nt_types::wide(write), dst, addr_of(&mut buf), u64::from(got), addr_of(&mut put)) as u32;
        total_w += u64::from(put);
        if base::failed(w) {
            res = w;
            break;
        }
        left -= u64::from(got);
    }
    if read != 0 {
        write_u64(read, total_r);
    }
    if written != 0 {
        write_u64(written, total_w);
    }
    res
}
extern "system" fn s_commit(this: Ptr, flags: u32) -> u32 {
    let this = nt_types::wide(this);
    invoke_hr(this - px::STREAM, M_COMMIT, &[u64::from(flags)])
}
extern "system" fn s_revert(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    invoke_hr(this - px::STREAM, M_REVERT, &[])
}
extern "system" fn s_lock(this: Ptr, off: u64, cb: u64, ty: u32) -> u32 {
    let this = nt_types::wide(this);
    invoke_hr(this - px::STREAM, M_LOCK, &[off, cb, u64::from(ty)])
}
extern "system" fn s_unlock(this: Ptr, off: u64, cb: u64, ty: u32) -> u32 {
    let this = nt_types::wide(this);
    invoke_hr(this - px::STREAM, M_UNLOCK, &[off, cb, u64::from(ty)])
}
extern "system" fn s_stat(this: Ptr, stat: Ptr, flag: u32) -> u32 {
    let this = nt_types::wide(this);
    let stat = nt_types::wide(stat);
    invoke_hr(this - px::STREAM, M_STAT, &[stat, u64::from(flag)])
}
extern "system" fn s_clone(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    write_ptr(out, 0);
    match invoke(this - px::STREAM, M_CLONE, &[]) {
        Ok(r) => {
            let res = unmarshal_record(r.addr(), &IID_ISTREAM);
            drop(r);
            match res {
                Ok(o) => {
                    write_ptr(out, o);
                    hr::S_OK
                }
                Err(e) => e,
            }
        }
        Err(e) => e,
    }
}

// IMarshal: the proxy marshals as its object (standard marshaling).
extern "system" fn m_unmarshal_class(
    _this: Ptr,
    _iid: Ptr,
    _pv: Ptr,
    _ctx: u32,
    _pvctx: Ptr,
    _flags: u32,
    out: Ptr,
) -> u32 {
    let _this = nt_types::wide(_this);
    let _iid = nt_types::wide(_iid);
    let _pv = nt_types::wide(_pv);
    let _pvctx = nt_types::wide(_pvctx);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    write_guid(out, &CLSID_STDMARSHAL);
    hr::S_OK
}
extern "system" fn m_size_max(_this: Ptr, _iid: Ptr, _pv: Ptr, _ctx: u32, _pvctx: Ptr, _flags: u32, out: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    let _iid = nt_types::wide(_iid);
    let _pv = nt_types::wide(_pv);
    let _pvctx = nt_types::wide(_pvctx);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u32(out, objref::SIZE as u32);
    hr::S_OK
}
extern "system" fn m_marshal(this: Ptr, stream: Ptr, iid: Ptr, _pv: Ptr, ctx: u32, pvctx: Ptr, flags: u32) -> u32 {
    let this = nt_types::wide(this);
    let stream = nt_types::wide(stream);
    let iid = nt_types::wide(iid);
    let _pv = nt_types::wide(_pv);
    let pvctx = nt_types::wide(pvctx);
    CoMarshalInterface(
        nt_types::narrow(stream),
        nt_types::narrow(iid),
        nt_types::narrow(this - px::MARSHAL),
        ctx,
        nt_types::narrow(pvctx),
        flags,
    )
}
extern "system" fn m_unmarshal(_this: Ptr, stream: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    let stream = nt_types::wide(stream);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    CoUnmarshalInterface(nt_types::narrow(stream), nt_types::narrow(iid), nt_types::narrow(out))
}
extern "system" fn m_release_data(_this: Ptr, stream: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    let stream = nt_types::wide(stream);
    CoReleaseMarshalData(nt_types::narrow(stream))
}
extern "system" fn m_disconnect(_this: Ptr, _reserved: u32) -> u32 {
    let _this = nt_types::wide(_this);
    hr::S_OK
}

// IClientSecurity (run r3's blanket).
extern "system" fn e_query(
    _this: Ptr,
    _proxy: Ptr,
    authn: Ptr,
    authz: Ptr,
    principal: Ptr,
    level: Ptr,
    imp: Ptr,
    info: Ptr,
    caps: Ptr,
) -> u32 {
    let _this = nt_types::wide(_this);
    let _proxy = nt_types::wide(_proxy);
    let authn = nt_types::wide(authn);
    let authz = nt_types::wide(authz);
    let principal = nt_types::wide(principal);
    let level = nt_types::wide(level);
    let imp = nt_types::wide(imp);
    let info = nt_types::wide(info);
    let caps = nt_types::wide(caps);
    for (p, v) in [(authn, 10u32), (authz, 0), (level, 6), (imp, 2), (caps, 0)] {
        if p != 0 {
            write_u32(p, v);
        }
    }
    for p in [principal, info] {
        if p != 0 {
            write_ptr(p, 0);
        }
    }
    hr::S_OK
}
extern "system" fn e_set(
    _this: Ptr,
    _proxy: Ptr,
    _a: u32,
    _b: u32,
    _c: Ptr,
    _d: u32,
    _e: u32,
    _f: Ptr,
    _g: u32,
) -> u32 {
    let _this = nt_types::wide(_this);
    let _proxy = nt_types::wide(_proxy);
    let _c = nt_types::wide(_c);
    let _f = nt_types::wide(_f);
    hr::S_OK
}
extern "system" fn e_copy(_this: Ptr, proxy: Ptr, out: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    let proxy = nt_types::wide(proxy);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    base::add_ref(proxy);
    write_ptr(out, proxy);
    hr::S_OK
}

/// `HRESULT CoQueryProxyBlanket(IUnknown *pProxy, DWORD *pwAuthnSvc, DWORD *pAuthzSvc,
/// LPOLESTR *pServerPrincName, DWORD *pAuthnLevel, DWORD *pImpLevel,
/// RPC_AUTH_IDENTITY_HANDLE *pAuthInfo, DWORD *pCapabilites)`
#[unsafe(no_mangle)]
pub extern "system" fn CoQueryProxyBlanket(
    proxy: Ptr,
    authn: Ptr,
    authz: Ptr,
    principal: Ptr,
    level: Ptr,
    imp: Ptr,
    info: Ptr,
    caps: Ptr,
) -> u32 {
    let proxy = nt_types::wide(proxy);
    let authn = nt_types::wide(authn);
    let authz = nt_types::wide(authz);
    let principal = nt_types::wide(principal);
    let level = nt_types::wide(level);
    let imp = nt_types::wide(imp);
    let info = nt_types::wide(info);
    let caps = nt_types::wide(caps);
    if proxy == 0 {
        return hr::E_INVALIDARG;
    }
    match base::qi(proxy, &IID_ICLIENTSECURITY) {
        Ok(s) => {
            let query = field!(vtbl::<IClientSecurityVtbl>(s), IClientSecurityVtbl.query_blanket).read();
            let r =
                ptr::call9(nt_types::wide(query), [s, proxy, authn, authz, principal, level, imp, info, caps]) as u32;
            base::release(s);
            r
        }
        Err(e) => e,
    }
}

/// Whether the process's COM security is set: by `CoInitializeSecurity`,
/// or by the first interface marshaled or unmarshaled (Learn: COM then
/// calls it with the registry's defaults).
static SECURITY_SET: AtomicU32 = AtomicU32::new(0);

/// `HRESULT CoInitializeSecurity(PSECURITY_DESCRIPTOR pSecDesc, LONG
/// cAuthSvc, SOLE_AUTHENTICATION_SERVICE *asAuthSvc, void *pReserved1, DWORD
/// dwAuthnLevel, DWORD dwImpLevel, void *pAuthList, DWORD dwCapabilities,
/// void *pReserved3)` (M10, D780): once per process (Learn): S_OK the first
/// time, RPC_E_TOO_LATE after that or once an interface was marshaled or
/// unmarshaled. minwine's calls stay in the process and are not
/// authenticated (D320), so the settings change nothing. A thread with no
/// apartment is CO_E_NOTINITIALIZED (inferred; m10_witcher_imports
/// observes it); the arguments are not checked (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CoInitializeSecurity(
    _descriptor: Ptr,
    _services: i32,
    _service_list: Ptr,
    _reserved1: Ptr,
    _authn_level: u32,
    _imp_level: u32,
    _auth_list: Ptr,
    _capabilities: u32,
    _reserved3: Ptr,
) -> u32 {
    let _descriptor = nt_types::wide(_descriptor);
    let _service_list = nt_types::wide(_service_list);
    let _reserved1 = nt_types::wide(_reserved1);
    let _auth_list = nt_types::wide(_auth_list);
    let _reserved3 = nt_types::wide(_reserved3);
    if apt::current().is_none() {
        return hr::CO_E_NOTINITIALIZED;
    }
    if SECURITY_SET.swap(1, Ordering::AcqRel) != 0 {
        return hr::RPC_E_TOO_LATE;
    }
    hr::S_OK
}

/// `HRESULT CoSetProxyBlanket(IUnknown *pProxy, DWORD dwAuthnSvc, DWORD dwAuthzSvc,
/// OLECHAR *pServerPrincName, DWORD dwAuthnLevel, DWORD dwImpLevel,
/// RPC_AUTH_IDENTITY_HANDLE pAuthInfo, DWORD dwCapabilities)`: accepted;
/// in-process calls are not authenticated.
#[unsafe(no_mangle)]
pub extern "system" fn CoSetProxyBlanket(
    proxy: Ptr,
    _a: u32,
    _b: u32,
    _c: Ptr,
    _d: u32,
    _e: u32,
    _f: Ptr,
    _g: u32,
) -> u32 {
    let proxy = nt_types::wide(proxy);
    let _c = nt_types::wide(_c);
    let _f = nt_types::wide(_f);
    if proxy == 0 {
        return hr::E_INVALIDARG;
    }
    match base::qi(proxy, &IID_ICLIENTSECURITY) {
        Ok(s) => {
            base::release(s);
            hr::S_OK
        }
        Err(e) => e,
    }
}

// ------------------------------------------------------------ the server side

/// The method `m` names (`|v| field!(v, IStreamVtbl.seek)`) of the
/// interface pointer `i`: only that slot of its vtable is read.
fn method_of<V>(i: u64, m: fn(GuestPtr<V>) -> GuestPtr<nt_types::Ptr>) -> u64 {
    nt_types::wide(m(vtbl(i)).read())
}

/// Call `method` of `obj` under the guard: an exception is
/// `RPC_E_SERVERFAULT` (run r3).
fn guarded(obj: u64, method: u64, a: &[u64]) -> u32 {
    guarded_wide(obj, method, &[], a)
}

/// [`guarded`] with 64-bit arguments by value (`LARGE_INTEGER`) before
/// the others: each is two stack words on x86.
fn guarded_wide(obj: u64, method: u64, big: &[u64], a: &[u64]) -> u32 {
    let mut args = [obj, 0, 0, 0, 0, 0];
    let mut n = 1;
    let mut put = |v: u64| {
        args[n] = v;
        n += 1;
    };
    for &v in big {
        put(v);
        if ptr::PTR_BYTES == 4 {
            put(v >> 32);
        }
    }
    a.iter().for_each(|&v| put(v));
    match ptr::guarded_call(method, args) {
        Ok(r) => r as u32,
        Err(_) => hr::RPC_E_SERVERFAULT,
    }
}

/// Run call record `r` in its target apartment (call.rs).
pub fn dispatch(r: u64) -> u32 {
    let method = field!(rec(r), CallRecord.method).read();
    match method {
        M_ACTIVATE => return crate::activate::remote_activate(r),
        M_RELEASE => {
            base::release(call::arg(r, 0));
            return hr::S_OK;
        }
        M_CALLBACK => return guarded(call::arg(r, 1), call::arg(r, 0), &[]),
        _ => {}
    }
    let s = field!(rec(r), CallRecord.stub).read() as usize;
    if s >= MAX_STUBS || STUB_STATE[s].load(Ordering::Acquire) != S_LIVE {
        return hr::CO_E_OBJNOTCONNECTED;
    }
    let obj = STUB_OBJ[s].load(Ordering::Acquire);
    let a = |i| call::arg(r, i);
    let with = |iid: &[u8; 16], f: &dyn Fn(u64) -> u32| -> u32 {
        match base::qi(obj, iid) {
            Ok(i) => {
                let h = f(i);
                base::release(i);
                h
            }
            Err(e) => e,
        }
    };
    match method {
        M_QI => {
            let mut out = 0u64;
            let h =
                guarded(obj, method_of(obj, |v| field!(v, IUnknownVtbl.query_interface)), &[a(0), addr_of(&mut out)]);
            if !base::failed(h) && out != 0 {
                base::release(out);
            }
            h
        }
        M_CF_CREATE => with(&IID_ICLASSFACTORY, &|f| {
            let iid = read_guid(a(0));
            let mut out = 0u64;
            let mut g = iid;
            let create = method_of(f, |v| field!(v, IClassFactoryVtbl.create_instance));
            let h = guarded(f, create, &[0, addr_of(&mut g), addr_of(&mut out)]);
            if base::failed(h) || out == 0 {
                return if base::failed(h) { h } else { hr::E_NOINTERFACE };
            }
            let res = if in_subset(&iid) { marshal_into_record(r, out, &iid) } else { hr::REGDB_E_IIDNOTREG };
            base::release(out);
            res
        }),
        M_CF_LOCK => with(&IID_ICLASSFACTORY, &|f| {
            guarded(f, method_of(f, |v| field!(v, IClassFactoryVtbl.lock_server)), &[a(0)])
        }),
        M_READ => with(&IID_ISEQUENTIALSTREAM, &|i| {
            guarded(i, method_of(i, |v| field!(v, ISequentialStreamVtbl.read)), &[a(0), a(1), a(2)])
        }),
        M_WRITE => with(&IID_ISEQUENTIALSTREAM, &|i| {
            guarded(i, method_of(i, |v| field!(v, ISequentialStreamVtbl.write)), &[a(0), a(1), a(2)])
        }),
        M_SEEK => with(&IID_ISTREAM, &|i| {
            guarded_wide(i, method_of(i, |v| field!(v, IStreamVtbl.seek)), &[a(0)], &[a(1), a(2)])
        }),
        M_SETSIZE => {
            with(&IID_ISTREAM, &|i| guarded_wide(i, method_of(i, |v| field!(v, IStreamVtbl.set_size)), &[a(0)], &[]))
        }
        M_COMMIT => with(&IID_ISTREAM, &|i| guarded(i, method_of(i, |v| field!(v, IStreamVtbl.commit)), &[a(0)])),
        M_REVERT => with(&IID_ISTREAM, &|i| guarded(i, method_of(i, |v| field!(v, IStreamVtbl.revert)), &[])),
        M_LOCK => with(&IID_ISTREAM, &|i| {
            guarded_wide(i, method_of(i, |v| field!(v, IStreamVtbl.lock_region)), &[a(0), a(1)], &[a(2)])
        }),
        M_UNLOCK => with(&IID_ISTREAM, &|i| {
            guarded_wide(i, method_of(i, |v| field!(v, IStreamVtbl.unlock_region)), &[a(0), a(1)], &[a(2)])
        }),
        M_STAT => with(&IID_ISTREAM, &|i| guarded(i, method_of(i, |v| field!(v, IStreamVtbl.stat)), &[a(0), a(1)])),
        M_CLONE => with(&IID_ISTREAM, &|i| {
            let mut out = 0u64;
            let h = guarded(i, method_of(i, |v| field!(v, IStreamVtbl.clone)), &[addr_of(&mut out)]);
            if base::failed(h) || out == 0 {
                return if base::failed(h) { h } else { hr::E_NOINTERFACE };
            }
            let res = marshal_into_record(r, out, &IID_ISTREAM);
            base::release(out);
            res
        }),
        _ => hr::E_NOTIMPL,
    }
}

// ------------------------------------------------------------ the free-threaded marshaler

nt_types::abi_struct! {
    // Before: `ftm::UNK` 0, `MARSHAL` 8, `REFS` 16, `OUTER` 24 and `SIZE` 32.
    #[layout(size = 32, no_padding)]
    /// The free-threaded marshaler: a zeroed 32-byte process-heap block whose
    /// head is the inner IUnknown and the IMarshal that delegates to the outer
    /// object, in this order (the IMarshal thunks find it at `m - off`); then
    /// the references and the outer object. Any thread may hold it, so it is
    /// reached only through `GuestPtr` projections; `refs` changes only
    /// atomically, through its field's address.
    #[repr(C)]
    struct FreeThreadedMarshaler {
        unk: u64 = 0,
        marshal: u64 = 8,
        refs: u32 = 16,
        _pad0: u32 = 20,
        outer: u64 = 24,
    }
}

fn ftm(o: u64) -> GuestPtr<FreeThreadedMarshaler> {
    GuestPtr::new(o)
}

fn ftm_refs(o: u64) -> u64 {
    field!(ftm(o), FreeThreadedMarshaler.refs).addr()
}

static FTM_VT_UNK: AtomicU64 = AtomicU64::new(0);
static FTM_VT_MARSHAL: AtomicU64 = AtomicU64::new(0);

extern "system" fn fu_qi(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    let g = read_guid(iid);
    if g == IID_IUNKNOWN {
        ptr::fetch_add_u32(ftm_refs(this), 1);
        write_ptr(out, this);
        return hr::S_OK;
    }
    if g == IID_IMARSHAL {
        base::add_ref(field!(ftm(this), FreeThreadedMarshaler.outer).read());
        write_ptr(out, field!(ftm(this), FreeThreadedMarshaler.marshal).addr());
        return hr::S_OK;
    }
    write_ptr(out, 0);
    hr::E_NOINTERFACE
}
extern "system" fn fu_ar(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    ptr::fetch_add_u32(ftm_refs(this), 1) + 1
}
extern "system" fn fu_rl(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let n = ptr::fetch_add_u32(ftm_refs(this), u32::MAX).wrapping_sub(1);
    if n == 0 {
        drop(HeapBlock::from_raw(this));
    }
    n
}
/// The outer object of the marshaler whose IMarshal is `m`.
fn outer_of(m: u64) -> u64 {
    let o = ftm(m - offset_of!(FreeThreadedMarshaler, marshal) as u64);
    field!(o, FreeThreadedMarshaler.outer).read()
}
extern "system" fn fm_qi(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    let o = outer_of(this);
    ptr::call3(nt_types::wide(field!(base::unknown(o), IUnknownVtbl.query_interface).read()), o, iid, out) as u32
}
extern "system" fn fm_ar(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    base::add_ref(outer_of(this))
}
extern "system" fn fm_rl(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    base::release(outer_of(this))
}
extern "system" fn fm_class(_this: Ptr, _iid: Ptr, _pv: Ptr, _ctx: u32, _pvctx: Ptr, _flags: u32, out: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    let _iid = nt_types::wide(_iid);
    let _pv = nt_types::wide(_pv);
    let _pvctx = nt_types::wide(_pvctx);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    write_guid(out, &CLSID_FREEMARSHALER);
    hr::S_OK
}
extern "system" fn fm_marshal(this: Ptr, stream: Ptr, iid: Ptr, pv: Ptr, ctx: u32, pvctx: Ptr, flags: u32) -> u32 {
    let this = nt_types::wide(this);
    let stream = nt_types::wide(stream);
    let iid = nt_types::wide(iid);
    let pv = nt_types::wide(pv);
    let pvctx = nt_types::wide(pvctx);
    let _ = pv;
    CoMarshalInterface(
        nt_types::narrow(stream),
        nt_types::narrow(iid),
        nt_types::narrow(outer_of(this)),
        ctx,
        nt_types::narrow(pvctx),
        flags,
    )
}

/// `HRESULT CoCreateFreeThreadedMarshaler(LPUNKNOWN punkOuter, LPUNKNOWN *ppunkMarshal)`
#[unsafe(no_mangle)]
pub extern "system" fn CoCreateFreeThreadedMarshaler(outer: Ptr, out: Ptr) -> u32 {
    let outer = nt_types::wide(outer);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    let Some(object) = HeapBlock::new_zeroed(size_of::<FreeThreadedMarshaler>() as u64) else {
        write_ptr(out, 0);
        return hr::E_OUTOFMEMORY;
    };
    let o = object.addr();
    let m = ftm(o);
    field!(m, FreeThreadedMarshaler.unk).write(FTM_VT_UNK.load(Ordering::Acquire));
    field!(m, FreeThreadedMarshaler.marshal).write(FTM_VT_MARSHAL.load(Ordering::Acquire));
    field!(m, FreeThreadedMarshaler.refs).write(1);
    // Without an outer object, the marshaler is its own.
    field!(m, FreeThreadedMarshaler.outer).write(if outer != 0 { outer } else { o });
    // The caller's until its last `Release`.
    write_ptr(out, object.into_raw());
    hr::S_OK
}

pub fn init() -> bool {
    let unk = [f!(u_qi), f!(u_ar), f!(u_rl)];
    PX_VT_UNK.store(base::vtable(&unk), Ordering::Release);
    PX_VT_CF.store(base::vtable(&[f!(c_qi), f!(c_ar), f!(c_rl), f!(c_create), f!(c_lock)]), Ordering::Release);
    PX_VT_STREAM.store(
        base::vtable(&[
            f!(s_qi),
            f!(s_ar),
            f!(s_rl),
            f!(s_read),
            f!(s_write),
            f!(s_seek),
            f!(s_setsize),
            f!(s_copyto),
            f!(s_commit),
            f!(s_revert),
            f!(s_lock),
            f!(s_unlock),
            f!(s_stat),
            f!(s_clone),
        ]),
        Ordering::Release,
    );
    PX_VT_MARSHAL.store(
        base::vtable(&[
            f!(m_qi),
            f!(m_ar),
            f!(m_rl),
            f!(m_unmarshal_class),
            f!(m_size_max),
            f!(m_marshal),
            f!(m_unmarshal),
            f!(m_release_data),
            f!(m_disconnect),
        ]),
        Ordering::Release,
    );
    PX_VT_SEC
        .store(base::vtable(&[f!(e_qi), f!(e_ar), f!(e_rl), f!(e_query), f!(e_set), f!(e_copy)]), Ordering::Release);
    FTM_VT_UNK.store(base::vtable(&[f!(fu_qi), f!(fu_ar), f!(fu_rl)]), Ordering::Release);
    FTM_VT_MARSHAL.store(
        base::vtable(&[
            f!(fm_qi),
            f!(fm_ar),
            f!(fm_rl),
            f!(fm_class),
            f!(m_size_max),
            f!(fm_marshal),
            f!(m_unmarshal),
            f!(m_release_data),
            f!(m_disconnect),
        ]),
        Ordering::Release,
    );
    PX_VT_UNK.load(Ordering::Acquire) != 0
}
