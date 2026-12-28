//! Type libraries as programs have them (D1321): [`Lib`] is `ITypeLib2`, and
//! `ICreateTypeLib2` of one that is being made; [`Info`] is `ITypeInfo2`, and
//! `ICreateTypeInfo2`. What a library says is an `automation::typelib::Library`.

mod args;
mod create;
mod custom;
mod desc;
mod info;
mod invoke;
mod library;
mod load;
mod real;
mod record;
mod simple;

pub use create::{CreateTypeLib, CreateTypeLib2};
pub use custom::ClearCustData;
pub use invoke::{DispCallFunc, DispGetIDsOfNames, DispGetParam, DispInvoke};
pub use load::{
    LoadRegTypeLib, LoadTypeLib, LoadTypeLibEx, QueryPathOfRegTypeLib, RegisterTypeLib, RegisterTypeLibForUser,
    UnRegisterTypeLib, UnRegisterTypeLibForUser,
};
pub use record::{GetRecordInfoFromGuids, GetRecordInfoFromTypeInfo};
pub use simple::{CreateDispTypeInfo, CreateStdDispatch};

use core::ops::Deref;
use core::sync::atomic::AtomicU32;

use automation::typelib::{self as tl, CodePage, Pick, Target, kind, standard};
use com::hr;
use guest_common::com::{
    BStr, Com, Guid, ICreateTypeInfo2, ICreateTypeLib2, ITypeComp, ITypeInfo, ITypeInfo2, ITypeLib, ITypeLib2,
    Identified,
};
use guest_common::object::{Class, Implements, Shared, Table, create as new};
use guest_common::ptr::{GuestPtr, Pod, start_of, start_of_mut};
use nt_types::Ptr;

use crate::base::{HEAP, Vector, copied, push, read_text, touch};
use crate::bstr::Bstr;
use crate::imports::{self as k, ProcessHeap, RwLock};

pub type Library = tl::Library<ProcessHeap>;
pub type Type = tl::Type<ProcessHeap>;
pub type Func = tl::Func<ProcessHeap>;

/// How many interfaces may derive from each other, one below the other: what
/// an `HREFTYPE` can say of it.
const DEEPEST: usize = 63;

// ------------------------------------------------------------ libraries

/// A library that is being made. Its types can go, so that each has a number
/// of its own.
pub struct Made {
    pub l: Library,
    pub keys: Vector<u32>,
    pub last: u32,
    /// How many types are gone: a [`Target::Own`] from before names another type.
    pub gone: u32,
}

impl Made {
    /// Where the type with a number is.
    pub fn index(&self, key: u32) -> Result<usize, u32> {
        self.keys.iter().position(|&k| k == key).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)
    }
}

enum Body {
    /// One that was read, and does not change.
    Fixed(Library),
    Made(RwLock<Made>),
}

/// The type that import `n` is.
struct Link {
    n: usize,
    to: To,
}

enum To {
    /// It is there as long as this library.
    Kept(Shared<Info>),
    /// A type of a library that needs this one: if each kept the other, neither
    /// would ever go. The library's number ([`load::listed`]) and the type's,
    /// and [`Info::partner`].
    Named(u32, u32, bool),
}

/// Held while a link is made: two threads could close a circle together.
static LINKING: RwLock<()> = RwLock::new(());

/// For which pointers a library describes its types (native run D27).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sizes {
    Narrow,
    Wide,
    /// Those that its file has.
    File,
}

impl Sizes {
    /// This process'.
    pub const HERE: Sizes = if size_of::<Ptr>() == 8 { Sizes::Wide } else { Sizes::Narrow };

    /// The bytes of a pointer in the descriptions of `l`.
    fn word(self, l: &Library) -> u32 {
        match self {
            Sizes::Narrow => 4,
            Sizes::Wide => 8,
            Sizes::File => l.pointer(),
        }
    }
}

/// `ITypeLib2`, its `ITypeComp`, and `ICreateTypeLib2`.
///
/// Its locks are taken in this order: `LINKING`, `links`, `body`; the list of the
/// libraries that are loaded comes after `LINKING`. What is done under them calls
/// nothing of the program's and touches none of its memory; it may allocate and
/// compare names.
pub struct Lib {
    body: Body,
    /// The types that the library's imports are, once they are known.
    links: RwLock<Vector<Link>>,
    /// The full name of its file, or nothing.
    path: Vector<u16>,
    sizes: Sizes,
    /// Its number among those that are loaded, or 0.
    listed: AtomicU32,
}

