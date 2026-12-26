//! Type libraries: a file put together by hand, files we write, and files
//! that are not right.

use std::alloc::System;
use std::string::String;
use std::vec::Vec;

use com::hr;
use com::variant::{Val, vt};

use crate::typelib::layout::{DISPATCH, Known, NO_ID, lay_out};
use crate::typelib::{
    Base, CodePage, Const, Custom, Doc, Entry, FUNC_DISPATCH, Func, Import, Layer, Leaf, Library, Param, Pick, Place,
    Result, Shape, Target, Text, Type, VAR_CONST, VAR_DISPATCH, Var, WIN64, flag, kind, msft, param, ty, write,
};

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

/// A file put together here, part by part, as D1321 describes them: words, and
/// texts filled up to the next word.
fn by_hand() -> Vec<u8> {
    const NO: u32 = u32::MAX;
    // A number or a simple type in the word itself.
    let number = |t: u16, v: u32| 0x8000_0000 | u32::from(t) << 26 | v;
    let simple = |t: u16| 0x8000_0000 | u32::from(t) << 16 | u32::from(t);
    let bytes = |w: &[u32]| w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
    let filled = |mut b: Vec<u8>| {
        b.resize(b.len().next_multiple_of(4), 0x57);
        b
    };
    let named = |s: &str| [bytes(&[NO, NO, s.len() as u32]), filled(s.into())].concat();
    let said = |s: &str| filled([&(s.len() as u16).to_le_bytes(), s.as_bytes()].concat());

    // Offsets: 0 Hand, 16 Shade, 36 Dark, 52 Deep, 68 IHand, 88 Wave, 104 times, 124 n.
    let names = ["Hand", "Shade", "Dark", "Deep", "IHand", "Wave", "times", "n"].map(named).concat();
    // 0 for the library, 12 for the method.
    let strings = [said("Two types"), said("It waves")].concat();
    // Each GUID with its owner and the next in its bucket.
    let guids = [&guid(1)[..], &bytes(&[NO, NO]), &guid(2), &bytes(&[100, NO])].concat();
    // `long *`.
    let shapes = bytes(&[26 | 0x4003 << 16, simple(vt::I4)]);
    // 70000000, which has more than 26 bits: its type and its bytes; a text.
    let values = [
        filled([&vt::I4.to_le_bytes()[..], &70_000_000u32.to_le_bytes()].concat()),
        filled([&vt::BSTR.to_le_bytes()[..], &3u32.to_le_bytes(), b"abc"].concat()),
    ]
    .concat();
    // GUID, value, next.
    let custom = bytes(&[24, 8, NO]);

    let shade =
        [bytes(&[20, simple(vt::I4), 0, 2, number(vt::I4, 5)]), bytes(&[20 | 1 << 16, simple(vt::I4), 0, 2, 0])]
            .concat();
    let shade = [bytes(&[shade.len() as u32]), shade, bytes(&[0x4000_0000, 0x4000_0001, 36, 52, 0, 20])].concat();
    let wave = [
        // Its size; result, flags, place in the table, kinds with defaults, counts.
        bytes(&[64, simple(ty::HRESULT), 0, 24, 1 | 1 << 3 | 4 << 8 | 0x1000, 2]),
        // Help context and text; no defaults and one; type, name and flags of both.
        bytes(&[7, 12, NO, number(vt::I2, 0xFFFD), 0, 104, 1, simple(vt::I2), 124, 0x21]),
    ]
    .concat();
    let wave = [bytes(&[64]), wave, bytes(&[0x6000_0000, 88, 0])].concat();

    let head = 4 * (21 + 2 + 15 * 4);
    let parts = [(0, 200), (5, guids.len()), (7, names.len()), (8, strings.len()), (9, shapes.len())];
    let parts = [&parts[..], &[(11, values.len()), (12, custom.len())]].concat();
    let mut directory = [[NO, 0, NO, 0xF]; 15];
    let mut at = head;
    for (i, n) in parts {
        directory[i] = [at as u32, n as u32, NO, 0xF];
        at += n;
    }
    let types = [
        [
            &[0x20 | 4 << 6 | 4 << 11, at as u32, 0, 0, 3, 0, 2 << 16, 0, 0, 0, 0, NO, 0, 16, 0, NO, 0, 0, NO][..],
            &[0, 4, NO, 0, 0, NO],
        ]
        .concat(),
        [
            &[3 | 0x20 | 8 << 6 | 8 << 11 | 1 << 16, (at + shade.len()) as u32, 0, 0, 3, 0, 1, 0, 0, 0, 0][..],
            &[24, 0x100, 68, 1 | 5 << 16, NO, 0, 3, 0, 32 << 16, 8, NO, 0, 0, NO],
        ]
        .concat(),
    ]
    .concat();
    [
        b"MSFT".to_vec(),
        bytes(&[
            0x1_0002,
            0,
            0x409,
            0x409,
            0x43,
            1 | 2 << 16,
            8,
            2,
            0,
            0,
            0x44,
            8,
            32,
            0,
            NO,
            NO,
            32,
            128,
            NO,
            0,
            0,
            100,
        ]),
        bytes(directory.as_flattened()),
        bytes(&types),
        guids,
        names,
        strings,
        shapes,
        values,
        custom,
        shade,
        wave,
    ]
    .concat()
}

