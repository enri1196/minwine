//! Type libraries (P15, D1321): what one says, as [`Library`]; the file it is
//! in, read by [`msft`] and written by [`write`]; and what the layout of its
//! types is ([`layout`]).
//!
//! The format of the files ("MSFT") has no specification. What is here comes
//! from the files that Windows' `ICreateTypeLib2` and midl made of descriptions
//! of ours in native run r2 (D1321). A file comes from anywhere: every offset,
//! length and count is checked before it is followed, and there are no walks
//! without a bound.

pub mod layout;
pub mod msft;
pub mod standard;
pub mod write;

use alloc::vec::Vec;
use core::alloc::Allocator;

use com::hr;
use com::variant::Val;

/// An allocator each collection can clone.
pub trait Alloc: Allocator + Clone {}
impl<T: Allocator + Clone> Alloc for T {}

pub type Result<T> = core::result::Result<T, u32>;
/// UTF-16 text.
pub type Text<A> = Vec<u16, A>;
pub type Guid = [u8; 16];

pub fn push<T, A: Alloc>(v: &mut Vec<T, A>, t: T) -> Result<()> {
    v.try_reserve(1).map_err(|_| hr::E_OUTOFMEMORY)?;
    v.push(t);
    Ok(())
}

pub fn append<T: Copy, A: Alloc>(v: &mut Vec<T, A>, t: &[T]) -> Result<()> {
    v.try_reserve(t.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
    v.extend_from_slice(t);
    Ok(())
}

pub fn copied<T: Copy, A: Alloc>(a: &A, t: &[T]) -> Result<Vec<T, A>> {
    let mut v = Vec::new_in(a.clone());
    append(&mut v, t)?;
    Ok(v)
}

/// `TYPEKIND`.
pub mod kind {
    pub const ENUM: u8 = 0;
    pub const RECORD: u8 = 1;
    pub const MODULE: u8 = 2;
    pub const INTERFACE: u8 = 3;
    pub const DISPATCH: u8 = 4;
    pub const COCLASS: u8 = 5;
    pub const ALIAS: u8 = 6;
    pub const UNION: u8 = 7;
}

/// `VARENUM` values that only types have.
pub mod ty {
    pub const VOID: u16 = 24;
    pub const HRESULT: u16 = 25;
    pub const PTR: u16 = 26;
    pub const SAFEARRAY: u16 = 27;
    pub const CARRAY: u16 = 28;
    pub const USERDEFINED: u16 = 29;
    pub const LPSTR: u16 = 30;
    pub const LPWSTR: u16 = 31;
}

/// `TYPEFLAGS`, those that mean something here.
pub mod flag {
    pub const DUAL: u16 = 0x40;
    pub const OLEAUTOMATION: u16 = 0x100;
    pub const RESTRICTED: u16 = 0x200;
    pub const REPLACEABLE: u16 = 0x800;
    pub const DISPATCHABLE: u16 = 0x1000;
}

/// `PARAMFLAGS`.
pub mod param {
    pub const LCID: u16 = 4;
    pub const RETVAL: u16 = 8;
    pub const OPT: u16 = 0x10;
    pub const HAS_DEFAULT: u16 = 0x20;
    pub const HAS_CUSTOM: u16 = 0x40;
}

/// `FUNCKIND` and `VARKIND`.
pub const FUNC_DISPATCH: u8 = 4;
pub const VAR_CONST: u8 = 2;
pub const VAR_DISPATCH: u8 = 3;

/// The sign of a negative `DECIMAL`.
const DECIMAL_NEG: u8 = 0x80;

/// Text about something, and where help on it is.
#[derive(Clone, Debug)]
pub struct Doc<A: Alloc> {
    pub text: Option<Text<A>>,
    pub context: u32,
    /// The text's number in the library's help string DLL.
    pub string: u32,
}
impl<A: Alloc> Doc<A> {
    pub const NONE: Doc<A> = Doc { text: None, context: 0, string: 0 };
}

/// A constant, a default or custom data.
#[derive(Clone, Debug)]
pub enum Const<A: Alloc> {
    Val(Val),
    Text(Text<A>),
    /// A `BSTR` that is NULL.
    NoText,
}

#[derive(Clone, Debug)]
pub struct Custom<A: Alloc> {
    pub guid: Guid,
    pub value: Const<A>,
}

/// A type that another one names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// By its index in the same library.
    Own(usize),
    /// By its index in [`Library::imports`].
    Import(usize),
}