/// A library at hand, and the numbers of its types.
pub struct Open<'a> {
    l: &'a Library,
    keys: Option<&'a [u32]>,
    /// The bytes of a pointer in its descriptions.
    word: u32,
}

impl Deref for Open<'_> {
    type Target = Library;
    fn deref(&self) -> &Library {
        self.l
    }
}

impl Open<'_> {
    /// The number of the type at `i`.
    pub fn key(&self, i: usize) -> u32 {
        self.keys.map_or(i as u32, |k| k.get(i).copied().unwrap_or(0))
    }

    /// The bytes of a pointer in its descriptions.
    pub fn word(&self) -> u32 {
        self.word
    }

    /// Whether its records and unions, of which `t` is one, are as in this process.
    pub fn is_here(&self, t: &Type) -> bool {
        self.word as usize == size_of::<Ptr>() && !t.other_width
    }

    /// Where the type with a number is.
    pub fn index(&self, key: u32) -> Option<usize> {
        match self.keys {
            None => (key as usize) < self.l.types.len(),
            Some(k) => return k.iter().position(|&k| k == key),
        }
        .then_some(key as usize)
    }

    /// `t` by its number, which stays right when another type goes.
    pub fn which(&self, t: Target) -> Which {
        match t {
            Target::Own(i) => Which::Own(self.key(i)),
            Target::Import(i) => Which::Import(i as u32),
        }
    }
}

impl Lib {
    pub fn fixed(l: Library, path: Vector<u16>, sizes: Sizes) -> Result<Shared<Lib>, u32> {
        Lib::with(Body::Fixed(l), path, sizes)
    }

    /// An empty library, to be made.
    pub fn made(l: Library, path: Vector<u16>) -> Result<Shared<Lib>, u32> {
        Lib::with(Body::Made(RwLock::new(Made { l, keys: Vector::new_in(HEAP), last: 0, gone: 0 })), path, Sizes::HERE)
    }

    fn with(body: Body, path: Vector<u16>, sizes: Sizes) -> Result<Shared<Lib>, u32> {
        new(Lib { body, links: RwLock::new(Vector::new_in(HEAP)), path, sizes, listed: AtomicU32::new(0) })
    }

    /// Look at what it says. `f` calls nothing of the program's, touches none of
    /// its memory and asks no library: one that is being made is locked meanwhile.
    pub fn read<R>(&self, f: impl FnOnce(&Open) -> R) -> R {
        match &self.body {
            Body::Fixed(l) => f(&Open { l, keys: None, word: self.sizes.word(l) }),
            Body::Made(m) => {
                let m = m.read();
                f(&Open { l: &m.l, keys: Some(&m.keys), word: self.sizes.word(&m.l) })
            }
        }
    }

    /// Change it, on the same terms.
    pub fn change<R>(&self, f: impl FnOnce(&mut Made) -> Result<R, u32>) -> Result<R, u32> {
        match &self.body {
            Body::Fixed(_) => Err(hr::TYPE_E_INVALIDSTATE),
            Body::Made(m) => {
                let mut m = m.write();
                f(&mut m)
            }
        }
    }

    pub fn path(&self) -> &[u16] {
        &self.path
    }

    /// What import `n` is.
    fn link(&self, n: usize) -> Result<Shared<Info>, u32> {
        let known = {
            let links = self.links.read();
            links.iter().find(|l| l.n == n).map(|l| match &l.to {
                To::Kept(i) => Ok(i.clone()),
                To::Named(lib, key, partner) => Err((*lib, *key, *partner)),
            })
        };
        match known {
            Some(Ok(i)) => return Ok(i),
            Some(Err((id, key, partner))) => {
                if let Some(lib) = load::listed(id) {
                    return new(Info { lib, key, partner });
                }
            }
            None => {}
        }
        let (guid, version, lcid, pick, file) = self.read(|l| {
            let i = l.imports.get(n).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
            Ok::<_, u32>((i.library, i.version, i.lcid, i.pick, copied(&i.file)?))
        })?;
        let lib = load::imported(&guid, version, lcid, &file, &self.path, self.sizes)?;
        let info = find_type(&lib, |l| match pick {
            _ if l.guid == standard::GUID => standard::find(l, pick),
            Pick::Guid(g) => l.types.iter().position(|t| t.guid == g),
            Pick::Index(i) => Some(i as usize),
        })?;
        let info = info.ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
        self.join(n, &info)?;
        Ok(info)
    }

