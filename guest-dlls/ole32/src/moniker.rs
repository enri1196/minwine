//! The system's monikers (D1319, D1483): file, item, anti, pointer, class,
//! OBJREF and generic composite monikers, and what makes and compares them.
//! Each method answers for each class as Learn's page of the `IMoniker` method
//! says.

use core::mem;

use com::guid::{
    CLSID_ANTIMONIKER, CLSID_CLASSMONIKER, CLSID_COMPOSITEMONIKER, CLSID_FILEMONIKER, CLSID_ITEMMONIKER,
    CLSID_OBJREFMONIKER, CLSID_POINTERMONIKER,
};
use com::hr;
use guest_common::com::{
    Com, Guid, IBindCtx, IClassActivator, IClassFactory, IEnumMoniker, ILockBytes, IMoniker, IOleItemContainer,
    IParseDisplayName, IPersist, IPersistFile, IPersistStorage, IPersistStream, IROTData, ISequentialStream, IStorage,
    IStream, IUnknown, Identified, received, stream_seek,
};
use guest_common::object::{Answer, Class, FALSE, Implements, OK, Shared, Table, check, code, create};
use guest_common::{class, implement};
use nt_types::Ptr;
use nt_types::abi::{BindOpts, FileTime};
use ole_core::moniker::{self as wire, FileData};
use ole_core::path::{self, Common, hash_text, same_text, upper_text};

use crate::base::{
    self, HEAP, Vector, Wide, append, cleared, copied, file_time, give, handed, place, push, taken, task_text, text,
    touch_object, touch_text, wanted, wanted_as,
};
use crate::bind::{self, OneMoniker, is_equal};
use crate::handle::HGlobal;
use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::parse;
use crate::ptr::{GuestPtr, GuestSlice, start_of_mut};
use crate::source::{Disk, How, OPEN_EXISTING, Others};
use crate::stamps::{class_in_stream, go_to, read_all, read_rest};
use crate::storage::{open_storage, open_storage_as_told, write_all};
use crate::variant::System;

/// `MKSYS_*`.
const GENERIC_COMPOSITE: u32 = 1;
const FILE: u32 = 2;
const ANTI: u32 = 3;
const ITEM: u32 = 4;
const POINTER: u32 = 5;
const CLASS: u32 = 7;
const OBJREF: u32 = 8;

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
    Pointer(Option<Com<IUnknown>>),
    Class {
        clsid: Guid,
        params: Vector<u16>,
    },
    /// The components, none of them one of ole32's composites.
    Composite(Vector<Com<IMoniker>>),
    /// Marshal data. Its registration outlives the moniker: a server gives
    /// the display name away and releases the moniker (Learn). A moniker
    /// that was made from the object still finds it when the object is
    /// disconnected (native run r2): it has the object, which is inferred.
    ObjRef(Vector<u8>, Option<Com<IUnknown>>),
}

class! { Kind in ProcessHeap { IUnknown } }

type Data = Shared<Kind>;

/// A moniker: its data, which `Load` replaces.
#[derive(Debug)]
struct Moniker(RwLock<Data>);

/// Its interfaces depend on its kind, so that `class!` cannot list them.
impl Class for Moniker {
    type Heads = [Ptr; 2];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 2] {
        [<Moniker as Table<IMoniker>>::vtable(), <Moniker as Table<IROTData>>::vtable()]
    }
    fn find(&self, iid: &Guid) -> Option<usize> {
        if IMoniker::is(iid) {
            return Some(<Moniker as Implements<IMoniker>>::PLACE);
        }
        // A pointer moniker names nothing another process could compare.
        let comparable = || !matches!(**self.data(), Kind::Pointer(_));
        (IROTData::is(iid) && comparable()).then_some(<Moniker as Implements<IROTData>>::PLACE)
    }
}

impl Implements<IMoniker> for Moniker {
    const PLACE: usize = 0;
}
impl Implements<IROTData> for Moniker {
    const PLACE: usize = 1;
}

impl Moniker {
    fn data(&self) -> Data {
        let data = self.0.read();
        data.clone()
    }
}

fn new(kind: Kind) -> Result<Com<IMoniker>, u32> {
    create(Moniker(RwLock::new(create(kind)?))).map(Shared::into_com)
}

fn empty<T>() -> Vector<T> {
    Vector::new_in(HEAP)
}

/// The data of `p` when it is one of ole32's monikers.
fn ours(p: GuestPtr<IMoniker>) -> Option<Data> {
    Shared::<Moniker>::of_ptr(p).map(|m| m.data())
}

pub fn file_path(p: GuestPtr<IMoniker>) -> Option<Vector<u16>> {
    match &**ours(p)? {
        Kind::File(path) => copied(path).ok(),
        _ => None,
    }
}

pub fn file(path: &[u16]) -> Result<Com<IMoniker>, u32> {
    new(Kind::File(copied(path)?))
}

pub fn class(clsid: Guid, params: &[u16]) -> Result<Com<IMoniker>, u32> {
    new(Kind::Class { clsid, params: copied(params)? })
}

/// The OBJREF moniker of marshal data that came as text.
pub fn objref(bytes: Vector<u8>) -> Result<Com<IMoniker>, u32> {
    new(Kind::ObjRef(bytes, None))
}

fn anti(n: u32) -> Result<Com<IMoniker>, u32> {
    new(Kind::Anti(n))
}

/// The `MKSYS_*` of a moniker, 0 for one of the program's.
fn system_kind(p: GuestPtr<IMoniker>) -> u32 {
    let mut n = 0u32;
    if p.is_system_moniker(GuestPtr::of(&mut n)) == hr::S_OK { n } else { 0 }
}

