//! The system's monikers (D1319): file, item, anti, pointer, class, OBJREF
//! and generic composite monikers, and what makes and compares them. Each
//! method answers for each class as Learn's page of the `IMoniker` method
//! says.

use com::guid::{
    CLSID_ANTIMONIKER, CLSID_CLASSMONIKER, CLSID_COMPOSITEMONIKER, CLSID_FILEMONIKER, CLSID_ITEMMONIKER,
    CLSID_OBJREFMONIKER, CLSID_POINTERMONIKER, IID_ICLASSACTIVATOR, IID_ICLASSFACTORY, IID_ILOCKBYTES, IID_IMONIKER,
    IID_IOLEITEMCONTAINER, IID_IPARSEDISPLAYNAME, IID_IPERSIST, IID_IPERSISTFILE, IID_IPERSISTSTORAGE,
    IID_IPERSISTSTREAM, IID_IROTDATA, IID_ISEQUENTIALSTREAM, IID_ISTORAGE, IID_ISTREAM, IID_IUNKNOWN,
};
use com::hr;
use guest_common::object::{
    self, Answer, Class, Com, FALSE, OK, Shared, query, read_guid, received, same_object, write_guid,
};
use guest_common::ptr::Arg64;
use guest_common::{interface, invoke};
use nt_types::Ptr;
use nt_types::abi::{
    IBindCtxVtbl, IClassActivatorVtbl, IClassFactoryVtbl, IMonikerVtbl, IOleItemContainerVtbl, IParseDisplayNameVtbl,
    IPersistFileVtbl, IPersistStorageVtbl, IRotDataVtbl, IRunningObjectTableVtbl, IStreamVtbl,
};
use ole_core::moniker::{self as wire, FileData};
use ole_core::path::{self, Common, hash_text, same_text, upper_text};

use crate::bind::{self, OneMoniker, is_equal};
use crate::imports::{self as k, CoTaskBlock, ProcessHeap};
use crate::old::base::{self, HEAP, Vector, append, copied, give, push, task_text, text, with_nul};
use crate::old::stamps::{class_in_stream, read_all};
use crate::old::storage::{open_storage, open_storage_as_told, write_all};
use crate::ptr::{self, GuestPtr, Monitor, addr_of};
use crate::source::{Disk, How, OPEN_EXISTING, Others};
use crate::variant::System;
use crate::{counted, parse};

/// `MKSYS_*`.
const GENERIC_COMPOSITE: u32 = 1;
const ANTI: u32 = 3;
/// How deep composites within composites may be in a stream; those ole32
/// makes are flat.
const MAX_DEPTH: u32 = 16;
const MSHCTX_INPROC: u32 = 3;
const MSHLFLAGS_TABLEWEAK: u32 = 2;

#[derive(Debug)]
enum Kind {
    File(Vector<u16>),
    Item {
        delimiter: Vector<u16>,
        name: Vector<u16>,
    },
    /// How many monikers to its left it removes.
    Anti(u32),
    Pointer(Option<Com>),
    Class {
        clsid: [u8; 16],
        params: Vector<u16>,
    },
    /// The components, none of them one of ole32's composites.
    Composite(Vector<Com>),
    /// Marshal data. Its registration outlives the moniker: a server gives
    /// the display name away and releases the moniker (Learn). A moniker
    /// that was made from the object still finds it when the object is
    /// disconnected (native run r2): it has the object, which is inferred.
    ObjRef(Vector<u8>, Option<Com>),
}
counted!(Kind);
type Data = Shared<Kind>;

/// A moniker: its data, which `Load` replaces.
#[derive(Debug)]
struct Moniker(Monitor<Data>);

impl Class for Moniker {
    type Heads = [Ptr; 2];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 2] {
        [MonikerVt::vtable(), RotDataVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        match *iid {
            IID_IMONIKER | IID_IPERSISTSTREAM | IID_IPERSIST => Some(0),
            // A pointer moniker names nothing another process could compare.
            IID_IROTDATA if !matches!(self.data().ok().as_ref().map(|d| &***d), Some(Kind::Pointer(_))) => Some(1),
            _ => None,
        }
    }
}

impl Moniker {
    fn data(&self) -> Result<Data, u32> {
        self.0.with(|d| d.clone()).ok_or(hr::E_UNEXPECTED)
    }
}

fn new(kind: Kind) -> Result<Com, u32> {
    Ok(object::create(Moniker(Monitor::new(object::create(kind)?)))?.into_interface(0))
}

fn empty<T>() -> Vector<T> {
    Vector::new_in(HEAP)
}

/// The data of `p` when it is one of ole32's monikers.
fn ours(p: u64) -> Option<Data> {
    if p == 0 || !base::is_ours(p, MonikerVt::vtable()) {
        return None;
    }
    object::at::<Moniker, 0>(nt_types::narrow(p)).data().ok()
}

pub fn file_path(p: u64) -> Option<Vector<u16>> {
    match &**ours(p)? {
        Kind::File(path) => copied(path).ok(),
        _ => None,
    }
}

pub fn file(path: &[u16]) -> Result<Com, u32> {
    new(Kind::File(copied(path)?))
}

pub fn class(clsid: [u8; 16], params: &[u16]) -> Result<Com, u32> {
    new(Kind::Class { clsid, params: copied(params)? })
}

/// The OBJREF moniker of marshal data that came as text.
pub fn objref(bytes: Vector<u8>) -> Result<Com, u32> {
    new(Kind::ObjRef(bytes, None))
}

fn anti(n: u32) -> Result<Com, u32> {
    new(Kind::Anti(n))
}

/// The `MKSYS_*` of a moniker, 0 for one of the program's.
fn system_kind(p: u64) -> u32 {
    let mut n = 0u32;
    if invoke!(p, IMonikerVtbl.is_system_moniker(addr_of(&mut n))) == Ok(hr::S_OK) { n } else { 0 }
}

/// The components of a moniker, itself if it is no composite.
fn parts(p: u64) -> Result<Vector<Com>, u32> {
    let mut v = empty();
    if let Some(d) = ours(p) {
        if let Kind::Composite(list) = &**d {
            list.iter().try_for_each(|c| push(&mut v, c.clone()))?;
            return Ok(v);
        }
    } else if system_kind(p) == GENERIC_COMPOSITE
        && let Ok(e) = received(|out| invoke!(p, IMonikerVtbl.enumerate(1u32, out)))
    {
        while let Some(c) = bind::next_moniker(&e)? {
            push(&mut v, c)?;
        }
        return Ok(v);
    }
    push(&mut v, Com::of(p).ok_or(hr::E_INVALIDARG)?)?;
    Ok(v)
}