    /// Whether import `n` is linked to a type that this library keeps.
    fn keeps(&self, n: usize) -> bool {
        self.links.read().iter().any(|l| l.n == n && matches!(l.to, To::Kept(_)))
    }

    /// Remember what import `n` is.
    fn join(&self, n: usize, i: &Shared<Info>) -> Result<(), u32> {
        let is = |l: &Shared<Lib>, other: &Lib| core::ptr::eq::<Lib>(&***l, other);
        // The libraries that `i`'s keeps, itself first. They are released when
        // nothing is locked: this drops after the lock's guard.
        let mut kept: Vector<Shared<Lib>> = Vector::new_in(HEAP);
        push(&mut kept, i.lib.clone())?;
        let _one = LINKING.write();
        let mut at = 0;
        while at < kept.len() && !is(&kept[at], self) {
            let l = kept[at].clone();
            for link in l.links.read().iter() {
                if let To::Kept(i) = &link.to
                    && !kept.iter().any(|k| is(k, &i.lib))
                {
                    push(&mut kept, i.lib.clone())?;
                }
            }
            at += 1;
        }
        let circle = at < kept.len();
        let to = if circle { To::Named(load::number(&i.lib)?, i.key, i.partner) } else { To::Kept(i.clone()) };
        let mut links = self.links.write();
        match links.iter_mut().find(|l| l.n == n) {
            // Another thread was first. What is kept cannot go here: the caller has
            // it too.
            Some(Link { to: To::Kept(_), .. }) => Ok(()),
            Some(l) => {
                l.to = to;
                Ok(())
            }
            None => push(&mut links, Link { n, to }),
        }
    }

    fn is_made(&self) -> bool {
        matches!(self.body, Body::Made(_))
    }
}

/// The interfaces of a [`Class`], the last of which only some of its objects have.
macro_rules! heads {
    ($class:ident { $a:ident, $b:ident, $made:ident }) => {
        impl Implements<$a> for $class {
            const PLACE: usize = 0;
        }
        impl Implements<$b> for $class {
            const PLACE: usize = 1;
        }
        impl Implements<$made> for $class {
            const PLACE: usize = 2;
        }
        impl $class {
            fn tables() -> [Ptr; 3] {
                [<$class as Table<$a>>::vtable(), <$class as Table<$b>>::vtable(), <$class as Table<$made>>::vtable()]
            }

            fn place(iid: &Guid, made: bool) -> Option<usize> {
                if $a::is(iid) {
                    Some(0)
                } else if $b::is(iid) {
                    Some(1)
                } else {
                    (made && $made::is(iid)).then_some(2)
                }
            }
        }
    };
}
heads! { Lib { ITypeLib2, ITypeComp, ICreateTypeLib2 } }
heads! { Info { ITypeInfo2, ITypeComp, ICreateTypeInfo2 } }

impl Class for Lib {
    type Heads = [Ptr; 3];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 3] {
        Lib::tables()
    }
    fn find(&self, iid: &Guid) -> Option<usize> {
        Lib::place(iid, self.is_made())
    }
    fn end(&self) {
        load::forget(self);
    }
}

/// Our own library behind the program's `ITypeLib`.
pub fn own_lib(p: GuestPtr<ITypeLib>) -> Option<Shared<Lib>> {
    let p = p.query::<ITypeLib2>().ok()?;
    Shared::of_ptr(p.ptr())
}

/// Our own type behind the program's `ITypeInfo`.
pub fn own_info(p: GuestPtr<ITypeInfo>) -> Option<Shared<Info>> {
    let p = p.query::<ITypeInfo2>().ok()?;
    Shared::of_ptr(p.ptr())
}

/// `l`'s interface for the program.
pub fn lib_com(l: Shared<Lib>) -> Com<ITypeLib> {
    l.into_com::<ITypeLib2>().into_base()
}

// ------------------------------------------------------------ types

/// `ITypeInfo2`, its `ITypeComp`, and `ICreateTypeInfo2`: one type of a
/// library.
pub struct Info {
    pub lib: Shared<Lib>,
    pub key: u32,
    /// The `TKIND_INTERFACE` side of a dual interface, not the
    /// `TKIND_DISPATCH` one.
    pub partner: bool,
}

impl Class for Info {
    type Heads = [Ptr; 3];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 3] {
        Info::tables()
    }
    fn find(&self, iid: &Guid) -> Option<usize> {
        Info::place(iid, self.lib.is_made())
    }
}

