//! Type libraries: a file that a compiler made, files we write, and files
//! that are not right.

use std::alloc::System;
use std::string::String;
use std::vec::Vec;

use com::hr;
use com::variant::{Val, vt};

use crate::typelib::layout::{DISPATCH, Known, NO_ID, lay_out};
use crate::typelib::{
    Base, CodePage, Const, Custom, Doc, Entry, Func, Import, Layer, Leaf, Library, Param, Pick, Place, Result, Shape, Target, Text,
    Type, VAR_CONST, Var, WIN64, flag, kind, msft, param, ty, write,
};

const SHOP: &[u8] = include_bytes!("typelib/fixtures/shop.tlb");

struct Latin;
impl CodePage<System> for Latin {
    fn wide(&self, _: u32, b: &[u8]) -> Result<Text<System>> {
        let mut v = Vec::new_in(System);
        v.extend(b.iter().map(|&b| u16::from(b)));
        Ok(v)
    }
    fn narrow(&self, _: u32, t: &[u16]) -> Result<Vec<u8, System>> {
        let mut v = Vec::new_in(System);
        v.extend(t.iter().map(|&c| u8::try_from(c).unwrap_or(b'?')));
        Ok(v)
    }
}

/// The types have no `==`: the allocator has none.
macro_rules! same {
    ($a:expr, $b:expr $(, $m:literal)?) => {
        assert_eq!(std::format!("{:?}", $a), std::format!("{:?}", $b) $(, $m)?)
    };
}

fn read(b: &[u8]) -> Result<Library<System>> {
    msft::read(&System, &Latin, b)
}
fn save(l: &Library<System>) -> Vec<u8, System> {
    write::write(&System, &Latin, l).unwrap()
}
fn w(s: &str) -> Text<System> {
    list(s.encode_utf16())
}
fn list<T>(i: impl IntoIterator<Item = T>) -> Vec<T, System> {
    let mut v = Vec::new_in(System);
    v.extend(i);
    v
}
fn s(t: &[u16]) -> String {
    String::from_utf16_lossy(t)
}
fn int(n: i32) -> Const<System> {
    Const::Val(Val::Int(n.into(), vt::I4))
}
fn guid(n: u8) -> [u8; 16] {
    [n, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]
}
fn plain(t: u16) -> Shape<System> {
    Shape::simple(&System, t)
}
fn over(layers: impl IntoIterator<Item = Layer<System>>, leaf: Leaf) -> Shape<System> {
    Shape { layers: list(layers), leaf }
}
fn new(name: &str, kind: u8) -> Type<System> {
    Type::new(&System, w(name), kind)
}
fn field(name: &str, shape: Shape<System>) -> Var<System> {
    Var {
        name: Some(w(name)),
        id: NO_ID,
        kind: 0,
        flags: 0,
        shape,
        place: Place::At(0),
        doc: Doc::NONE,
        custom: list([]),
    }
}
fn method(name: &str, params: impl IntoIterator<Item = Param<System>>) -> Func<System> {
    Func {
        name: Some(w(name)),
        id: NO_ID,
        kind: 1,
        invoke: 1,
        conv: 4,
        flags: 0,
        slot: 0,
        optional: 0,
        result: plain(ty::HRESULT),
        params: list(params),
        doc: Doc::NONE,
        entry: None,
        custom: list([]),
    }
}
fn arg(name: &str, shape: Shape<System>, flags: u16) -> Param<System> {
    Param { name: Some(w(name)), shape, flags, default: None, custom: list([]) }
}