/// The moniker of components that do not simplify any more.
fn joined(mut v: Vector<Com>) -> Result<Option<Com>, u32> {
    if v.len() < 2 { Ok(v.pop()) } else { new(Kind::Composite(v)).map(Some) }
}

/// Put `right` to the right of `left`, with all simplifications.
fn compose_parts(mut left: Vector<Com>, right: Vector<Com>) -> Result<Vector<Com>, u32> {
    for r in right {
        let mut rest = Some(r);
        while let Some(r) = rest.take() {
            let Some(l) = left.pop() else {
                push(&mut left, r)?;
                break;
            };
            let mut out: Ptr = 0;
            match invoke!(l.addr(), IMonikerVtbl.compose_with(&r, 1u32, addr_of(&mut out))) {
                // What they became may simplify with what is left of it.
                Ok(_) => rest = Com::from_raw(nt_types::wide(out)),
                Err(hr::MK_E_NEEDGENERIC) => {
                    push(&mut left, l)?;
                    push(&mut left, r)?;
                }
                Err(e) => return Err(e),
            }
        }
    }
    Ok(left)
}

/// `left` and `right` composed; either may be 0, and nothing may be left.
fn compose(left: u64, right: u64) -> Result<Option<Com>, u32> {
    match (left, right) {
        (l, 0) => Ok(Com::of(l)),
        (0, r) => Ok(Com::of(r)),
        (l, r) => joined(compose_parts(parts(l)?, parts(r)?)?),
    }
}

/// Give what may be nothing.
fn give_or_null(c: Option<Com>, out: u64) -> Answer {
    if let Some(c) = c {
        c.give(out);
    }
    OK
}

/// `S_OK` or `S_FALSE`.
fn yes(b: bool) -> Answer {
    Ok(u32::from(!b))
}

// ------------------------------------------------------------ in a stream

fn memory_stream(b: &[u8]) -> Result<Com, u32> {
    let s = received(|p| object::check(k::CreateStreamOnHGlobal(0, 1, p)))?;
    write_all(s.addr(), b)?;
    invoke!(s.addr(), IStreamVtbl.seek(Arg64(0), 0u32, 0u64))?;
    Ok(s)
}

/// `OleSaveToStream` for a moniker.
fn save_part(stream: u64, m: &Com) -> Result<(), u32> {
    let mut clsid = [0u8; 16];
    invoke!(m.addr(), IMonikerVtbl.get_class_id(addr_of(&mut clsid)))?;
    write_all(stream, &clsid)?;
    invoke!(m.addr(), IMonikerVtbl.save(stream, 0u32))?;
    Ok(())
}

impl Kind {
    fn clsid(&self) -> [u8; 16] {
        match self {
            Kind::File(_) => CLSID_FILEMONIKER,
            Kind::Item { .. } => CLSID_ITEMMONIKER,
            Kind::Anti(_) => CLSID_ANTIMONIKER,
            Kind::Pointer(_) => CLSID_POINTERMONIKER,
            Kind::Class { .. } => CLSID_CLASSMONIKER,
            Kind::Composite(_) => CLSID_COMPOSITEMONIKER,
            Kind::ObjRef(..) => CLSID_OBJREFMONIKER,
        }
    }

    /// What a new object of a class is before `Load`.
    fn blank(clsid: &[u8; 16]) -> Option<Kind> {
        Some(match *clsid {
            CLSID_FILEMONIKER => Kind::File(empty()),
            CLSID_ITEMMONIKER => Kind::Item { delimiter: empty(), name: empty() },
            CLSID_ANTIMONIKER => Kind::Anti(1),
            CLSID_POINTERMONIKER => Kind::Pointer(None),
            CLSID_CLASSMONIKER => Kind::Class { clsid: [0; 16], params: empty() },
            CLSID_COMPOSITEMONIKER => Kind::Composite(empty()),
            CLSID_OBJREFMONIKER => Kind::ObjRef(empty(), None),
            _ => return None,
        })
    }

    fn read(&self, stream: u64, depth: u32) -> Result<Kind, u32> {
        let from = &mut |b: &mut [u8]| read_all(stream, b);
        Ok(match self {
            Kind::File(_) => {
                let d = FileData::read(&HEAP, &System, from)?;
                let mut p = empty();
                (0..d.up).try_for_each(|_| append(&mut p, &UP))?;
                if d.path.is_empty() {
                    p.pop();
                }
                append(&mut p, &d.path)?;
                Kind::File(p)
            }
            Kind::Item { .. } => {
                let (delimiter, name) = wire::read_item(&HEAP, &System, from)?;
                Kind::Item { delimiter, name }
            }
            Kind::Anti(_) => Kind::Anti(wire::read_anti(from)?),
            Kind::Pointer(_) => return Err(hr::E_NOTIMPL),
            Kind::Class { .. } => {
                let (clsid, params) = wire::read_class(&HEAP, from)?;
                Kind::Class { clsid, params }
            }
            Kind::Composite(_) => {
                if depth >= MAX_DEPTH {
                    return Err(hr::STG_E_DOCFILECORRUPT);
                }
                let mut v = empty();
                for _ in 0..wire::read_count(from)? {
                    push(&mut v, component(stream, depth + 1)?)?;
                }
                Kind::Composite(v)
            }
            Kind::ObjRef(..) => Kind::ObjRef(wire::read_block(&HEAP, from)?, None),
        })
    }

    fn write(&self, stream: u64) -> Result<(), u32> {
        let b = match self {
            Kind::File(p) => {
                let (n, rest) = path::split_up(p);
                let up = u16::try_from(n).map_err(|_| hr::MK_E_SYNTAX)?;
                FileData { up, path: rest }.write(&HEAP, &System)?
            }
            Kind::Item { delimiter, name } => wire::write_item(&HEAP, &System, delimiter, name)?,
            Kind::Anti(n) => copied(&n.to_le_bytes())?,
            // An address means nothing where it is read again.
            Kind::Pointer(_) => return Err(hr::E_NOTIMPL),
            Kind::Class { clsid, params } => wire::write_class(&HEAP, clsid, params)?,
            Kind::Composite(v) => {
                write_all(stream, &(v.len() as u32).to_le_bytes())?;
                return v.iter().try_for_each(|c| save_part(stream, c));
            }
            Kind::ObjRef(d, _) => wire::write_block(&HEAP, d)?,
        };
        write_all(stream, &b).map(|_| ())
    }