/// The type of a library that `f` finds.
pub fn find_type(lib: &Shared<Lib>, f: impl FnOnce(&Open) -> Option<usize>) -> Result<Option<Shared<Info>>, u32> {
    // Its place and its number at one time: another type may go meanwhile.
    let key = lib.read(|l| f(l).filter(|&i| i < l.types.len()).map(|i| l.key(i)));
    key.map(|key| Info::new(lib, key)).transpose()
}

/// The type at `i` of a library.
pub fn info(lib: &Shared<Lib>, i: usize) -> Result<Shared<Info>, u32> {
    find_type(lib, |_| Some(i))?.ok_or(hr::TYPE_E_ELEMENTNOTFOUND)
}

/// `IDispatch` of the standard library.
pub fn dispatch() -> Result<Shared<Info>, u32> {
    let i = find_type(&load::standard(Sizes::HERE)?, |l| l.types.iter().position(|t| t.guid == standard::DISPATCH))?;
    i.ok_or(hr::TYPE_E_ELEMENTNOTFOUND)
}

/// An `HREFTYPE`: which type, seen from the type at the end of so many steps
/// to a base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// A type of the library itself, by its number.
    Own(u32),
    Import(u32),
    /// `IDispatch`, when the library names none.
    Dispatch,
    /// The other side of a dual interface.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Href {
    pub which: Which,
    /// The interface side of a dual one.
    pub partner: bool,
    pub depth: u32,
}

const NUMBER: u32 = (1 << 22) - 1;

impl Href {
    pub fn word(self) -> u32 {
        let (kind, n) = match self.which {
            Which::Own(n) => (0, n),
            Which::Import(n) => (1, n),
            Which::Dispatch => (2, 0),
            Which::Other => (2, 1),
        };
        kind | u32::from(self.partner) << 2 | (n & NUMBER) << 3 | self.depth << 25
    }

    pub fn of(w: u32) -> Option<Href> {
        let n = w >> 3 & NUMBER;
        let which = match (w & 3, n) {
            (0, n) => Which::Own(n),
            (1, n) => Which::Import(n),
            (2, 0) => Which::Dispatch,
            (2, 1) => Which::Other,
            _ => return None,
        };
        (w >> 31 == 0).then_some(Href { which, partner: w & 4 != 0, depth: w >> 25 })
    }

    pub fn to(l: &Open, t: Target, partner: bool, depth: u32) -> Href {
        Href { which: l.which(t), partner, depth }
    }
}

/// What a type shows: the interfaces its functions are in, itself first.
pub struct View {
    pub chain: Vector<Shared<Info>>,
    /// All of them as one `IDispatch::Invoke` has them; or only the first's.
    pub flat: bool,
}

impl View {
    fn shown(&self) -> &[Shared<Info>] {
        if self.flat { &self.chain } else { &self.chain[..1] }
    }

    /// How many functions it shows.
    pub fn count(&self) -> Result<usize, u32> {
        self.shown().iter().try_fold(0, |n, i| Ok(n + i.read(|_, t| Ok(t.funcs.len()))?))
    }

    /// What `f` makes of function `n` of it, and of where in the chain that is. It
    /// is found and looked at at one time: another thread may delete it.
    pub fn function<R>(&self, n: u32, f: impl FnOnce(usize, &Open, &Func) -> Result<R, u32>) -> Result<R, u32> {
        let (mut n, mut f) = (n as usize, Some(f));
        for (at, i) in self.shown().iter().enumerate().rev() {
            let r = i.read(|l, t| match t.funcs.get(n) {
                Some(here) => f.take().map(|f| f(at, l, here)).transpose(),
                None => {
                    n -= t.funcs.len();
                    Ok(None)
                }
            })?;
            if let Some(r) = r {
                return Ok(r);
            }
        }
        Err(hr::TYPE_E_ELEMENTNOTFOUND)
    }

    /// The first type of the chain for which `f` has something to say, and
    /// what it says.
    pub fn find<R>(
        &self,
        mut f: impl FnMut(&Open, &Type) -> Result<Option<R>, u32>,
    ) -> Result<Option<(usize, R)>, u32> {
        for (at, i) in self.chain.iter().enumerate() {
            if let Some(r) = i.read(&mut f)? {
                return Ok(Some((at, r)));
            }
        }
        Ok(None)
    }
}

impl Info {
    pub fn new(lib: &Shared<Lib>, key: u32) -> Result<Shared<Info>, u32> {
        new(Info { lib: lib.clone(), key, partner: false })
    }