#[test]
fn a_compiler_s_file() {
    let l = read(SHOP).unwrap();
    same!((s(l.name.as_ref().unwrap()).as_str(), l.lcid, l.system, l.version), ("Shop", 0x409, WIN64, [2, 7]));
    same!((s(l.doc.text.as_ref().unwrap()).as_str(), l.doc.context), ("A shop", 0x44));
    same!(l.custom[0].value, Const::Text(w("made by hand")));
    let names: Vec<_> = l.types.iter().map(|t| (s(&t.name), t.kind)).collect();
    let want = [
        ("Price", kind::ENUM),
        ("Item", kind::RECORD),
        ("Cost", kind::ALIAS),
        ("ISeller", kind::INTERFACE),
        ("IShelf", kind::DISPATCH),
        ("DShelfEvents", kind::DISPATCH),
        ("Till", kind::MODULE),
        ("Shelf", kind::COCLASS),
    ];
    same!(names.len(), want.len());
    for ((name, k), want) in names.iter().zip(want) {
        same!((name.as_str(), *k), want);
    }
    let t = &l.types;
    let values: Vec<_> = t[0].vars.iter().map(|v| v.place.clone()).collect();
    same!(values, [0, 5, 70000, -3].map(|n| Place::Is(int(n))));
    same!((t[1].size, t[1].align), (72, 8));
    same!(t[1].vars[2].shape, over([Layer::Array(list([(3, 0), (5, 0)]))], Leaf::Simple(vt::I2)));
    same!(t[1].vars[4].shape.leaf, Leaf::Ref(Target::Own(0)));
    same!(t[2].alias.as_ref().unwrap().leaf, Leaf::Ref(Target::Own(0)));
    let sell = &t[3].funcs[0];
    same!((sell.slot, sell.params.len(), t[3].slots, t[3].inherited), (3, 3, 5, 3));
    same!((s(sell.doc.text.as_ref().unwrap()).as_str(), sell.doc.context), ("One of them", 9));
    assert!(t[4].dual());
    let f = &t[4].funcs[2];
    same!((f.id, f.optional, f.slot, t[4].inherited), (6, 1, 9, 7));
    let defaults: Vec<_> = f.params.iter().map(|p| p.default.clone()).collect();
    same!(defaults, [None, Some(int(-3)), Some(Const::Text(w("left"))), None]);
    same!(f.custom[0].value, int(5));
    same!(t[4].funcs[3].optional, -1);
    same!((t[5].funcs[0].id, t[5].vars[0].id, t[5].vars[0].kind), (1, 2, 3));
    // The compiler wrote only the quote before the name.
    same!(t[6].funcs[0].entry, Some(Entry::Name(w("\""))));
    same!(t[6].funcs[1].entry, Some(Entry::<System>::Ordinal(17)));
    same!(s(t[6].dll.as_ref().unwrap()), "shop.dll");
    same!(t[7].bases.iter().map(|b| (b.target, b.flags)).collect::<Vec<_>>(), [
        (Target::Own(4), 1),
        (Target::Own(5), 3),
        (Target::Own(3), 0)
    ]);
    assert!(l.imports.iter().all(|i| s(&i.file) == "stdole2.tlb"));
}

/// Without the depth, which a file need not say.
fn known(mut l: Library<System>) -> Library<System> {
    l.types.iter_mut().for_each(|t| t.depth = 0);
    l
}

#[test]
fn what_is_written_reads_the_same() {
    let l = read(SHOP).unwrap();
    same!(read(&save(&l)).unwrap(), l);
    let l = everything();
    let b = save(&l);
    same!(read(&b).unwrap(), known(l));
}

fn everything() -> Library<System> {
    let mut l = Library::new(&System, WIN64);
    l.name = Some(w("All"));
    l.guid = guid(1);
    l.lcid = 0x407;
    l.version = [3, 14];
    l.flags = 4;
    l.doc = Doc { text: Some(w("Größe")), context: 5, string: 6 };
    l.help_file = Some(w("all.hlp"));
    l.help_dll = Some(w("all.dll"));
    l.custom = list([
        Custom { guid: guid(2), value: Const::Val(Val::R8(2.5)) },
        Custom { guid: guid(3), value: Const::Val(Val::Cy(-7)) },
        Custom { guid: guid(4), value: Const::Val(Val::Bool(-1)) },
        Custom { guid: guid(5), value: Const::Val(Val::Int(-2, vt::I2)) },
        Custom { guid: guid(6), value: Const::Text(w("")) },
    ]);
    let base = |g, n| Import {
        library: guid(9),
        lcid: 0,
        version: [2, 0],
        file: w("other.tlb"),
        kind: n,
        pick: g,
    };
    l.imports = list([base(Pick::Guid(guid(10)), 3), base(Pick::Index(4), 1)]);
    let mut e = new("Colour", kind::ENUM);
    let mut red = field("Red", plain(vt::I4));
    red.kind = VAR_CONST;
    red.place = Place::Is(int(-1));
    red.doc = Doc { text: Some(w("not green")), context: 0, string: 0x77 };
    red.custom = list([Custom { guid: guid(2), value: int(1 << 26) }]);
    e.vars.push(red);
    l.types.push(e);
    let mut r = new("Rec", kind::RECORD);
    r.vars.push(field("a", over([Layer::SafeArray, Layer::Ptr], Leaf::Simple(vt::BSTR))));
    r.vars.push(field("b", over([Layer::Array(list([(2, -1), (3, 7)])), Layer::Ptr], Leaf::Ref(Target::Import(1)))));
    l.types.push(r);
    let mut i = new("IFace", kind::INTERFACE);
    i.guid = guid(20);
    i.flags = flag::OLEAUTOMATION;
    i.bases.push(Base { target: Target::Import(0), flags: 0, custom: list([]) });
    let mut p = arg("n", plain(vt::I4), 1 | param::OPT | param::HAS_DEFAULT);
    p.default = Some(int(9));
    p.custom = list([Custom { guid: guid(3), value: int(3) }]);
    let mut m = method("Do", [arg("rec", over([Layer::Ptr], Leaf::Ref(Target::Own(1))), 1), p]);
    m.doc.string = 8;
    m.custom = list([Custom { guid: guid(4), value: Const::Text(w("odd")) }]);
    i.funcs.push(m);
    i.funcs.push(method("Undo", []));
    l.types.push(i);
    for i in 0..3 {
        lay_out(&System, &mut l, i, &[Known { slots: 5, depth: 2, ..DISPATCH }, Known { size: 6, align: 2, ..DISPATCH }]).unwrap();
    }
    l
}