    /// The number of bytes [`write`](Self::write) writes.
    fn size(&self) -> Result<u64, u32> {
        if let Kind::Composite(v) = self {
            let mut sum = 4u64;
            for c in v {
                let mut n = 0u64;
                invoke!(c.addr(), IMonikerVtbl.get_size_max(addr_of(&mut n)))?;
                sum = sum.saturating_add(16).saturating_add(n);
            }
            return Ok(sum);
        }
        let s = memory_stream(&[])?;
        self.write(s.addr())?;
        let mut n = 0u64;
        invoke!(s.addr(), IStreamVtbl.seek(Arg64(0), 1u32, addr_of(&mut n)))?;
        Ok(n)
    }
}

/// `..\`.
const UP: [u16; 3] = [0x2E, 0x2E, 0x5C];

/// The moniker whose data is next in the stream; `None` when `clsid` is no
/// class of ole32's.
pub fn load(clsid: &[u8; 16], stream: u64, depth: u32) -> Option<Result<Com, u32>> {
    Some(Kind::blank(clsid)?.read(stream, depth).and_then(new))
}

/// The moniker whose class and data are next in the stream.
pub fn component(stream: u64, depth: u32) -> Result<Com, u32> {
    let clsid = class_in_stream(stream)?;
    load(&clsid, stream, depth).unwrap_or_else(|| parse::load_object(&clsid, stream)?.query(&IID_IMONIKER))
}

/// A new object of one of the moniker classes.
pub fn instance(clsid: &[u8; 16]) -> Option<Result<Com, u32>> {
    Kind::blank(clsid).map(new)
}

// ------------------------------------------------------------ comparison

impl Kind {
    fn is_equal(&self, other: &Kind) -> bool {
        match (self, other) {
            (Kind::File(a), Kind::File(b)) => same_text(a, b),
            (Kind::Item { delimiter: d, name: n }, Kind::Item { delimiter: e, name: m }) => {
                same_text(d, e) && same_text(n, m)
            }
            (Kind::Anti(a), Kind::Anti(b)) => a == b,
            (Kind::Pointer(a), Kind::Pointer(b)) => match (a, b) {
                (Some(a), Some(b)) => same_object(a.addr(), b.addr()),
                (a, b) => a.is_none() && b.is_none(),
            },
            (Kind::Class { clsid: a, params: p }, Kind::Class { clsid: b, params: q }) => a == b && same_text(p, q),
            (Kind::Composite(a), Kind::Composite(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| is_equal(a.addr(), b.addr()))
            }
            (Kind::ObjRef(a, _), Kind::ObjRef(b, _)) => a == b,
            _ => false,
        }
    }

    /// Equal for equal monikers. The numbers of files, items, anti-monikers,
    /// classes and composites are Windows' (D1403, native run r1); those of
    /// the others are minwine's own (FNV-1a), as nothing shows them.
    fn hash(&self) -> Result<u32, u32> {
        let bytes = |b: &[u8]| b.iter().fold(0x811C_9DC5, |h: u32, &c| (h ^ u32::from(c)).wrapping_mul(0x0100_0193));
        Ok(match self {
            Kind::File(p) => hash_text(p),
            // Without the delimiter.
            Kind::Item { name, .. } => hash_text(name),
            Kind::Anti(n) => 0x8000_0000 | n,
            Kind::Pointer(None) => 0,
            Kind::Pointer(Some(c)) => {
                let a = c.query(&IID_IUNKNOWN)?.addr();
                (a >> 4) as u32
            }
            Kind::Class { clsid: [a, b, c, d, ..], params } => u32::from_le_bytes([*a, *b, *c, *d]) ^ hash_text(params),
            Kind::Composite(v) => {
                let mut h = 0u32;
                for c in v {
                    let mut n = 0u32;
                    invoke!(c.addr(), IMonikerVtbl.hash(addr_of(&mut n)))?;
                    h ^= n;
                }
                h
            }
            Kind::ObjRef(d, _) => bytes(d),
        })
    }

    /// `IROTData`'s bytes as Windows has them (D1403, native run r1): the
    /// class and the name in capitals with its NUL, a class or a count; of a
    /// composite its class and the bytes of its parts. Nothing says where an
    /// item's delimiter ends, so `!` `ab` and `!a` `b` have the same bytes.
    fn comparison(&self) -> Result<Vector<u8>, u32> {
        let mut v = copied(&self.clsid())?;
        let units = |v: &mut _, s: &[u16]| upper_text(s).try_for_each(|c| append(v, &c.to_le_bytes()));
        const NUL: [u8; 2] = [0; 2];
        match self {
            Kind::File(p) => {
                units(&mut v, p)?;
                append(&mut v, &NUL)?;
            }
            Kind::Item { delimiter, name } => {
                units(&mut v, delimiter)?;
                units(&mut v, name)?;
                append(&mut v, &NUL)?;
            }
            Kind::Class { clsid, params } => {
                append(&mut v, clsid)?;
                units(&mut v, params)?;
            }
            Kind::Anti(n) => append(&mut v, &n.to_le_bytes())?,
            Kind::Pointer(_) => return Err(hr::E_NOTIMPL),
            Kind::ObjRef(d, _) => append(&mut v, d)?,
            Kind::Composite(list) => {
                for c in list {
                    append(&mut v, &comparison_of(c)?)?;
                }
            }
        }
        Ok(v)
    }
}

/// The comparison data of a component; for a moniker without `IROTData` its
/// class and display name, as Learn says the table does.
fn comparison_of(m: &Com) -> Result<Vector<u8>, u32> {
    if let Some(d) = ours(m.addr()) {
        return d.comparison();
    }
    if let Ok(r) = m.query(&IID_IROTDATA) {
        let mut b = base::zeroed(2048)?;
        let mut n = 0u32;
        invoke!(r.addr(), IRotDataVtbl.get_comparison_data(b.as_mut_ptr() as u64, b.len() as u32, addr_of(&mut n)))?;
        b.truncate(n as usize);
        return Ok(b);
    }
    let mut clsid = [0u8; 16];
    invoke!(m.addr(), IMonikerVtbl.get_class_id(addr_of(&mut clsid)))?;
    let mut v = copied(&clsid)?;
    let name = display_name(&bind::new_context()?, m)?;
    upper_text(&name).try_for_each(|c| append(&mut v, &c.to_le_bytes()))?;
    Ok(v)
}