    /// Look at the type and its library, on [`Lib::read`]'s terms.
    pub fn read<R>(&self, f: impl FnOnce(&Open, &Type) -> Result<R, u32>) -> Result<R, u32> {
        self.lib.read(|l| {
            let i = l.index(self.key).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
            f(l, &l.types[i])
        })
    }

    /// Its `TYPEKIND`, and whether it is the `TKIND_DISPATCH` side of a dual
    /// interface or of one that was declared.
    pub fn kind(&self) -> Result<u8, u32> {
        self.read(|_, t| Ok(self.kind_of(t)))
    }

    fn kind_of(&self, t: &Type) -> u8 {
        if self.partner { kind::INTERFACE } else { t.kind }
    }

    /// What this type's library names, the interface side of a dual one if it is to
    /// be.
    fn follow(&self, which: Which, partner: bool) -> Result<Shared<Info>, u32> {
        let to = match which {
            Which::Own(key) => {
                self.lib.read(|l| l.index(key)).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
                Info::new(&self.lib, key)?
            }
            Which::Import(n) => self.lib.link(n as usize)?,
            Which::Dispatch => return dispatch(),
            Which::Other => return new(Info { lib: self.lib.clone(), key: self.key, partner: !self.partner }),
        };
        if partner { to.other_side() } else { Ok(to) }
    }

    /// The type once more: a type is what it says, not its object.
    fn again(&self) -> Result<Shared<Info>, u32> {
        new(Info { lib: self.lib.clone(), key: self.key, partner: self.partner })
    }

    /// The type as its own library's types know it.
    pub fn itself(&self) -> u32 {
        Href { which: Which::Own(self.key), partner: false, depth: 0 }.word()
    }

    /// The interface side, if it has two.
    fn other_side(&self) -> Result<Shared<Info>, u32> {
        let partner = self.read(|_, t| Ok(t.dual()))?;
        new(Info { lib: self.lib.clone(), key: self.key, partner })
    }

    /// The interface it derives from. For a dispinterface that was declared
    /// with an interface's name, that interface.
    fn base(&self) -> Result<Option<Shared<Info>>, u32> {
        let base = self.read(|l, t| {
            let at = |i: usize| t.bases.get(i).map(|b| l.which(b.target));
            Ok(match t.kind {
                kind::INTERFACE => at(0),
                kind::DISPATCH if t.dual() => at(0).or(Some(Which::Dispatch)),
                kind::DISPATCH => at(1),
                _ => None,
            })
        })?;
        base.map(|b| self.follow(b, true)).transpose()
    }

    pub fn view(&self) -> Result<View, u32> {
        let mut chain = Vector::new_in(HEAP);
        push(&mut chain, self.again()?)?;
        while let Some(b) = chain[chain.len() - 1].base()? {
            if chain.len() > DEEPEST {
                return Err(hr::TYPE_E_CIRCULARTYPE);
            }
            push(&mut chain, b)?;
        }
        let flat = !self.partner && self.kind()? == kind::DISPATCH && chain.len() > 1;
        Ok(View { chain, flat })
    }

    /// `GetRefTypeInfo`.
    pub fn resolve(&self, h: u32) -> Result<Shared<Info>, u32> {
        let h = Href::of(h).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
        let mut from = self.again()?;
        for _ in 0..h.depth {
            from = from.base()?.ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
        }
        from.follow(h.which, h.partner)
    }
}

/// `t`'s interface for the program.
pub fn as_com(t: Shared<Info>) -> Com<ITypeInfo> {
    t.into_com::<ITypeInfo2>().into_base()
}

// ------------------------------------------------------------ texts

/// The ANSI code page of a library's locale, in which its names are kept.
pub struct Page;

fn code_page(lcid: u32) -> u32 {
    const LOCALE_IDEFAULTANSICODEPAGE: u32 = 0x1004;
    const LOCALE_RETURN_NUMBER: u32 = 0x2000_0000;
    const WESTERN: u32 = 1252;
    let mut n = 0u32;
    let got =
        k::GetLocaleInfoW(lcid, LOCALE_IDEFAULTANSICODEPAGE | LOCALE_RETURN_NUMBER, GuestPtr::of(&mut n).cast(), 2);
    if got == 0 || n == 0 { WESTERN } else { n }
}