#[test]
fn layouts() {
    let l = everything();
    let (r, i) = (&l.types[1], &l.types[2]);
    same!((r.size, r.align, r.vars[1].place.clone()), (56, 8, Place::<System>::At(8)));
    same!((i.slots, i.inherited, i.depth, i.funcs[1].slot), (7, 5, 3, 6));
    same!((i.funcs[1].id, r.vars[1].id), (0x6003_0001, 0x4000_0001));

    let mut l = Library::new(&System, 1);
    let mut u = new("U", kind::UNION);
    u.vars.extend([field("a", plain(vt::UI1)), field("b", plain(vt::R8)), field("c", plain(vt::VARIANT))]);
    let mut r = new("R", kind::RECORD);
    r.align = 4;
    r.vars.extend([field("a", plain(vt::UI1)), field("b", over([], Leaf::Ref(Target::Own(0)))), field("c", plain(vt::BSTR))]);
    l.types.extend([u, r]);
    lay_out(&System, &mut l, 1, &[]).unwrap();
    same!((l.types[0].size, l.types[0].align), (16, 8));
    same!((l.types[1].size, l.types[1].align, l.types[1].vars[2].place.clone()), (24, 4, Place::<System>::At(20)));

    // One in itself, one too large, one that has nothing.
    let bad = |shape| {
        let mut l = Library::new(&System, 1);
        let mut r = new("R", kind::RECORD);
        r.vars.push(field("a", shape));
        l.types.push(r);
        lay_out(&System, &mut l, 0, &[]).unwrap_err()
    };
    same!(bad(over([], Leaf::Ref(Target::Own(0)))), hr::TYPE_E_CIRCULARTYPE);
    same!(bad(over([Layer::Array(list([(1 << 20, 0), (1 << 20, 0)]))], Leaf::Simple(vt::I2))), hr::TYPE_E_SIZETOOBIG);
    same!(bad(over([], Leaf::Ref(Target::Own(1)))), hr::TYPE_E_UNDEFINEDTYPE);
    same!(bad(over([], Leaf::Ref(Target::Import(0)))), hr::TYPE_E_UNDEFINEDTYPE);
    same!(bad(plain(ty::VOID)), hr::TYPE_E_UNDEFINEDTYPE);
}

#[test]
fn files_that_are_not_right() {
    same!(read(b"").unwrap_err(), hr::TYPE_E_CANTLOADLIBRARY);
    same!(read(b"MZ\0\0 and more").unwrap_err(), hr::TYPE_E_CANTLOADLIBRARY);
    same!(read(b"SLTG and more").unwrap_err(), hr::TYPE_E_UNSUPFORMAT);
    for n in 4..SHOP.len() {
        same!(read(&SHOP[..n]).unwrap_err(), hr::TYPE_E_INVDATAREAD, "cut at {n}");
    }
    // Every word replaced: whatever comes out, it is written and read again.
    let files = [SHOP.to_vec(), save(&everything()).to_vec()];
    for file in files {
        for at in (4..file.len() - 3).step_by(4) {
            for v in [0u32, 1, 2, 0x64, 0x7F, 0xFFFF, 0x8000_0000, 0x7FFF_FFFF, u32::MAX, at as u32] {
                let mut b = file.clone();
                b[at..at + 4].copy_from_slice(&v.to_le_bytes());
                if let Ok(l) = read(&b) {
                    let _ = write::write(&System, &Latin, &l).map(|b| read(&b));
                }
            }
        }
    }
}

#[test]
fn a_small_file_stays_a_small_library() {
    // Custom data that is its own next: at the end of a file without types.
    let mut l = Library::new(&System, WIN64);
    l.custom.push(Custom { guid: guid(1), value: int(1) });
    let mut b = save(&l);
    assert!(read(&b).is_ok());
    let n = b.len();
    assert_eq!(b[n - 4..], [0xFF; 4]);
    b[n - 4..].copy_from_slice(&[0; 4]);
    assert_eq!(read(&b).unwrap_err(), hr::TYPE_E_INVDATAREAD);
}

#[cfg(test)]
#[test]
#[ignore = "writes the files that other readers are given"]
fn files_for_others() {
    let to = std::env::var("TYPELIB_OUT").unwrap();
    std::fs::write(std::format!("{to}/ourshop.tlb"), save(&read(SHOP).unwrap())).unwrap();
    std::fs::write(std::format!("{to}/ourall.tlb"), save(&everything())).unwrap();
}