fn display_name(pbc: &Com, m: &Com) -> Result<Vector<u16>, u32> {
    let mut out: Ptr = 0;
    invoke!(m.addr(), IMonikerVtbl.get_display_name(pbc, 0u64, addr_of(&mut out)))?;
    let b = CoTaskBlock::from_raw(nt_types::wide(out)).ok_or(hr::E_UNEXPECTED)?;
    text(b.addr())
}

/// The components both begin with.
fn shared(a: &[Com], b: &[Com]) -> usize {
    a.iter().zip(b).take_while(|(a, b)| is_equal(a.addr(), b.addr())).count()
}

fn common_prefix(this: u64, other: u64, out: u64) -> Answer {
    let (a, b) = (parts(this)?, parts(other)?);
    let n = shared(&a, &b);
    let whole = |p: u64, code: u32| {
        Com::of(p).ok_or(hr::E_INVALIDARG)?.give(out);
        Ok(code)
    };
    if n > 0 {
        return match (n == a.len(), n == b.len()) {
            (true, true) => whole(this, hr::MK_S_US),
            (true, false) => whole(this, hr::MK_S_ME),
            (false, true) => whole(other, hr::MK_S_HIM),
            _ => {
                let mut v = empty();
                a[..n].iter().try_for_each(|c| push(&mut v, c.clone()))?;
                give_or_null(joined(v)?, out)
            }
        };
    }
    let first = |v: &[Com]| v.first().and_then(|c| file_path(c.addr()));
    let (Some(p), Some(q)) = (first(&a), first(&b)) else { return Err(hr::MK_E_NOPREFIX) };
    match path::common(&p, &q) {
        Common::None => Err(hr::MK_E_NOPREFIX),
        Common::Same | Common::First if a.len() == 1 => whole(this, hr::MK_S_ME),
        Common::Second if b.len() == 1 => whole(other, hr::MK_S_HIM),
        Common::Same | Common::First => give(file(&p), out),
        Common::Second => give(file(&q), out),
        Common::Part(n) => give(file(&p[..n]), out),
    }
}

fn relative_path(from: u64, to: u64, out: u64) -> Answer {
    let (a, b) = (parts(from)?, parts(to)?);
    let him = || {
        Com::of(to).ok_or(hr::E_INVALIDARG)?.give(out);
        Ok(hr::MK_S_HIM)
    };
    let mut n = shared(&a, &b);
    let mut middle = None;
    if n == 0 {
        let Some(p) = a.first().and_then(|c| file_path(c.addr())) else { return Err(hr::MK_E_NOTBINDABLE) };
        let other = b.first().and_then(|c| file_path(c.addr()));
        match other.map(|q| path::relative(&HEAP, &p, &q)).transpose()?.flatten() {
            Some(rel) => middle = Some(file(&rel)?),
            None => return him(),
        }
        n = 1;
    }
    let mut v = empty();
    for c in a[n..].iter().rev() {
        push(&mut v, received(|p| invoke!(c.addr(), IMonikerVtbl.inverse(p)))?)?;
    }
    let mut tail = empty();
    middle.map_or(Ok(()), |m| push(&mut tail, m))?;
    b[n..].iter().try_for_each(|c| push(&mut tail, c.clone()))?;
    give_or_null(joined(compose_parts(v, tail)?)?, out)
}

// ------------------------------------------------------------ binding

/// An object in one interface to the program.
fn give_as(o: &Com, iid: &[u8; 16], out: u64) -> Answer {
    give(o.query(iid), out)
}

fn is_running(pbc: u64, m: u64) -> Answer {
    let rot = bind::table_of(pbc)?;
    invoke!(rot.addr(), IRunningObjectTableVtbl.is_running(m))
}

/// The time the table has for `m`, given to the program.
fn running_time(pbc: u64, m: u64, out: u64) -> Result<bool, u32> {
    let rot = bind::table_of(pbc)?;
    Ok(invoke!(rot.addr(), IRunningObjectTableVtbl.get_time_of_last_change(m, out))? == hr::S_OK)
}

/// `BindToObject` of the moniker to the left, for an interface the one to
/// its right needs.
fn bind_left(pbc: u64, left: u64, iid: &[u8; 16]) -> Result<Com, u32> {
    let mut iid = *iid;
    received(|p| invoke!(left, IMonikerVtbl.bind_to_object(pbc, 0u64, addr_of(&mut iid), p)))
        .map_err(|e| if e == hr::E_NOINTERFACE { hr::MK_E_INTERMEDIATEINTERFACENOTSUPPORTED } else { e })
}

/// `BINDSPEED_*` for the time the context leaves.
fn speed(pbc: u64) -> Result<u32, u32> {
    let deadline = bind::options(pbc)?.deadline;
    Ok(match deadline.wrapping_sub(k::GetTickCount()) as i32 {
        _ if deadline == 0 => 1,
        ..=2500 => 3,
        _ => 2,
    })
}

/// The object of a file: running, or made now and loaded from it.
fn bind_file(pbc: u64, left: u64, this: u64, path: &[u16], iid: &[u8; 16], out: u64) -> Answer {
    if left == 0
        && let Some(o) = bind::running_object(pbc, this)?
    {
        return give_as(&o, iid, out);
    }
    let opts = bind::options(pbc)?;
    let o = if left == 0 {
        let clsid = parse::class_of_file(path)?;
        parse::create(&clsid, opts.class_context, &IID_IUNKNOWN)?
    } else {
        let factory = match bind_left(pbc, left, &IID_ICLASSFACTORY) {
            Err(hr::MK_E_INTERMEDIATEINTERFACENOTSUPPORTED) => {
                let a = bind_left(pbc, left, &IID_ICLASSACTIVATOR)?;
                activate(&a, &parse::class_of_file(path)?, &opts, &IID_ICLASSFACTORY)
            }
            r => r,
        }?;
        let mut unk = IID_IUNKNOWN;
        received(|p| invoke!(factory.addr(), IClassFactoryVtbl.create_instance(0u64, addr_of(&mut unk), p)))?
    };
    load_file(&o, path, opts.mode)?;
    if pbc != 0 {
        invoke!(pbc, IBindCtxVtbl.register_object_bound(&o))?;
    }
    give_as(&o, iid, out)
}

/// Load `o` from a file: by `IPersistFile`, or by `IPersistStorage` for an
/// object that has only that.
pub fn load_file(o: &Com, path: &[u16], mode: u32) -> Result<(), u32> {
    match o.query(&IID_IPERSISTFILE) {
        Ok(f) => {
            let path = with_nul(path)?;
            invoke!(f.addr(), IPersistFileVtbl.load(path.as_ptr() as u64, mode))?;
        }
        Err(hr::E_NOINTERFACE) => {
            let p = o.query(&IID_IPERSISTSTORAGE)?;
            let s = open_storage(path, mode)?;
            invoke!(p.addr(), IPersistStorageVtbl.load(&s))?;
        }
        Err(e) => return Err(e),
    }
    Ok(())
}