/// A `TYPEDESC` without its last: what is around it, from the outside in.
#[derive(Clone, Debug)]
pub enum Layer<A: Alloc> {
    Ptr,
    SafeArray,
    /// The count and the lower bound of each dimension.
    Array(Vec<(u32, i32), A>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaf {
    /// A `VARTYPE` that has nothing inside.
    Simple(u16),
    Ref(Target),
}

/// A type: `**Name`, `SAFEARRAY(BSTR)`, `int[3]`.
#[derive(Clone, Debug)]
pub struct Shape<A: Alloc> {
    pub layers: Vec<Layer<A>, A>,
    pub leaf: Leaf,
}
impl<A: Alloc> Shape<A> {
    pub fn simple(a: &A, vt: u16) -> Self {
        Shape { layers: Vec::new_in(a.clone()), leaf: Leaf::Simple(vt) }
    }
}

/// How many layers a type may have.
pub const DEEPEST: usize = 32;

#[derive(Clone, Debug)]
pub struct Param<A: Alloc> {
    pub name: Option<Text<A>>,
    pub shape: Shape<A>,
    pub flags: u16,
    pub default: Option<Const<A>>,
    pub custom: Vec<Custom<A>, A>,
}

/// Where a module's function is in its DLL.
#[derive(Clone, Debug)]
pub enum Entry<A: Alloc> {
    Name(Text<A>),
    Ordinal(u16),
}

#[derive(Clone, Debug)]
pub struct Func<A: Alloc> {
    pub name: Option<Text<A>>,
    pub id: i32,
    /// `FUNCKIND`, `INVOKEKIND` and `CALLCONV`.
    pub kind: u8,
    pub invoke: u8,
    pub conv: u8,
    pub flags: u16,
    /// Its place in the vtable, from 0.
    pub slot: u16,
    /// The place is its maker's, not the layout's to give.
    pub placed: bool,
    pub optional: i16,
    pub result: Shape<A>,
    pub params: Vec<Param<A>, A>,
    pub doc: Doc<A>,
    pub entry: Option<Entry<A>>,
    pub custom: Vec<Custom<A>, A>,
}

#[derive(Clone, Debug)]
pub enum Place<A: Alloc> {
    /// A field's offset.
    At(u32),
    Is(Const<A>),
}

#[derive(Clone, Debug)]
pub struct Var<A: Alloc> {
    pub name: Option<Text<A>>,
    pub id: i32,
    /// `VARKIND`.
    pub kind: u8,
    pub flags: u16,
    pub shape: Shape<A>,
    pub place: Place<A>,
    pub doc: Doc<A>,
    pub custom: Vec<Custom<A>, A>,
}

/// A base interface, or an interface of a class.
#[derive(Clone, Debug)]
pub struct Base<A: Alloc> {
    pub target: Target,
    /// `IMPLTYPEFLAGS`.
    pub flags: u32,
    pub custom: Vec<Custom<A>, A>,
}

#[derive(Clone, Debug)]
pub struct Type<A: Alloc> {
    pub name: Text<A>,
    pub guid: Guid,
    /// `TYPEKIND`: an interface that is dual is a [`kind::DISPATCH`].
    pub kind: u8,
    pub flags: u16,
    pub version: [u16; 2],
    pub doc: Doc<A>,
    pub custom: Vec<Custom<A>, A>,
    pub funcs: Vec<Func<A>, A>,
    pub vars: Vec<Var<A>, A>,
    pub bases: Vec<Base<A>, A>,
    pub alias: Option<Shape<A>>,
    /// A module's DLL.
    pub dll: Option<Text<A>>,
    pub size: u32,
    pub align: u16,
    /// What `SetAlignment` said, on how much its fields are aligned at most:
    /// 4 when nobody says it, whatever the system (native run r2). That 0 is no
    /// limit is inferred.
    pub pack: u16,
    /// The sizes and offsets are those of pointers of the other size: they are
    /// what the file says, and nothing in memory has them.
    pub other_width: bool,
    /// How many functions its vtable has, inherited ones included.
    pub slots: u16,
    /// Of an interface: how many it derives from, and how many functions they
    /// have.
    pub depth: u16,
    pub inherited: u16,
}

impl<A: Alloc> Type<A> {
    pub fn new(a: &A, name: Text<A>, kind: u8) -> Self {
        Type {
            name,
            guid: [0; 16],
            kind,
            flags: 0,
            version: [0; 2],
            doc: Doc::NONE,
            custom: Vec::new_in(a.clone()),
            funcs: Vec::new_in(a.clone()),
            vars: Vec::new_in(a.clone()),
            bases: Vec::new_in(a.clone()),
            alias: None,
            dll: None,
            size: 0,
            align: 0,
            pack: 4,
            other_width: false,
            slots: 0,
            depth: 0,
            inherited: 0,
        }
    }
    pub fn dual(&self) -> bool {
        self.flags & flag::DUAL != 0 && self.kind == kind::DISPATCH
    }
}

/// Which type of another library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Guid(Guid),
    Index(u32),
}

#[derive(Clone, Debug)]
pub struct Import<A: Alloc> {
    pub library: Guid,
    pub lcid: u32,
    pub version: [u16; 2],
    pub file: Text<A>,
    pub kind: u8,
    pub pick: Pick,
}

#[derive(Clone, Debug)]
pub struct Library<A: Alloc> {
    pub name: Option<Text<A>>,
    pub guid: Guid,
    pub lcid: u32,
    /// `SYSKIND`.
    pub system: u8,
    pub flags: u16,
    pub version: [u16; 2],
    pub doc: Doc<A>,
    pub help_file: Option<Text<A>>,
    pub help_dll: Option<Text<A>>,
    pub custom: Vec<Custom<A>, A>,
    pub types: Vec<Type<A>, A>,
    pub imports: Vec<Import<A>, A>,
}

/// `SYS_WIN64`.
pub const WIN64: u8 = 3;

impl<A: Alloc> Library<A> {
    pub fn new(a: &A, system: u8) -> Self {
        Library {
            name: None,
            guid: [0; 16],
            lcid: 0,
            system,
            flags: 0,
            version: [0; 2],
            doc: Doc::NONE,
            help_file: None,
            help_dll: None,
            custom: Vec::new_in(a.clone()),
            types: Vec::new_in(a.clone()),
            imports: Vec::new_in(a.clone()),
        }
    }
    /// The size of a pointer of the system it is for.
    pub fn pointer(&self) -> u32 {
        if self.system == WIN64 { 8 } else { 4 }
    }
}

/// The library's code page: what the names in a file are in.
pub trait CodePage<A: Alloc> {
    fn wide(&self, lcid: u32, b: &[u8]) -> Result<Text<A>>;
    fn narrow(&self, lcid: u32, t: &[u16]) -> Result<Vec<u8, A>>;
}

/// Two names, as type libraries compare them.
pub fn same_name(a: &[u16], b: &[u16]) -> bool {
    let up = |c: &u16| char::from_u32((*c).into()).map_or(u32::from(*c), |c| one_upper(c).into());
    a.len() == b.len() && a.iter().map(up).eq(b.iter().map(up))
}

fn one_upper(c: char) -> char {
    let mut up = c.to_uppercase();
    match (up.next(), up.next()) {
        (Some(u), None) => u,
        _ => c,
    }
}