#[test]
fn a_file_made_by_hand() {
    let l = read(&by_hand()).unwrap();
    same!(
        (s(l.name.as_ref().unwrap()).as_str(), l.lcid, l.system, l.version, l.flags),
        ("Hand", 0x409, WIN64, [1, 2], 8)
    );
    same!((l.guid, s(l.doc.text.as_ref().unwrap()).as_str(), l.doc.context), (guid(1), "Two types", 0x44));
    let [shade, hand] = &l.types[..] else { panic!() };
    same!((s(&shade.name).as_str(), shade.kind, shade.size, shade.align), ("Shade", kind::ENUM, 4, 4));
    let values: Vec<_> = shade.vars.iter().map(|v| (s(v.name.as_ref().unwrap()), v.id, v.place.clone())).collect();
    same!(values, [("Dark", 0x4000_0000, Place::Is(int(5))), ("Deep", 0x4000_0001, Place::Is(int(70_000_000)))]);
    same!((s(&hand.name).as_str(), hand.kind, hand.guid, hand.version), ("IHand", kind::INTERFACE, guid(2), [1, 5]));
    same!((hand.flags, hand.slots, hand.inherited, hand.doc.context), (0x100, 4, 3, 3));
    same!(hand.custom, [Custom { guid: guid(2), value: Const::Text(w("abc")) }]);
    let [wave] = &hand.funcs[..] else { panic!() };
    same!((wave.id, wave.kind, wave.invoke, wave.conv, wave.slot), (0x6000_0000, 1, 1, 4, 3));
    same!((s(wave.doc.text.as_ref().unwrap()).as_str(), wave.doc.context), ("It waves", 7));
    same!(wave.result.leaf, Leaf::Simple(ty::HRESULT));
    same!(wave.params[0], arg("times", over([Layer::Ptr], Leaf::Simple(vt::I4)), 1));
    let mut n = arg("n", plain(vt::I2), 0x21);
    n.default = Some(Const::Val(Val::Int(-3, vt::I2)));
    same!(wave.params[1], n);
}