fn activate(a: &Com, clsid: &[u8; 16], opts: &nt_types::abi::BindOpts, iid: &[u8; 16]) -> Result<Com, u32> {
    let (mut c, mut i) = (*clsid, *iid);
    let (c, i) = (addr_of(&mut c), addr_of(&mut i));
    received(|p| invoke!(a.addr(), IClassActivatorVtbl.get_class_object(c, opts.class_context, opts.locale, i, p)))
}

/// The object an OBJREF names, while it lives.
fn unmarshal(d: &[u8], object: &Option<Com>) -> Result<Com, u32> {
    if let Some(o) = object {
        return Ok(o.clone());
    }
    let s = memory_stream(d)?;
    let mut unk = IID_IUNKNOWN;
    received(|p| object::check(k::CoUnmarshalInterface(s.addr(), addr_of(&mut unk), p))).map_err(|_| hr::E_UNEXPECTED)
}

impl Kind {
    fn bind(&self, this: u64, pbc: u64, left: u64, iid: &[u8; 16], out: u64) -> Answer {
        match self {
            Kind::File(p) => bind_file(pbc, left, this, p, iid, out),
            Kind::Item { name, .. } => {
                if left == 0 {
                    return Err(hr::E_INVALIDARG);
                }
                let c = bind_left(pbc, left, &IID_IOLEITEMCONTAINER)?;
                let (name, mut iid) = (with_nul(name)?, *iid);
                let (name, iid) = (name.as_ptr() as u64, addr_of(&mut iid));
                invoke!(c.addr(), IOleItemContainerVtbl.get_object(name, speed(pbc)?, pbc, iid, out))
            }
            Kind::Anti(_) => Err(hr::E_NOTIMPL),
            Kind::Pointer(c) => give_as(c.as_ref().ok_or(hr::E_UNEXPECTED)?, iid, out),
            Kind::Class { clsid, .. } => {
                let opts = bind::options(pbc)?;
                if left == 0 {
                    return give(parse::class_object(clsid, opts.class_context, iid), out);
                }
                give(activate(&bind_left(pbc, left, &IID_ICLASSACTIVATOR)?, clsid, &opts, iid), out)
            }
            Kind::Composite(_) => {
                if left == 0
                    && let Some(o) = bind::running_object(pbc, this)?
                {
                    return give_as(&o, iid, out);
                }
                let (rest, last) = split(this, left)?;
                let mut iid = *iid;
                invoke!(last.addr(), IMonikerVtbl.bind_to_object(pbc, addr(&rest), addr_of(&mut iid), out))
            }
            Kind::ObjRef(d, o) => {
                if left != 0 {
                    return Err(hr::E_INVALIDARG);
                }
                give_as(&unmarshal(d, o)?, iid, out)
            }
        }
    }

    fn bind_storage(&self, this: u64, pbc: u64, left: u64, iid: &[u8; 16], out: u64) -> Answer {
        match self {
            Kind::File(p) => match *iid {
                IID_ISTORAGE => give(open_storage_as_told(p, bind::options(pbc)?.mode), out),
                // Learn's "E_UNSPEC", which no header has.
                IID_ISTREAM | IID_ILOCKBYTES | IID_ISEQUENTIALSTREAM => Err(hr::E_FAIL),
                _ => Err(hr::E_NOINTERFACE),
            },
            Kind::Item { name, .. } => {
                if left == 0 {
                    return Err(hr::E_INVALIDARG);
                }
                let c = bind_left(pbc, left, &IID_IOLEITEMCONTAINER)?;
                let (name, mut iid) = (with_nul(name)?, *iid);
                let (name, iid) = (name.as_ptr() as u64, addr_of(&mut iid));
                invoke!(c.addr(), IOleItemContainerVtbl.get_object_storage(name, pbc, iid, out))
            }
            Kind::Composite(_) => {
                let (rest, last) = split(this, left)?;
                let mut iid = *iid;
                invoke!(last.addr(), IMonikerVtbl.bind_to_storage(pbc, addr(&rest), addr_of(&mut iid), out))
            }
            _ => self.bind(this, pbc, left, iid, out),
        }
    }

    fn is_running(&self, this: u64, pbc: u64, left: u64, newly: u64) -> Answer {
        let is_new = newly != 0 && is_equal(newly, this);
        match self {
            Kind::Anti(_) => is_running(pbc, this),
            Kind::Class { .. } => Err(hr::E_NOTIMPL),
            Kind::Pointer(_) => OK,
            Kind::ObjRef(d, o) => yes(unmarshal(d, o).is_ok()),
            Kind::File(_) => {
                if is_new {
                    OK
                } else {
                    is_running(pbc, this)
                }
            }
            Kind::Item { .. } if left == 0 => {
                if is_new {
                    OK
                } else {
                    is_running(pbc, this)
                }
            }
            Kind::Item { name, .. } => {
                let c = bind_left(pbc, left, &IID_IOLEITEMCONTAINER)?;
                let name = with_nul(name)?;
                invoke!(c.addr(), IOleItemContainerVtbl.is_running(name.as_ptr() as u64))
            }
            Kind::Composite(_) if left != 0 => match compose(left, this)? {
                Some(all) => invoke!(all.addr(), IMonikerVtbl.is_running(pbc, 0u64, newly)),
                None => FALSE,
            },
            Kind::Composite(_) => {
                if is_new || is_running(pbc, this)? == hr::S_OK {
                    return OK;
                }
                let (rest, last) = split(this, 0)?;
                invoke!(last.addr(), IMonikerVtbl.is_running(pbc, addr(&rest), newly))
            }
        }
    }