impl CodePage<ProcessHeap> for Page {
    fn wide(&self, lcid: u32, b: &[u8]) -> Result<Vector<u16>, u32> {
        let mut v = Vector::new_in(HEAP);
        v.try_reserve_exact(b.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
        if b.is_ascii() {
            v.extend(b.iter().map(|&b| u16::from(b)));
            return Ok(v);
        }
        v.resize(b.len(), 0);
        let n = i32::try_from(b.len()).map_err(|_| hr::TYPE_E_INVDATAREAD)?;
        let got = k::MultiByteToWideChar(code_page(lcid), 0, start_of(b), n, start_of_mut(&mut v), n);
        if got <= 0 {
            return Err(hr::TYPE_E_UNKNOWNLCID);
        }
        v.truncate(got as usize);
        Ok(v)
    }

    fn narrow(&self, lcid: u32, t: &[u16]) -> Result<Vector<u8>, u32> {
        let mut v = Vector::new_in(HEAP);
        if t.iter().all(|&c| c < 0x80) {
            v.try_reserve_exact(t.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
            v.extend(t.iter().map(|&c| c as u8));
            return Ok(v);
        }
        let size = i32::try_from(t.len()).ok().and_then(|n| n.checked_mul(4)).ok_or(hr::TYPE_E_SIZETOOBIG)?;
        v.try_reserve_exact(size as usize).map_err(|_| hr::E_OUTOFMEMORY)?;
        v.resize(size as usize, 0);
        let (from, to, none) = (start_of(t), start_of_mut(&mut v), GuestPtr::null());
        let got = k::WideCharToMultiByte(code_page(lcid), 0, from, size / 4, to, size, none, GuestPtr::null());
        if got <= 0 {
            return Err(hr::TYPE_E_UNKNOWNLCID);
        }
        v.truncate(got as usize);
        Ok(v)
    }
}

/// Whether two names are the same: neither case, width nor the kind of kana
/// matters ([MS-OAUT] 2.2.50).
pub fn same(lcid: u32, a: &[u16], b: &[u16]) -> bool {
    const IGNORE: u32 = 0x1 | 0x1_0000 | 0x2_0000;
    const EQUAL: i32 = 2;
    let ascii = |s: &[u16]| s.iter().all(|&c| c < 0x80);
    if ascii(a) && ascii(b) {
        let low = |c: &u16| (*c as u8).to_ascii_lowercase();
        return a.len() == b.len() && a.iter().map(low).eq(b.iter().map(low));
    }
    let (Ok(an), Ok(bn)) = (i32::try_from(a.len()), i32::try_from(b.len())) else { return false };
    k::CompareStringW(lcid, IGNORE, start_of(a), an, start_of(b), bn) == EQUAL
}

/// A text for the program, or NULL.
pub fn bstr(s: Option<&[u16]>) -> Result<Option<Bstr>, u32> {
    s.map(Bstr::new).transpose()
}

/// Give a text to the program, if it wants it.
pub fn give(out: GuestPtr<GuestPtr<BStr>>, s: Option<Bstr>) {
    if !out.is_null() {
        out.write(s.map_or(GuestPtr::null(), Bstr::into_raw));
    }
}

/// Give a value to the program, if it wants it.
pub fn put<T: Pod>(out: GuestPtr<T>, v: T) {
    if !out.is_null() {
        out.write(v);
    }
}

/// Find a bad address of an out-parameter that may be NULL, before there is
/// something that a crash would lose.
pub fn ready<T>(out: GuestPtr<T>) {
    if !out.is_null() {
        touch(out);
    }
}

/// Clear the program's out-parameter, NULL until there is something to give;
/// without one the argument is wrong (Learn).
pub fn wanted<T>(out: GuestPtr<GuestPtr<T>>) -> Result<(), u32> {
    there(out)?.write(GuestPtr::null());
    Ok(())
}

/// A pointer that must be there.
pub fn there<T>(p: GuestPtr<T>) -> Result<GuestPtr<T>, u32> {
    if p.is_null() { Err(hr::E_INVALIDARG) } else { Ok(p) }
}

/// The program's text, which must be there.
pub fn text(p: GuestPtr<u16>) -> Result<Vector<u16>, u32> {
    read_text(there(p)?)
}

/// Whether two names of files, or of what the system names, are the same: only the
/// letters' case does not matter, as for the file system itself.
pub fn same_file(a: &[u16], b: &[u16]) -> bool {
    const EQUAL: i32 = 2;
    let (Ok(an), Ok(bn)) = (i32::try_from(a.len()), i32::try_from(b.len())) else { return false };
    k::CompareStringOrdinal(start_of(a), an, start_of(b), bn, 1) == EQUAL
}