/// The components of a moniker, itself if it is no composite.
fn parts(p: GuestPtr<IMoniker>) -> Result<Vector<Com<IMoniker>>, u32> {
    let mut v = empty();
    if let Some(d) = ours(p) {
        if let Kind::Composite(list) = &**d {
            list.iter().try_for_each(|c| push(&mut v, c.clone()))?;
            return Ok(v);
        }
    } else if system_kind(p) == GENERIC_COMPOSITE
        && let Ok(list) = received(|out| p.enumerate(1, out))
    {
        while let Some(c) = bind::next_moniker(&list)? {
            push(&mut v, c)?;
        }
        return Ok(v);
    }
    push(&mut v, Com::of(p).ok_or(hr::E_INVALIDARG)?)?;
    Ok(v)
}

/// The moniker of components that do not simplify any more.
fn joined(mut v: Vector<Com<IMoniker>>) -> Result<Option<Com<IMoniker>>, u32> {
    if v.len() < 2 { Ok(v.pop()) } else { new(Kind::Composite(v)).map(Some) }
}

/// Put `right` to the right of `left`, with all simplifications.
fn compose_parts(mut left: Vector<Com<IMoniker>>, right: Vector<Com<IMoniker>>) -> Result<Vector<Com<IMoniker>>, u32> {
    for r in right {
        let mut rest = Some(r);
        while let Some(r) = rest.take() {
            let Some(l) = left.pop() else {
                push(&mut left, r)?;
                break;
            };
            let mut out = GuestPtr::null();
            match check(l.ptr().compose_with(r.ptr(), 1, GuestPtr::of(&mut out))) {
                // What they became may simplify with what is left of it.
                Ok(_) => rest = Com::from_raw(out),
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

/// `left` and `right` composed; either may be NULL, and nothing may be left.
fn compose(left: GuestPtr<IMoniker>, right: GuestPtr<IMoniker>) -> Result<Option<Com<IMoniker>>, u32> {
    if right.is_null() {
        Ok(Com::of(left))
    } else if left.is_null() {
        Ok(Com::of(right))
    } else {
        joined(compose_parts(parts(left)?, parts(right)?)?)
    }
}

/// Where the program wants a moniker.
type Out = GuestPtr<GuestPtr<IMoniker>>;

/// Give what may be nothing.
fn give_or_null(c: Option<Com<IMoniker>>, out: Out) -> Answer {
    if let Some(c) = c {
        c.give(out);
    }
    OK
}

/// Give the program its own `p` again, and answer `code`.
fn give_again(p: GuestPtr<IMoniker>, out: Out, code: u32) -> Answer {
    Com::of(p).ok_or(hr::E_INVALIDARG)?.give(out);
    Ok(code)
}

/// `S_OK` or `S_FALSE`.
fn yes(b: bool) -> Answer {
    if b { OK } else { FALSE }
}

// ------------------------------------------------------------ in a stream

pub fn memory_stream(b: &[u8]) -> Result<Com<IStream>, u32> {
    let s = received(|out| k::CreateStreamOnHGlobal(HGlobal::NULL, 1, out))?;
    write_all(s.ptr().base(), b)?;
    go_to(s.ptr(), 0)?;
    Ok(s)
}

/// `GetClassID` of any moniker.
fn class_id(m: GuestPtr<IMoniker>) -> Result<Guid, u32> {
    let mut clsid = Guid::default();
    check(m.base().base().get_class_id(GuestPtr::of(&mut clsid)))?;
    Ok(clsid)
}

/// `OleSaveToStream` for a moniker.
fn save_part(stream: GuestPtr<IStream>, m: &Com<IMoniker>) -> Result<(), u32> {
    write_all(stream.base(), &class_id(m.ptr())?)?;
    check(m.ptr().base().save(stream, 0)).map(|_| ())
}

impl Kind {
    fn clsid(&self) -> Guid {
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

    /// Its `MKSYS_*`.
    fn number(&self) -> u32 {
        match self {
            Kind::Composite(_) => GENERIC_COMPOSITE,
            Kind::File(_) => FILE,
            Kind::Anti(_) => ANTI,
            Kind::Item { .. } => ITEM,
            Kind::Pointer(_) => POINTER,
            Kind::Class { .. } => CLASS,
            Kind::ObjRef(..) => OBJREF,
        }
    }

    /// What a new object of a class is before `Load`.
    fn blank(clsid: &Guid) -> Option<Kind> {
        Some(match *clsid {
            CLSID_FILEMONIKER => Kind::File(empty()),
            CLSID_ITEMMONIKER => Kind::Item { delimiter: empty(), name: empty() },
            CLSID_ANTIMONIKER => Kind::Anti(1),
            CLSID_POINTERMONIKER => Kind::Pointer(None),
            CLSID_CLASSMONIKER => Kind::Class { clsid: Guid::default(), params: empty() },
            CLSID_COMPOSITEMONIKER => Kind::Composite(empty()),
            CLSID_OBJREFMONIKER => Kind::ObjRef(empty(), None),
            _ => return None,
        })
    }

    fn read(&self, stream: GuestPtr<IStream>, depth: u32) -> Result<Kind, u32> {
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

    fn write(&self, stream: GuestPtr<IStream>) -> Result<(), u32> {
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
                write_all(stream.base(), &(v.len() as u32).to_le_bytes())?;
                return v.iter().try_for_each(|c| save_part(stream, c));
            }
            Kind::ObjRef(d, _) => wire::write_block(&HEAP, d)?,
        };
        write_all(stream.base(), &b).map(|_| ())
    }

    /// The number of bytes [`write`](Self::write) writes.
    fn size(&self) -> Result<u64, u32> {
        if let Kind::Composite(v) = self {
            let mut sum = 4u64;
            for c in v {
                let mut n = 0u64;
                check(c.ptr().base().get_size_max(GuestPtr::of(&mut n)))?;
                sum = sum.saturating_add(16).saturating_add(n);
            }
            return Ok(sum);
        }
        let s = memory_stream(&[])?;
        self.write(s.ptr())?;
        let mut n = 0u64;
        check(s.ptr().seek(0, stream_seek::CUR, GuestPtr::of(&mut n)))?;
        Ok(n)
    }
}

/// `..\`.
const UP: [u16; 3] = [0x2E, 0x2E, 0x5C];

/// The moniker whose data is next in the stream; `None` when `clsid` is no
/// class of ole32's.
pub fn load(clsid: &Guid, stream: GuestPtr<IStream>, depth: u32) -> Option<Result<Com<IMoniker>, u32>> {
    Some(Kind::blank(clsid)?.read(stream, depth).and_then(new))
}

/// The moniker whose class and data are next in the stream.
pub fn component(stream: GuestPtr<IStream>, depth: u32) -> Result<Com<IMoniker>, u32> {
    let clsid = class_in_stream(stream)?;
    load(&clsid, stream, depth).unwrap_or_else(|| parse::load_object(&clsid, stream)?.query())
}

/// A new object of one of the moniker classes.
pub fn instance(clsid: &Guid) -> Option<Result<Com<IMoniker>, u32>> {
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
                (Some(a), Some(b)) => a.ptr().is_same_object(b.ptr()),
                (a, b) => a.is_none() && b.is_none(),
            },
            (Kind::Class { clsid: a, params: p }, Kind::Class { clsid: b, params: q }) => a == b && same_text(p, q),
            (Kind::Composite(a), Kind::Composite(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| is_equal(a.ptr(), b.ptr()))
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
            Kind::Pointer(Some(c)) => (c.query::<IUnknown>()?.ptr().addr() >> 4) as u32,
            Kind::Class { clsid: [a, b, c, d, ..], params } => u32::from_le_bytes([*a, *b, *c, *d]) ^ hash_text(params),
            Kind::Composite(v) => {
                let mut h = 0u32;
                for c in v {
                    let mut n = 0u32;
                    check(c.ptr().hash(GuestPtr::of(&mut n)))?;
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
fn comparison_of(m: &Com<IMoniker>) -> Result<Vector<u8>, u32> {
    if let Some(d) = ours(m.ptr()) {
        return d.comparison();
    }
    if let Ok(data) = m.query::<IROTData>() {
        let mut b = base::zeroed(2048)?;
        let (room, mut n) = (b.len() as u32, 0u32);
        check(data.ptr().get_comparison_data(start_of_mut(&mut b), room, GuestPtr::of(&mut n)))?;
        b.truncate(n as usize);
        return Ok(b);
    }
    let mut v = copied(&class_id(m.ptr())?)?;
    let name = display_name(bind::new_context()?.ptr(), m)?;
    upper_text(&name).try_for_each(|c| append(&mut v, &c.to_le_bytes()))?;
    Ok(v)
}

fn display_name(context: GuestPtr<IBindCtx>, m: &Com<IMoniker>) -> Result<Vector<u16>, u32> {
    let mut out = GuestPtr::null();
    check(m.ptr().get_display_name(context, GuestPtr::null(), GuestPtr::of(&mut out)))?;
    text(place(&taken(out).ok_or(hr::E_UNEXPECTED)?))
}

/// How many components both begin with.
fn shared(a: &[Com<IMoniker>], b: &[Com<IMoniker>]) -> usize {
    a.iter().zip(b).take_while(|(a, b)| is_equal(a.ptr(), b.ptr())).count()
}

/// The path of the first component, if that is one of ole32's file monikers.
fn first_path(v: &[Com<IMoniker>]) -> Option<Vector<u16>> {
    file_path(v.first()?.ptr())
}

fn common_prefix(this: GuestPtr<IMoniker>, other: GuestPtr<IMoniker>, out: Out) -> Answer {
    let (a, b) = (parts(this)?, parts(other)?);
    let n = shared(&a, &b);
    if n > 0 {
        return match (n == a.len(), n == b.len()) {
            (true, true) => give_again(this, out, hr::MK_S_US),
            (true, false) => give_again(this, out, hr::MK_S_ME),
            (false, true) => give_again(other, out, hr::MK_S_HIM),
            _ => {
                let mut v = empty();
                a[..n].iter().try_for_each(|c| push(&mut v, c.clone()))?;
                give_or_null(joined(v)?, out)
            }
        };
    }
    let (Some(p), Some(q)) = (first_path(&a), first_path(&b)) else { return Err(hr::MK_E_NOPREFIX) };
    match path::common(&p, &q) {
        Common::None => Err(hr::MK_E_NOPREFIX),
        Common::Same | Common::First if a.len() == 1 => give_again(this, out, hr::MK_S_ME),
        Common::Second if b.len() == 1 => give_again(other, out, hr::MK_S_HIM),
        Common::Same | Common::First => give(file(&p), out),
        Common::Second => give(file(&q), out),
        Common::Part(n) => give(file(&p[..n]), out),
    }
}

fn relative_path(from: GuestPtr<IMoniker>, to: GuestPtr<IMoniker>, out: Out) -> Answer {
    let (a, b) = (parts(from)?, parts(to)?);
    let mut n = shared(&a, &b);
    let mut middle = None;
    if n == 0 {
        let Some(p) = first_path(&a) else { return Err(hr::MK_E_NOTBINDABLE) };
        match first_path(&b).map(|q| path::relative(&HEAP, &p, &q)).transpose()?.flatten() {
            Some(rel) => middle = Some(file(&rel)?),
            None => return give_again(to, out, hr::MK_S_HIM),
        }
        n = 1;
    }
    let mut v = empty();
    for c in a[n..].iter().rev() {
        push(&mut v, received(|out| c.ptr().inverse(out))?)?;
    }
    let mut tail = empty();
    middle.map_or(Ok(()), |m| push(&mut tail, m))?;
    b[n..].iter().try_for_each(|c| push(&mut tail, c.clone()))?;
    give_or_null(joined(compose_parts(v, tail)?)?, out)
}

// ------------------------------------------------------------ binding

/// Load `o` from a file: by `IPersistFile`, or by `IPersistStorage` for an
/// object that has only that.
pub fn load_file(o: &Com<IUnknown>, path: &[u16], mode: u32) -> Result<(), u32> {
    match o.query::<IPersistFile>() {
        Ok(f) => check(f.ptr().load_from(Wide::of(path)?.ptr(), mode))?,
        Err(hr::E_NOINTERFACE) => {
            let p = o.query::<IPersistStorage>()?;
            check(p.ptr().load_from(open_storage(path, mode)?.ptr()))?
        }
        Err(e) => return Err(e),
    };
    Ok(())
}

/// The class object of `clsid` that the program's activator has.
fn activate(
    activator: &Com<IClassActivator>,
    mut clsid: Guid,
    opts: &BindOpts,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    activator.ptr().get_class_object(GuestPtr::of(&mut clsid), opts.class_context, opts.locale, iid, out)
}

/// The object an OBJREF names, while it lives.
fn unmarshal(d: &[u8], object: &Option<Com<IUnknown>>) -> Result<Com<IUnknown>, u32> {
    if let Some(o) = object {
        return Ok(o.clone());
    }
    let s = memory_stream(d)?;
    wanted(|iid, out| k::CoUnmarshalInterface(s.ptr(), iid, out)).map_err(|_| hr::E_UNEXPECTED)
}

/// `m`, or NULL for none.
fn or_null(m: &Option<Com<IMoniker>>) -> GuestPtr<IMoniker> {
    m.as_ref().map_or(GuestPtr::null(), Com::ptr)
}

/// A composite as all but its last component, and that one.
struct Split {
    rest: Option<Com<IMoniker>>,
    last: Com<IMoniker>,
}

impl Split {
    fn of(whole: &Com<IMoniker>) -> Result<Split, u32> {
        let mut v = parts(whole.ptr())?;
        let last = v.pop().ok_or(hr::E_UNEXPECTED)?;
        // One component alone would call itself.
        if v.is_empty() && ours(last.ptr()).is_some_and(|d| matches!(**d, Kind::Composite(_))) {
            return Err(hr::E_UNEXPECTED);
        }
        Ok(Split { rest: joined(v)?, last })
    }
}

/// Which moniker a method was called on, and with what: the program's bind
/// context and the moniker to the left, both of which may be NULL.
#[derive(Clone, Copy)]
struct Call {
    this: GuestPtr<IMoniker>,
    context: GuestPtr<IBindCtx>,
    left: GuestPtr<IMoniker>,
}

impl Call {
    /// The object under the same moniker in the table of the context.
    fn running_object(self) -> Result<Option<Com<IUnknown>>, u32> {
        bind::running_object(self.context, self.this)
    }

    fn is_in_table(self) -> Answer {
        check(bind::table_of(self.context)?.ptr().is_running(self.this))
    }

    /// The time the table has for `m`, given to the program.
    fn running_time(self, m: GuestPtr<IMoniker>, out: GuestPtr<FileTime>) -> Result<bool, u32> {
        Ok(check(bind::table_of(self.context)?.ptr().get_time_of_last_change(m, out))? == hr::S_OK)
    }

    /// `BindToObject` of the moniker to the left, for an interface the one to
    /// its right needs.
    fn bind_left<I: Identified>(self) -> Result<Com<I>, u32> {
        wanted(|iid, out| self.left.bind_to_object(self.context, GuestPtr::null(), iid, out))
            .map_err(|e| if e == hr::E_NOINTERFACE { hr::MK_E_INTERMEDIATEINTERFACENOTSUPPORTED } else { e })
    }

    /// The container that the moniker to the left is.
    fn container(self) -> Result<Com<IOleItemContainer>, u32> {
        self.bind_left()
    }

    /// The moniker itself bound, with nothing to its left.
    fn bind_this<I: Identified>(self) -> Result<Com<I>, u32> {
        wanted(|iid, out| self.this.bind_to_object(self.context, GuestPtr::null(), iid, out))
    }

    /// `BINDSPEED_*` for the time the context leaves.
    fn speed(self) -> Result<u32, u32> {
        let deadline = bind::options(self.context)?.deadline;
        Ok(match deadline.wrapping_sub(k::GetTickCount()) as i32 {
            _ if deadline == 0 => 1,
            ..=2500 => 3,
            _ => 2,
        })
    }

    /// The two together.
    fn whole(self) -> Result<Option<Com<IMoniker>>, u32> {
        compose(self.left, self.this)
    }

    /// The composite, with what is to its left before it, in two.
    fn split(self) -> Result<Split, u32> {
        Split::of(&self.whole()?.ok_or(hr::MK_E_NOTBINDABLE)?)
    }

    /// The object of a file: running, or made now and loaded from it.
    fn bind_file(self, path: &[u16]) -> Result<Com<IUnknown>, u32> {
        if self.left.is_null()
            && let Some(o) = self.running_object()?
        {
            return Ok(o);
        }
        let opts = bind::options(self.context)?;
        let o = if self.left.is_null() {
            parse::create(&parse::class_of_file(path)?, opts.class_context)?
        } else {
            let factory: Com<IClassFactory> = match self.bind_left() {
                Err(hr::MK_E_INTERMEDIATEINTERFACENOTSUPPORTED) => {
                    let activator = self.bind_left()?;
                    let clsid = parse::class_of_file(path)?;
                    wanted(|iid, out| activate(&activator, clsid, &opts, iid, out))
                }
                r => r,
            }?;
            wanted(|iid, out| factory.ptr().create_instance(GuestPtr::null(), iid, out))?
        };
        load_file(&o, path, opts.mode)?;
        if !self.context.is_null() {
            check(self.context.register_object_bound(o.ptr()))?;
        }
        Ok(o)
    }
}

impl Kind {
    fn bind(&self, call: Call, iid: &Guid, out: GuestPtr<GuestPtr<IUnknown>>) -> Answer {
        let Call { context, left, .. } = call;
        match self {
            Kind::File(p) => give(call.bind_file(p)?.ptr().query_as(iid), out),
            Kind::Item { name, .. } => {
                if left.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                let (container, name, mut iid) = (call.container()?, Wide::of(name)?, *iid);
                let speed = call.speed()?;
                check(container.ptr().get_object(name.ptr(), speed, context, GuestPtr::of(&mut iid), out))
            }
            Kind::Anti(_) => Err(hr::E_NOTIMPL),
            Kind::Pointer(c) => give(c.as_ref().ok_or(hr::E_UNEXPECTED)?.ptr().query_as(iid), out),
            Kind::Class { clsid, .. } => {
                let opts = bind::options(context)?;
                if left.is_null() {
                    return give(parse::class_object_as(clsid, opts.class_context, iid), out);
                }
                let activator = call.bind_left()?;
                give(wanted_as(iid, |iid, out| activate(&activator, *clsid, &opts, iid, out)), out)
            }
            Kind::Composite(_) => {
                if left.is_null()
                    && let Some(o) = call.running_object()?
                {
                    return give(o.ptr().query_as(iid), out);
                }
                let (Split { rest, last }, mut iid) = (call.split()?, *iid);
                check(last.ptr().bind_to_object(context, or_null(&rest), GuestPtr::of(&mut iid), out))
            }
            Kind::ObjRef(d, o) => {
                if !left.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                give(unmarshal(d, o)?.ptr().query_as(iid), out)
            }
        }
    }

    fn bind_storage(&self, call: Call, iid: &Guid, out: GuestPtr<GuestPtr<IUnknown>>) -> Answer {
        let Call { context, left, .. } = call;
        match self {
            Kind::File(p) => match *iid {
                IStorage::IID => give(open_storage_as_told(p, bind::options(context)?.mode).map(Com::into_base), out),
                // Learn's "E_UNSPEC", which no header has.
                IStream::IID | ILockBytes::IID | ISequentialStream::IID => Err(hr::E_FAIL),
                _ => Err(hr::E_NOINTERFACE),
            },
            Kind::Item { name, .. } => {
                if left.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                let (container, name, mut iid) = (call.container()?, Wide::of(name)?, *iid);
                check(container.ptr().get_object_storage(name.ptr(), context, GuestPtr::of(&mut iid), out))
            }
            Kind::Composite(_) => {
                let (Split { rest, last }, mut iid) = (call.split()?, *iid);
                check(last.ptr().bind_to_storage(context, or_null(&rest), GuestPtr::of(&mut iid), out))
            }
            _ => self.bind(call, iid, out),
        }
    }

    fn is_running(&self, call: Call, newly: GuestPtr<IMoniker>) -> Answer {
        let Call { this, context, left } = call;
        let is_new = !newly.is_null() && is_equal(newly, this);
        match self {
            Kind::Anti(_) => call.is_in_table(),
            Kind::Class { .. } => Err(hr::E_NOTIMPL),
            Kind::Pointer(_) => OK,
            Kind::ObjRef(d, o) => yes(unmarshal(d, o).is_ok()),
            Kind::Item { name, .. } if !left.is_null() => {
                let (container, name) = (call.container()?, Wide::of(name)?);
                check(container.ptr().is_running(name.ptr()))
            }
            Kind::File(_) | Kind::Item { .. } => {
                if is_new {
                    OK
                } else {
                    call.is_in_table()
                }
            }
            Kind::Composite(_) if !left.is_null() => match call.whole()? {
                Some(all) => check(all.ptr().is_running(context, GuestPtr::null(), newly)),
                None => FALSE,
            },
            Kind::Composite(_) => {
                if is_new || call.is_in_table()? == hr::S_OK {
                    return OK;
                }
                let Split { rest, last } = call.split()?;
                check(last.ptr().is_running(context, or_null(&rest), newly))
            }
        }
    }

    fn time(&self, call: Call, out: GuestPtr<FileTime>) -> Answer {
        let Call { this, context, left } = call;
        match self {
            Kind::Anti(_) | Kind::Pointer(_) | Kind::ObjRef(..) => Err(hr::E_NOTIMPL),
            Kind::Class { .. } => Err(hr::MK_E_UNAVAILABLE),
            Kind::File(p) => {
                if !call.running_time(this, out)? {
                    const READ_ATTRIBUTES: u32 = 0x80;
                    let how = How {
                        others: Others::Any,
                        access: READ_ATTRIBUTES,
                        share: 7,
                        disposition: OPEN_EXISTING,
                        delete: false,
                        unbuffered: false,
                    };
                    let [_, _, written] = Disk::open(p, how).map_err(|_| hr::MK_E_NOOBJECT)?.times();
                    out.write(file_time(written));
                }
                OK
            }
            Kind::Item { .. } => {
                if left.is_null() {
                    return Err(hr::MK_E_NOTBINDABLE);
                }
                let all = call.whole()?.ok_or(hr::MK_E_NOTBINDABLE)?;
                if call.running_time(all.ptr(), out)? {
                    return OK;
                }
                check(left.get_time_of_last_change(context, GuestPtr::null(), out))
            }
            Kind::Composite(_) => {
                let all = call.whole()?.ok_or(hr::MK_E_NOTBINDABLE)?;
                if call.running_time(all.ptr(), out)? {
                    return OK;
                }
                let Split { rest, last } = Split::of(&all)?;
                check(last.ptr().get_time_of_last_change(context, or_null(&rest), out))
            }
        }
    }

    fn display(&self, context: GuestPtr<IBindCtx>) -> Result<Vector<u16>, u32> {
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
                let context = Com::of(context).map_or_else(bind::new_context, Ok)?;
                let mut v = empty();
                for c in list {
                    append(&mut v, &display_name(context.ptr(), c)?)?;
                }
                v
            }
            Kind::ObjRef(d, _) => wire::objref_name(&HEAP, d)?,
        })
    }

    fn parse(&self, call: Call, name: GuestPtr<u16>, eaten: GuestPtr<u32>, out: Out) -> Answer {
        let Call { context, left, .. } = call;
        let parser: Com<IParseDisplayName> = match self {
            Kind::Anti(_) => return Err(hr::E_NOTIMPL),
            Kind::Pointer(c) => c.as_ref().ok_or(hr::E_UNEXPECTED)?.query()?,
            Kind::Composite(_) => {
                let Split { rest, last } = call.split()?;
                return check(last.ptr().parse_display_name(context, or_null(&rest), name, eaten, out));
            }
            Kind::Item { name, .. } => {
                if left.is_null() {
                    return Err(hr::MK_E_SYNTAX);
                }
                let (container, name) = (call.container()?, Wide::of(name)?);
                let speed = call.speed()?;
                wanted(|iid, out| container.ptr().get_object(name.ptr(), speed, context, iid, out))?
            }
            _ if !left.is_null() => return Err(hr::MK_E_SYNTAX),
            Kind::File(p) => {
                let class = parse::class_of_file(p)
                    .and_then(|c| parse::class_object(&c, bind::options(context)?.class_context));
                class.or_else(|_| call.bind_this())?
            }
            Kind::Class { .. } | Kind::ObjRef(..) => call.bind_this()?,
        };
        check(parser.ptr().parse_display_name(context, name, eaten, out))
    }

    /// `ComposeWith` without a generic composite; `MK_E_NEEDGENERIC` when
    /// that is what it takes.
    fn compose_with(&self, right: GuestPtr<IMoniker>) -> Result<Option<Com<IMoniker>>, u32> {
        if matches!(self, Kind::Anti(_) | Kind::Composite(_)) {
            return Err(hr::MK_E_NEEDGENERIC);
        }
        let all = parts(right)?;
        let first = all.first().ok_or(hr::MK_E_NEEDGENERIC)?.ptr();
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

/// `list` reduced, each component with what is to its left; `None` when none
/// of them changed.
fn reduced(
    list: &[Com<IMoniker>],
    context: GuestPtr<IBindCtx>,
    how_far: u32,
) -> Result<Option<Vector<Com<IMoniker>>>, u32> {
    let mut changed = false;
    let mut all = empty();
    for (i, c) in list.iter().enumerate() {
        // The left goes in and out. The same moniker may be there more than
        // once.
        let mut copy = empty();
        list[..i].iter().try_for_each(|o| push(&mut copy, o.clone()))?;
        let mut left = joined(copy)?.map_or(GuestPtr::null(), Com::into_raw);
        let mut new = GuestPtr::null();
        let r = check(c.ptr().reduce(context, how_far, GuestPtr::of(&mut left), GuestPtr::of(&mut new)));
        drop(Com::from_raw(left));
        changed |= r? != hr::MK_S_REDUCED_TO_SELF;
        if let Some(new) = Com::from_raw(new) {
            push(&mut all, new)?;
        }
    }
    Ok(changed.then_some(all))
}

implement! {
    IMoniker for Moniker {
        IPersist {
            fn get_class_id(s: Uncounted, out: GuestPtr<Guid>) {
                if out.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                let clsid = s.data().clsid();
                out.write(clsid);
                OK
            }
        }
        IPersistStream {
            fn is_dirty(s: Uncounted) {
                // A moniker does not change.
                FALSE
            }
            fn load_from(s: Uncounted, stream: GuestPtr<IStream>) {
                if stream.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                touch_object(stream);
                let s = s.shared();
                let new = create(s.data().read(stream, 0)?)?;
                let _old = {
                    let mut data = s.0.write();
                    mem::replace(&mut *data, new)
                };
                OK
            }
            fn save(s: Uncounted, stream: GuestPtr<IStream>, _clear_dirty: u32) {
                if stream.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                touch_object(stream);
                s.shared().data().write(stream)?;
                OK
            }
            fn get_size_max(s: Uncounted, out: GuestPtr<u64>) {
                if out.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                let size = s.shared().data().size()?;
                out.write(size);
                OK
            }
        }
        IMoniker {
            fn bind_to_object(
                s: Uncounted, context: GuestPtr<IBindCtx>, left: GuestPtr<IMoniker>, iid: GuestPtr<Guid>,
                out: GuestPtr<GuestPtr<IUnknown>>,
            ) {
                cleared(out)?;
                if iid.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                let iid = iid.read();
                let s = s.shared();
                s.data().bind(Call { this: s.as_ptr(), context, left }, &iid, out)
            }
            fn bind_to_storage(
                s: Uncounted, context: GuestPtr<IBindCtx>, left: GuestPtr<IMoniker>, iid: GuestPtr<Guid>,
                out: GuestPtr<GuestPtr<IUnknown>>,
            ) {
                cleared(out)?;
                if iid.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                let iid = iid.read();
                let s = s.shared();
                s.data().bind_storage(Call { this: s.as_ptr(), context, left }, &iid, out)
            }
            fn reduce(
                s: Uncounted, context: GuestPtr<IBindCtx>, how_far: u32, _left: GuestPtr<GuestPtr<IMoniker>>, out: Out,
            ) {
                cleared(out)?;
                let s = s.shared();
                if let Kind::Composite(list) = &**s.data()
                    && let Some(all) = reduced(list, context, how_far)?
                {
                    return give_or_null(joined(compose_parts(empty(), all)?)?, out);
                }
                s.as_com::<IMoniker>().give(out);
                Ok(hr::MK_S_REDUCED_TO_SELF)
            }
            fn compose_with(s: Uncounted, right: GuestPtr<IMoniker>, only_if_not_generic: u32, out: Out) {
                cleared(out)?;
                if right.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                touch_object(right);
                let s = s.shared();
                let all = match s.data().compose_with(right) {
                    Err(hr::MK_E_NEEDGENERIC) if only_if_not_generic == 0 => compose(s.as_ptr(), right),
                    r => r,
                };
                give_or_null(all?, out)
            }
            fn enumerate(s: Uncounted, forward: u32, out: GuestPtr<GuestPtr<IEnumMoniker>>) {
                cleared(out)?;
                match &**s.shared().data() {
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
            fn is_equal(s: Uncounted, other: GuestPtr<IMoniker>) {
                if other.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                touch_object(other);
                let s = s.shared();
                yes(ours(other).is_some_and(|o| s.data().is_equal(&o)))
            }
            fn hash(s: Uncounted, out: GuestPtr<u32>) {
                if out.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                let hash = s.shared().data().hash()?;
                out.write(hash);
                OK
            }
            fn is_running(
                s, context: GuestPtr<IBindCtx>, left: GuestPtr<IMoniker>, newly: GuestPtr<IMoniker>,
            ) {
                s.data().is_running(Call { this: s.as_ptr(), context, left }, newly)
            }
            fn get_time_of_last_change(
                s, context: GuestPtr<IBindCtx>, left: GuestPtr<IMoniker>, out: GuestPtr<FileTime>,
            ) {
                if out.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                s.data().time(Call { this: s.as_ptr(), context, left }, out)
            }
            fn inverse(s: Uncounted, out: Out) {
                cleared(out)?;
                match &**s.shared().data() {
                    Kind::Anti(_) => Err(hr::MK_E_NOINVERSE),
                    Kind::Composite(list) => {
                        let mut v = empty();
                        for c in list.iter().rev() {
                            push(&mut v, received(|out| c.ptr().inverse(out))?)?;
                        }
                        give_or_null(joined(v)?, out)
                    }
                    _ => give(anti(1), out),
                }
            }
            fn common_prefix_with(s: Uncounted, other: GuestPtr<IMoniker>, out: Out) {
                cleared(out)?;
                if other.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                touch_object(other);
                let s = s.shared();
                let mine = s.data();
                let equal = ours(other).is_some_and(|o| mine.is_equal(&o));
                match &**mine {
                    Kind::ObjRef(..) if equal => Ok(hr::MK_S_US),
                    Kind::Pointer(_) if !equal => Err(hr::MK_E_NOPREFIX),
                    _ => common_prefix(s.as_ptr(), other, out),
                }
            }
            fn relative_path_to(s: Uncounted, other: GuestPtr<IMoniker>, out: Out) {
                cleared(out)?;
                if other.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                touch_object(other);
                let s = s.shared();
                match &**s.data() {
                    Kind::Anti(_) => give_again(other, out, hr::MK_S_HIM),
                    Kind::Item { .. } => Err(hr::MK_E_NOTBINDABLE),
                    Kind::ObjRef(..) | Kind::Pointer(_) => Err(hr::E_NOTIMPL),
                    _ => relative_path(s.as_ptr(), other, out),
                }
            }
            fn get_display_name(
                s: Uncounted, context: GuestPtr<IBindCtx>, _left: GuestPtr<IMoniker>, out: GuestPtr<GuestPtr<u16>>,
            ) {
                cleared(out)?;
                let name = s.shared().data().display(context)?;
                out.write(handed(task_text(&name)?));
                OK
            }
            fn parse_display_name(
                s: Uncounted, context: GuestPtr<IBindCtx>, left: GuestPtr<IMoniker>, name: GuestPtr<u16>,
                eaten: GuestPtr<u32>, out: Out,
            ) {
                cleared(out)?;
                if name.is_null() || eaten.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                eaten.write(0);
                let s = s.shared();
                s.data().parse(Call { this: s.as_ptr(), context, left }, name, eaten, out)
            }
            fn is_system_moniker(s: Uncounted, kind: GuestPtr<u32>) {
                if kind.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                let number = s.data().number();
                kind.write(number);
                OK
            }
        }
    }
}

implement! {
    IROTData for Moniker {
        fn get_comparison_data(s: Uncounted, data: GuestPtr<u8>, max: u32, len: GuestPtr<u32>) {
            if data.is_null() || len.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let v = s.shared().data().comparison()?;
            len.write(v.len() as u32);
            if v.len() > max as usize {
                return Err(hr::E_OUTOFMEMORY);
            }
            GuestSlice::new(data, v.len()).copy_from(&v);
            OK
        }
    }
}

// ------------------------------------------------------------ the exports

/// Run `f` for an export whose last argument is an out-parameter.
fn made(out: Out, f: impl FnOnce() -> Result<Com<IMoniker>, u32>) -> u32 {
    code(cleared(out).and_then(|()| give(f(), out)))
}

/// `HRESULT CreateFileMoniker(LPCOLESTR lpszPathName, LPMONIKER *ppmk)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileMoniker(path: GuestPtr<u16>, out: GuestPtr<GuestPtr<IMoniker>>) -> u32 {
    // The one text whose absence is a syntax error (native run r1).
    made(out, || if path.is_null() { Err(hr::MK_E_SYNTAX) } else { new(Kind::File(text(path)?)) })
}

/// `HRESULT CreateItemMoniker(LPCOLESTR lpszDelim, LPCOLESTR lpszItem,
/// LPMONIKER *ppmk)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateItemMoniker(
    delimiter: GuestPtr<u16>,
    name: GuestPtr<u16>,
    out: GuestPtr<GuestPtr<IMoniker>>,
) -> u32 {
    made(out, || {
        if name.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        touch_text(name);
        let delimiter = if delimiter.is_null() { empty() } else { text(delimiter)? };
        new(Kind::Item { delimiter, name: text(name)? })
    })
}

/// `HRESULT CreateAntiMoniker(LPMONIKER *ppmk)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateAntiMoniker(out: GuestPtr<GuestPtr<IMoniker>>) -> u32 {
    made(out, || anti(1))
}

/// `HRESULT CreatePointerMoniker(LPUNKNOWN punk, LPMONIKER *ppmk)`
#[unsafe(no_mangle)]
pub extern "system" fn CreatePointerMoniker(object: GuestPtr<IUnknown>, out: GuestPtr<GuestPtr<IMoniker>>) -> u32 {
    made(out, || new(Kind::Pointer(Com::of(object))))
}

/// `HRESULT CreateClassMoniker(REFCLSID rclsid, LPMONIKER *ppmk)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateClassMoniker(clsid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IMoniker>>) -> u32 {
    made(out, || if clsid.is_null() { Err(hr::E_INVALIDARG) } else { class(clsid.read(), &[]) })
}

/// `HRESULT CreateObjrefMoniker(LPUNKNOWN punk, LPMONIKER *ppmk)`: by its
/// display name the object is found until it is disconnected.
#[unsafe(no_mangle)]
pub extern "system" fn CreateObjrefMoniker(object: GuestPtr<IUnknown>, out: GuestPtr<GuestPtr<IMoniker>>) -> u32 {
    made(out, || {
        let own = Com::of(object).ok_or(hr::E_INVALIDARG)?;
        let (s, mut iid) = (memory_stream(&[])?, IUnknown::IID);
        let (iid, none) = (GuestPtr::of(&mut iid), GuestPtr::null());
        check(k::CoMarshalInterface(s.ptr(), iid, object, MSHCTX_INPROC, none, MSHLFLAGS_TABLEWEAK))?;
        go_to(s.ptr(), 0)?;
        new(Kind::ObjRef(read_rest(s.ptr())?, Some(own)))
    })
}

/// `HRESULT CreateGenericComposite(LPMONIKER pmkFirst, LPMONIKER pmkRest,
/// LPMONIKER *ppmkComposite)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateGenericComposite(
    first: GuestPtr<IMoniker>,
    rest: GuestPtr<IMoniker>,
    out: GuestPtr<GuestPtr<IMoniker>>,
) -> u32 {
    code(cleared(out).and_then(|()| give_or_null(compose(first, rest)?, out)))
}

/// Whether both have one component only, and not the same. The two functions
/// are what a moniker calls for composites, and look into no path: two file
/// monikers that are not equal have no prefix, and only the whole second one
/// leads to it (native run r2).
fn are_two_single(a: GuestPtr<IMoniker>, b: GuestPtr<IMoniker>) -> Result<bool, u32> {
    let (a, b) = (parts(a)?, parts(b)?);
    Ok(a.len() == 1 && b.len() == 1 && shared(&a, &b) == 0)
}

/// `HRESULT MonikerCommonPrefixWith(LPMONIKER pmkThis, LPMONIKER pmkOther,
/// LPMONIKER *ppmkCommon)`
#[unsafe(no_mangle)]
pub extern "system" fn MonikerCommonPrefixWith(
    this: GuestPtr<IMoniker>,
    other: GuestPtr<IMoniker>,
    out: GuestPtr<GuestPtr<IMoniker>>,
) -> u32 {
    let run = || {
        cleared(out)?;
        if this.is_null() || other.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        if are_two_single(this, other)? {
            return Err(hr::MK_E_NOPREFIX);
        }
        common_prefix(this, other, out)
    };
    code(run())
}

/// `HRESULT MonikerRelativePathTo(LPMONIKER pmkSrc, LPMONIKER pmkDest,
/// LPMONIKER *ppmkRelPath, BOOL dwReserved)`
#[unsafe(no_mangle)]
pub extern "system" fn MonikerRelativePathTo(
    from: GuestPtr<IMoniker>,
    to: GuestPtr<IMoniker>,
    out: GuestPtr<GuestPtr<IMoniker>>,
    reserved: u32,
) -> u32 {
    let run = || {
        cleared(out)?;
        if from.is_null() || to.is_null() || reserved == 0 {
            return Err(hr::E_INVALIDARG);
        }
        if are_two_single(from, to)? {
            return give_again(to, out, hr::MK_S_HIM);
        }
        relative_path(from, to, out)
    };
    code(run())
}