    fn time(&self, this: u64, pbc: u64, left: u64, out: u64) -> Answer {
        match self {
            Kind::Anti(_) | Kind::Pointer(_) | Kind::ObjRef(..) => Err(hr::E_NOTIMPL),
            Kind::Class { .. } => Err(hr::MK_E_UNAVAILABLE),
            Kind::File(p) => {
                if !running_time(pbc, this, out)? {
                    const READ_ATTRIBUTES: u32 = 0x80;
                    let how = How {
                        others: Others::Any,
                        access: READ_ATTRIBUTES,
                        share: 7,
                        disposition: OPEN_EXISTING,
                        delete: false,
                        unbuffered: false,
                    };
                    let f = Disk::open(p, how).map_err(|_| hr::MK_E_NOOBJECT)?;
                    bind::write_time(out, f.times()[2]);
                }
                OK
            }
            Kind::Item { .. } => {
                if left == 0 {
                    return Err(hr::MK_E_NOTBINDABLE);
                }
                let all = compose(left, this)?.ok_or(hr::MK_E_NOTBINDABLE)?;
                if running_time(pbc, all.addr(), out)? {
                    return OK;
                }
                invoke!(left, IMonikerVtbl.get_time_of_last_change(pbc, 0u64, out))
            }
            Kind::Composite(_) => {
                let all = compose(left, this)?.ok_or(hr::MK_E_NOTBINDABLE)?;
                if running_time(pbc, all.addr(), out)? {
                    return OK;
                }
                let (rest, last) = split(all.addr(), 0)?;
                invoke!(last.addr(), IMonikerVtbl.get_time_of_last_change(pbc, addr(&rest), out))
            }
        }
    }

    fn display(&self, pbc: u64) -> Result<Vector<u16>, u32> {
        Ok(match self {
            Kind::File(p) => copied(p)?,
            Kind::Item { delimiter, name } => {
                let mut v = copied(delimiter)?;
                append(&mut v, name)?;
                v
            }
            Kind::Anti(n) => {
                let mut v = empty();
                (0..*n).try_for_each(|_| append(&mut v, &[0x5C, 0x2E, 0x2E]))?;
                v
            }
            Kind::Pointer(_) => return Err(hr::E_NOTIMPL),
            Kind::Class { clsid, params } => wire::class_name(&HEAP, clsid, params)?,
            Kind::Composite(list) => {
                let context = Com::of(pbc).map_or_else(bind::new_context, Ok)?;
                let mut v = empty();
                for c in list {
                    append(&mut v, &display_name(&context, c)?)?;
                }
                v
            }
            Kind::ObjRef(d, _) => wire::objref_name(&HEAP, d)?,
        })
    }

    fn parse(&self, this: u64, pbc: u64, left: u64, name: u64, eaten: u64, out: u64) -> Answer {
        let whole = |iid: &[u8; 16]| {
            let mut iid = *iid;
            received(|p| invoke!(this, IMonikerVtbl.bind_to_object(pbc, 0u64, addr_of(&mut iid), p)))
        };
        let parser = match self {
            Kind::Anti(_) => return Err(hr::E_NOTIMPL),
            Kind::Pointer(c) => query(c.as_ref().ok_or(hr::E_UNEXPECTED)?.addr(), &IID_IPARSEDISPLAYNAME)?,
            Kind::Composite(_) => {
                let (rest, last) = split(this, left)?;
                return invoke!(last.addr(), IMonikerVtbl.parse_display_name(pbc, addr(&rest), name, eaten, out));
            }
            Kind::Item { name, .. } => {
                if left == 0 {
                    return Err(hr::MK_E_SYNTAX);
                }
                let c = bind_left(pbc, left, &IID_IOLEITEMCONTAINER)?;
                let (name, mut iid) = (with_nul(name)?, IID_IPARSEDISPLAYNAME);
                let (name, iid, speed) = (name.as_ptr() as u64, addr_of(&mut iid), speed(pbc)?);
                received(|p| invoke!(c.addr(), IOleItemContainerVtbl.get_object(name, speed, pbc, iid, p)))?
            }
            _ if left != 0 => return Err(hr::MK_E_SYNTAX),
            Kind::File(p) => {
                let class = parse::class_of_file(p)
                    .and_then(|c| parse::class_object(&c, bind::options(pbc)?.class_context, &IID_IPARSEDISPLAYNAME));
                class.or_else(|_| whole(&IID_IPARSEDISPLAYNAME))?
            }
            Kind::Class { .. } | Kind::ObjRef(..) => whole(&IID_IPARSEDISPLAYNAME)?,
        };
        invoke!(parser.addr(), IParseDisplayNameVtbl.parse_display_name(pbc, name, eaten, out))
    }

    /// `ComposeWith` without a generic composite; `MK_E_NEEDGENERIC` when
    /// that is what it takes.
    fn compose_with(&self, right: u64) -> Result<Option<Com>, u32> {
        if matches!(self, Kind::Anti(_) | Kind::Composite(_)) {
            return Err(hr::MK_E_NEEDGENERIC);
        }
        let all = parts(right)?;
        let first = all.first().ok_or(hr::MK_E_NEEDGENERIC)?.addr();
        let count = match ours(first).as_ref().map(|d| &***d) {
            Some(Kind::Anti(n)) => *n,
            Some(_) => 0,
            None => u32::from(system_kind(first) == ANTI),
        };
        if count == 0 {
            return match (self, all.len(), file_path(first)) {
                (Kind::File(l), 1, Some(r)) => match path::compose(&HEAP, l, &r)? {
                    p if p.is_empty() => Ok(None),
                    p => new(Kind::File(p)).map(Some),
                },
                _ => Err(hr::MK_E_NEEDGENERIC),
            };
        }
        let mut v = empty();
        if count > 1 {
            push(&mut v, anti(count - 1)?)?;
        }
        all.into_iter().skip(1).try_for_each(|c| push(&mut v, c))?;
        joined(v)
    }
}

fn addr(c: &Option<Com>) -> u64 {
    c.as_ref().map_or(0, Com::addr)
}

/// A composite, with `left` before it, as all but its last component and
/// that one.
fn split(this: u64, left: u64) -> Result<(Option<Com>, Com), u32> {
    let all = compose(left, this)?.ok_or(hr::MK_E_NOTBINDABLE)?;
    let mut v = parts(all.addr())?;
    let last = v.pop().ok_or(hr::E_UNEXPECTED)?;
    // One component alone would call itself.
    if v.is_empty() && ours(last.addr()).is_some_and(|d| matches!(&**d, Kind::Composite(_))) {
        return Err(hr::E_UNEXPECTED);
    }
    Ok((joined(v)?, last))
}

/// A NULL out-parameter is `E_INVALIDARG`; it is NULL until there is
/// something to give.
fn out_ptr(p: u64) -> Result<(), u32> {
    if p == 0 {
        return Err(hr::E_INVALIDARG);
    }
    ptr::write_ptr(p, 0);
    Ok(())
}