/// A library with something of every kind of type in it.
fn shop() -> Library<System> {
    let mut l = Library::new(&System, WIN64);
    (l.name, l.guid, l.lcid, l.version) = (Some(w("Shop")), guid(0x51), 0x409, [2, 7]);
    l.doc = Doc { text: Some(w("A shop")), context: 0x44, string: 0 };
    l.imports.push(Import {
        library: guid(0x30),
        lcid: 0,
        version: [2, 0],
        file: w("stdole2.tlb"),
        kind: 3,
        pick: Pick::Guid(com::guid::ole(0)),
    });
    let base = |target, flags| Base { target, flags, custom: list([]) };
    let own = |n| over([], Leaf::Ref(Target::Own(n)));
    let mut price = new("Price", kind::ENUM);
    for (name, v) in [("Free", 0), ("Cheap", 5), ("Dear", 70_000_000), ("Refund", -3)] {
        let mut v = Var { place: Place::Is(int(v)), kind: VAR_CONST, ..field(name, plain(vt::I4)) };
        v.doc.context = 1;
        price.vars.push(v);
    }
    let mut item = new("Item", kind::RECORD);
    item.vars.extend([
        field("name", plain(vt::BSTR)),
        field("size", over([Layer::Array(list([(3, 0), (5, 0)]))], Leaf::Simple(vt::I2))),
        field("price", own(0)),
        field("next", over([Layer::Ptr], Leaf::Ref(Target::Own(1)))),
    ]);
    let mut cost = new("Cost", kind::ALIAS);
    cost.alias = Some(own(0));
    let mut seller = new("ISeller", kind::INTERFACE);
    seller.bases.push(base(Target::Import(0), 0));
    let sell = [arg("i", over([Layer::Ptr], Leaf::Ref(Target::Own(1))), 1), arg("n", plain(vt::I4), 1)];
    seller.funcs.push(method("Sell", sell));
    let mut events = new("DShelfEvents", kind::DISPATCH);
    events.vars.push(Var { id: 2, kind: VAR_DISPATCH, ..field("Full", plain(vt::BOOL)) });
    events.funcs.push(Func { id: 1, kind: FUNC_DISPATCH, result: plain(ty::VOID), ..method("Fell", []) });
    let mut till = new("Till", kind::MODULE);
    till.dll = Some(w("shop.dll"));
    till.funcs.push(Func { kind: 3, entry: Some(Entry::Name(w("Open"))), ..method("OpenTill", []) });
    till.funcs.push(Func { kind: 3, entry: Some(Entry::Ordinal(17)), ..method("CloseTill", []) });
    let mut shelf = new("Shelf", kind::COCLASS);
    shelf.bases.extend([base(Target::Own(3), 1), base(Target::Own(4), 3)]);
    l.types.extend([price, item, cost, seller, events, till, shelf]);
    for i in 0..l.types.len() {
        lay_out(&System, &mut l, i, &[Known { slots: 3, ..Known::default() }]).unwrap();
    }
    l
}

/// Without the depth, which a file need not say.
fn known(mut l: Library<System>) -> Library<System> {
    l.types.iter_mut().for_each(|t| t.depth = 0);
    l
}

#[test]
fn what_is_written_reads_the_same() {
    let hand = read(&by_hand()).unwrap();
    for l in [hand, shop(), everything()] {
        same!(known(read(&save(&l)).unwrap()), known(l));
    }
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
    let base = |g, n| Import { library: guid(9), lcid: 0, version: [2, 0], file: w("other.tlb"), kind: n, pick: g };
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
        lay_out(
            &System,
            &mut l,
            i,
            &[Known { slots: 5, depth: 2, ..DISPATCH }, Known { size: 6, align: 2, ..DISPATCH }],
        )
        .unwrap();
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
    r.vars.extend([
        field("a", plain(vt::UI1)),
        field("b", over([], Leaf::Ref(Target::Own(0)))),
        field("c", plain(vt::BSTR)),
    ]);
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
    let shop = save(&shop());
    for n in 4..shop.len() {
        same!(read(&shop[..n]).unwrap_err(), hr::TYPE_E_INVDATAREAD, "cut at {n}");
    }
    // Every word replaced: whatever comes out, it is written and read again.
    let files = [by_hand(), shop.to_vec(), save(&everything()).to_vec()];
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
    std::fs::write(std::format!("{to}/hand.tlb"), by_hand()).unwrap();
    std::fs::write(std::format!("{to}/ourshop.tlb"), save(&shop())).unwrap();
    std::fs::write(std::format!("{to}/ourall.tlb"), save(&everything())).unwrap();
}