interface! {
    MonikerVt: IMonikerVtbl for Moniker[0] {
        fn get_class_id(s, clsid: P) {
            if clsid == 0 {
                return Err(hr::E_INVALIDARG);
            }
            write_guid(clsid, &s.data()?.clsid());
            OK
        }
        fn is_dirty(s) {
            // A moniker does not change.
            FALSE
        }
        fn load(s, stream: P) {
            if stream == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let new = object::create(s.data()?.read(stream, 0)?)?;
            let old = s.0.with(|d| core::mem::replace(d, new));
            drop(old);
            OK
        }
        fn save(s, stream: P, _clear: u32) {
            if stream == 0 {
                return Err(hr::E_INVALIDARG);
            }
            s.data()?.write(stream)?;
            OK
        }
        fn get_size_max(s, size: P) {
            if size == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let n = s.data()?.size()?;
            GuestPtr::<[u8; 8]>::new(size).write(n.to_le_bytes());
            OK
        }
        fn bind_to_object(s, pbc: P, left: P, iid: P, out: P) {
            out_ptr(out)?;
            if iid == 0 {
                return Err(hr::E_INVALIDARG);
            }
            s.data()?.bind(s.head(0), pbc, left, &read_guid(iid), out)
        }
        fn bind_to_storage(s, pbc: P, left: P, iid: P, out: P) {
            out_ptr(out)?;
            if iid == 0 {
                return Err(hr::E_INVALIDARG);
            }
            s.data()?.bind_storage(s.head(0), pbc, left, &read_guid(iid), out)
        }
        fn reduce(s, pbc: P, how: u32, _left: P, out: P) {
            out_ptr(out)?;
            let d = s.data()?;
            let mut changed = false;
            let mut all = empty();
            if let Kind::Composite(list) = &**d {
                for (i, c) in list.iter().enumerate() {
                    // What is to the left of the component, in and out. The
                    // same moniker may be there more than once.
                    let mut copy = empty();
                    list[..i].iter().try_for_each(|o| push(&mut copy, o.clone()))?;
                    let mut left: Ptr = joined(copy)?.map_or(0, |c| nt_types::narrow(c.into_raw()));
                    let mut new: Ptr = 0;
                    let r = invoke!(c.addr(), IMonikerVtbl.reduce(pbc, how, addr_of(&mut left), addr_of(&mut new)));
                    drop(Com::from_raw(nt_types::wide(left)));
                    let new = Com::from_raw(nt_types::wide(new));
                    changed |= r? != hr::MK_S_REDUCED_TO_SELF;
                    if let Some(new) = new {
                        push(&mut all, new)?;
                    }
                }
            }
            if changed {
                return give_or_null(joined(compose_parts(empty(), all)?)?, out);
            }
            s.interface(0).give(out);
            Ok(hr::MK_S_REDUCED_TO_SELF)
        }
        fn compose_with(s, right: P, only: u32, out: P) {
            out_ptr(out)?;
            if right == 0 {
                return Err(hr::E_INVALIDARG);
            }
            match s.data()?.compose_with(right) {
                Err(hr::MK_E_NEEDGENERIC) if only == 0 => give_or_null(compose(s.head(0), right)?, out),
                r => give_or_null(r?, out),
            }
        }
        fn enumerate(s, forward: u32, out: P) {
            out_ptr(out)?;
            match &**s.data()? {
                Kind::Pointer(_) => Err(hr::E_NOTIMPL),
                Kind::Composite(list) => {
                    let mut v = empty();
                    list.iter().try_for_each(|c| push(&mut v, OneMoniker(c.clone())))?;
                    if forward == 0 {
                        v.reverse();
                    }
                    give(base::enumerate(v), out)
                }
                _ => OK,
            }
        }
        fn is_equal(s, other: P) {
            if other == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let mine = s.data()?;
            yes(ours(other).is_some_and(|o| mine.is_equal(&o)))
        }
        fn hash(s, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            ptr::write_u32(out, s.data()?.hash()?);
            OK
        }
        fn is_running(s, pbc: P, left: P, newly: P) {
            s.data()?.is_running(s.head(0), pbc, left, newly)
        }
        fn get_time_of_last_change(s, pbc: P, left: P, time: P) {
            if time == 0 {
                return Err(hr::E_INVALIDARG);
            }
            s.data()?.time(s.head(0), pbc, left, time)
        }
        fn inverse(s, out: P) {
            out_ptr(out)?;
            match &**s.data()? {
                Kind::Anti(_) => Err(hr::MK_E_NOINVERSE),
                Kind::Composite(list) => {
                    let mut v = empty();
                    for c in list.iter().rev() {
                        push(&mut v, received(|p| invoke!(c.addr(), IMonikerVtbl.inverse(p)))?)?;
                    }
                    give_or_null(joined(v)?, out)
                }
                _ => give(anti(1), out),
            }
        }
        fn common_prefix_with(s, other: P, out: P) {
            out_ptr(out)?;
            if other == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let mine = s.data()?;
            let equal = ours(other).is_some_and(|o| mine.is_equal(&o));
            match &**mine {
                Kind::ObjRef(..) if equal => Ok(hr::MK_S_US),
                Kind::Pointer(_) if !equal => Err(hr::MK_E_NOPREFIX),
                _ => common_prefix(s.head(0), other, out),
            }
        }
        fn relative_path_to(s, other: P, out: P) {
            out_ptr(out)?;
            if other == 0 {
                return Err(hr::E_INVALIDARG);
            }
            match &**s.data()? {
                Kind::Anti(_) => {
                    Com::of(other).ok_or(hr::E_INVALIDARG)?.give(out);
                    Ok(hr::MK_S_HIM)
                }
                Kind::Item { .. } => Err(hr::MK_E_NOTBINDABLE),
                Kind::ObjRef(..) | Kind::Pointer(_) => Err(hr::E_NOTIMPL),
                _ => relative_path(s.head(0), other, out),
            }
        }
        fn get_display_name(s, pbc: P, _left: P, out: P) {
            out_ptr(out)?;
            ptr::write_ptr(out, task_text(&s.data()?.display(pbc)?)?);
            OK
        }
        fn parse_display_name(s, pbc: P, left: P, name: P, eaten: P, out: P) {
            out_ptr(out)?;
            if name == 0 || eaten == 0 {
                return Err(hr::E_INVALIDARG);
            }
            ptr::write_u32(eaten, 0);
            s.data()?.parse(s.head(0), pbc, left, name, eaten, out)
        }
        fn is_system_moniker(s, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            ptr::write_u32(out, match &**s.data()? {
                Kind::Composite(_) => GENERIC_COMPOSITE,
                Kind::File(_) => 2,
                Kind::Anti(_) => ANTI,
                Kind::Item { .. } => 4,
                Kind::Pointer(_) => 5,
                Kind::Class { .. } => 7,
                Kind::ObjRef(..) => 8,
            });
            OK
        }
    }
}

interface! {
    RotDataVt: IRotDataVtbl for Moniker[1] {
        fn get_comparison_data(s, out: P, room: u32, size: P) {
            if out == 0 || size == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let v = s.data()?.comparison()?;
            ptr::write_u32(size, v.len() as u32);
            if v.len() > room as usize {
                return Err(hr::E_OUTOFMEMORY);
            }
            ptr::copy(out, v.as_ptr() as u64, v.len() as u64);
            OK
        }
    }
}

// ------------------------------------------------------------ the exports

/// Run `f` for an export whose last argument is an out-parameter.
fn made(out: Ptr, f: impl FnOnce() -> Result<Com, u32>) -> u32 {
    let out = nt_types::wide(out);
    object::code(out_ptr(out).and_then(|()| give(f(), out)))
}

fn arg_text(p: Ptr) -> Result<Vector<u16>, u32> {
    if p == 0 { Err(hr::E_INVALIDARG) } else { text(nt_types::wide(p)) }
}

/// `HRESULT CreateFileMoniker(LPCOLESTR lpszPathName, LPMONIKER *ppmk)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileMoniker(path: Ptr, out: Ptr) -> u32 {
    // The one text whose absence is a syntax error (native run r1).
    made(out, || if path == 0 { Err(hr::MK_E_SYNTAX) } else { file(&arg_text(path)?) })
}

/// `HRESULT CreateItemMoniker(LPCOLESTR lpszDelim, LPCOLESTR lpszItem,
/// LPMONIKER *ppmk)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateItemMoniker(delimiter: Ptr, name: Ptr, out: Ptr) -> u32 {
    made(out, || {
        let delimiter = if delimiter == 0 { empty() } else { arg_text(delimiter)? };
        new(Kind::Item { delimiter, name: arg_text(name)? })
    })
}

/// `HRESULT CreateAntiMoniker(LPMONIKER *ppmk)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateAntiMoniker(out: Ptr) -> u32 {
    made(out, || anti(1))
}

/// `HRESULT CreatePointerMoniker(LPUNKNOWN punk, LPMONIKER *ppmk)`
#[unsafe(no_mangle)]
pub extern "system" fn CreatePointerMoniker(unk: Ptr, out: Ptr) -> u32 {
    made(out, || new(Kind::Pointer(Com::of(nt_types::wide(unk)))))
}

/// `HRESULT CreateClassMoniker(REFCLSID rclsid, LPMONIKER *ppmk)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateClassMoniker(clsid: Ptr, out: Ptr) -> u32 {
    made(out, || {
        if clsid == 0 {
            return Err(hr::E_INVALIDARG);
        }
        class(read_guid(nt_types::wide(clsid)), &[])
    })
}

/// `HRESULT CreateObjrefMoniker(LPUNKNOWN punk, LPMONIKER *ppmk)`: by its
/// display name the object is found until it is disconnected.
#[unsafe(no_mangle)]
pub extern "system" fn CreateObjrefMoniker(unk: Ptr, out: Ptr) -> u32 {
    made(out, || {
        if unk == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let s = memory_stream(&[])?;
        let mut iid = IID_IUNKNOWN;
        object::check(k::CoMarshalInterface(
            s.addr(),
            addr_of(&mut iid),
            nt_types::wide(unk),
            MSHCTX_INPROC,
            0,
            MSHLFLAGS_TABLEWEAK,
        ))?;
        invoke!(s.addr(), IStreamVtbl.seek(Arg64(0), 0u32, 0u64))?;
        let bytes = crate::old::stamps::read_rest(s.addr())?;
        new(Kind::ObjRef(bytes, Com::of(nt_types::wide(unk))))
    })
}

/// `HRESULT CreateGenericComposite(LPMONIKER pmkFirst, LPMONIKER pmkRest,
/// LPMONIKER *ppmkComposite)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateGenericComposite(first: Ptr, rest: Ptr, out: Ptr) -> u32 {
    let (first, rest, out) = (nt_types::wide(first), nt_types::wide(rest), nt_types::wide(out));
    object::code(out_ptr(out).and_then(|()| give_or_null(compose(first, rest)?, out)))
}

/// Whether both have one component only. The two functions are what a
/// moniker calls for composites, and look into no path: two file monikers
/// that are not equal have no prefix, and only the whole second one leads to
/// it (native run r2).
fn are_single(a: u64, b: u64) -> Result<bool, u32> {
    Ok(parts(a)?.len() == 1 && parts(b)?.len() == 1)
}

/// `HRESULT MonikerCommonPrefixWith(LPMONIKER pmkThis, LPMONIKER pmkOther,
/// LPMONIKER *ppmkCommon)`
#[unsafe(no_mangle)]
pub extern "system" fn MonikerCommonPrefixWith(this: Ptr, other: Ptr, out: Ptr) -> u32 {
    let (this, other, out) = (nt_types::wide(this), nt_types::wide(other), nt_types::wide(out));
    let run = || {
        out_ptr(out)?;
        if this == 0 || other == 0 {
            return Err(hr::E_INVALIDARG);
        }
        if are_single(this, other)? && shared(&parts(this)?, &parts(other)?) == 0 {
            return Err(hr::MK_E_NOPREFIX);
        }
        common_prefix(this, other, out)
    };
    object::code(run())
}

/// `HRESULT MonikerRelativePathTo(LPMONIKER pmkSrc, LPMONIKER pmkDest,
/// LPMONIKER *ppmkRelPath, BOOL dwReserved)`
#[unsafe(no_mangle)]
pub extern "system" fn MonikerRelativePathTo(from: Ptr, to: Ptr, out: Ptr, reserved: u32) -> u32 {
    let (from, to, out) = (nt_types::wide(from), nt_types::wide(to), nt_types::wide(out));
    let run = || {
        out_ptr(out)?;
        if from == 0 || to == 0 || reserved == 0 {
            return Err(hr::E_INVALIDARG);
        }
        if are_single(from, to)? && shared(&parts(from)?, &parts(to)?) == 0 {
            Com::of(to).ok_or(hr::E_INVALIDARG)?.give(out);
            return Ok(hr::MK_S_HIM);
        }
        relative_path(from, to, out)
    };
    object::code(run())
}
