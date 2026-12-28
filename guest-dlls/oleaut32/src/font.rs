//! The standard font object (D1320, D1491): `IFont`, its properties through
//! `IDispatch` as `IFontDisp`, a stream's `StdFont`, and those who listen.
//!
//! What a font is said to be is what a program made it, until somebody asks: then
//! it gets its handle, and is what GDI found for it (native run D24).

use automation::font::{self as saved, HIMETRIC, Saved, is_bold};
use com::guid::CLSID_STDFONT;
use com::hr;
use com::variant::{Val, vt};
use guest_common::com::{
    BStr, Com, Guid, IConnectionPointContainer, IDispatch, IFont, IFontDisp, IPersist, IPersistStream, IStream,
    IUnknown,
};
use guest_common::object::{Answer, FALSE, OK, Shared, Weak, check, code, create};
use guest_common::ptr::{GuestPtr, start_of, start_of_mut};
use guest_common::sync::SpinLock;
use guest_common::{class, implement};
use nt_types::abi::{FontDesc, LogFontW, TextMetricW};
use nt_types::wide;

use crate::base::{HEAP, Vector, cleared, read_all, there, touch, with_room, write_all, zeroed};
use crate::bstr::Bstr;
use crate::connect::{Kind, Listeners, Owner, container};
use crate::handle::{HDc, HFont, Owned, Selected, memory_dc};
use crate::imports::{self as k, ProcessHeap};
use crate::late::gdi32;
use crate::members::{Arguments, Member, Members, What, dispatch};
use crate::variant::Held;

const CTL_E_OVERFLOW: u32 = 0x800A_0006;
const CTL_E_INVALIDPROPERTYVALUE: u32 = 0x800A_017C;

/// A font's properties: their `DISPID`s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Property {
    Name = 0,
    Size = 2,
    Bold = 3,
    Italic = 4,
    Underline = 5,
    Strikethrough = 6,
    Weight = 7,
    Charset = 8,
}

impl From<Property> for i32 {
    fn from(p: Property) -> i32 {
        p as i32
    }
}

const FW_NORMAL: i16 = 400;
const FW_BOLD: i16 = 700;

const fn weight_of(bold: bool) -> i16 {
    if bold { FW_BOLD } else { FW_NORMAL }
}

/// The name of a typeface and a NUL, as a `LOGFONT` has it.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Face([u16; Face::ROOM]);

impl Face {
    const ROOM: usize = 32;

    /// The program's text. A name with no room is `CTL_E_INVALIDPROPERTYVALUE`, and
    /// so is none (native run D24).
    fn read(p: GuestPtr<u16>) -> Result<Face, u32> {
        let mut face = [0; Face::ROOM];
        if !p.is_null() {
            for (i, to) in face.iter_mut().enumerate() {
                *to = p.add(i).read_once();
                if *to == 0 {
                    return Ok(Face(face));
                }
            }
        }
        Err(CTL_E_INVALIDPROPERTYVALUE)
    }

    /// As much of a name as there is room for.
    fn cut(name: impl Iterator<Item = u16>) -> Face {
        let mut face = [0; Face::ROOM];
        face.iter_mut().zip(name.take_while(|&c| c != 0).take(Face::ROOM - 1)).for_each(|(to, c)| *to = c);
        Face(face)
    }

    fn units(&self) -> &[u16] {
        &self.0[..self.0.iter().position(|&c| c == 0).unwrap_or(Face::ROOM)]
    }

    /// The same name, in capitals or not.
    fn is(&self, other: &Face) -> bool {
        let upper = |c: u16| if (0x61..=0x7A).contains(&c) { c - 0x20 } else { c };
        self.0.iter().zip(&other.0).all(|(&a, &b)| upper(a) == upper(b))
    }
}

/// What a font is.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Look {
    face: Face,
    /// Ten-thousandths of a point.
    size: i64,
    weight: i16,
    charset: u8,
    italic: bool,
    underline: bool,
    strike: bool,
}

/// `IFont::SetRatio`'s two numbers: logical units, and the `HIMETRIC` units they
/// are.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Ratio {
    logical: i32,
    himetric: i32,
}

impl Ratio {
    /// That of a device with `dpi` units in an inch.
    fn of_dpi(dpi: i32) -> Ratio {
        Ratio { logical: dpi, himetric: HIMETRIC }
    }
}

impl Look {
    /// The font of a program that describes none (native run D24).
    fn plain() -> Look {
        Look {
            face: Face::cut("MS Sans Serif".encode_utf16()),
            size: 82_500,
            weight: FW_NORMAL,
            charset: 0,
            italic: false,
            underline: false,
            strike: false,
        }
    }

    fn logfont(&self, ratio: Ratio) -> LogFontW {
        LogFontW {
            height: -saved::height(self.size, ratio.logical, ratio.himetric),
            weight: self.weight.into(),
            italic: self.italic.into(),
            underline: self.underline.into(),
            strike_out: self.strike.into(),
            char_set: self.charset,
            face_name: self.face.0,
            ..LogFontW::default()
        }
    }

    /// What it is with the handle `font`: GDI's name and character set, the size of
    /// whole units, and a weight that is normal or bold (native run D24).
    ///
    /// GDI's name only when it is the same one in other letters: a program gets
    /// "Arial" on every Windows, where a host may have another font for it.
    fn with(&self, font: HFont, ratio: Ratio) -> Result<Look, u32> {
        let (face, metrics) = in_a_dc(font, |dc| {
            let mut face = [0; Face::ROOM];
            gdi32::GetTextFaceW(dc, Face::ROOM as i32, start_of_mut(&mut face))?;
            Some((face, metrics(dc)?))
        })?;
        let face = Face::cut(face.into_iter());
        Ok(Look {
            face: if face.is(&self.face) || self.face.units().is_empty() { face } else { self.face },
            size: saved::realized(self.size, ratio.logical, ratio.himetric),
            weight: weight_of(is_bold(self.weight)),
            charset: metrics.char_set,
            ..*self
        })
    }
}

/// Run `f` with a device context of `font`.
fn in_a_dc<R>(font: HFont, f: impl FnOnce(HDc) -> Option<R>) -> Result<R, u32> {
    let dc = memory_dc()?;
    let _selected = Selected::new(dc.get(), font)?;
    f(dc.get()).ok_or(hr::E_UNEXPECTED)
}

fn metrics(dc: HDc) -> Option<TextMetricW> {
    let mut m = TextMetricW::default();
    gdi32::GetTextMetricsW(dc, GuestPtr::of(&mut m)).filter(|&done| done != 0).map(|_| m)
}

struct State {
    look: Look,
    ratio: Ratio,
    /// The handle, while `look` is what GDI found for it.
    hold: Option<cache::Hold>,
}

/// A font object.
pub struct Font {
    /// What is in it is taken out to be dropped: a handle's end calls GDI.
    state: SpinLock<State>,
    points: [Shared<Listeners>; 2],
}

class! { Font in ProcessHeap { IFont, IFontDisp, IPersistStream, IConnectionPointContainer }
    fn end(&self) {
        self.points.iter().for_each(|p| p.close());
    }
}

/// The pixels in an inch of the screen.
pub fn screen_dpi() -> i32 {
    memory_dc().ok().and_then(|dc| dots(dc.get())).unwrap_or(96)
}

/// The pixels in an inch of a device, from top to bottom.
fn dots(dc: HDc) -> Option<i32> {
    const LOGPIXELSY: i32 = 90;
    gdi32::GetDeviceCaps(dc, LOGPIXELSY).filter(|&dpi| dpi > 0)
}

fn make(look: Look, ratio: Ratio) -> Result<Shared<Font>, u32> {
    let points = [
        Listeners::of(Kind::Properties, Owner::Font(Weak::new()))?,
        Listeners::of(Kind::FontEvents, Owner::Font(Weak::new()))?,
    ];
    let font = create(Font { state: SpinLock::new(State { look, ratio, hold: None }), points })?;
    for p in &font.points {
        if let Owner::Font(owner) = p.owner() {
            owner.set(&font);
        }
    }
    Ok(font)
}

fn on_screen(look: Look) -> Result<Shared<Font>, u32> {
    make(look, Ratio::of_dpi(screen_dpi()))
}

/// A font as `CoCreateInstance` makes it.
pub fn blank() -> Result<Com<IUnknown>, u32> {
    Ok(on_screen(Look::plain())?.into_com::<IFont>().into_base())
}

impl Font {
    /// Make the font another. Whether it is one: as it was, nobody hears of it
    /// (native run D24).
    fn become_one(&self, f: impl FnOnce(&mut Look)) -> bool {
        let (changed, gone) = self.state.with(|s| {
            let mut look = s.look;
            f(&mut look);
            if look == s.look {
                return (false, None);
            }
            s.look = look;
            (true, s.hold.take())
        });
        drop(gone);
        changed
    }

    /// Change a property, and tell the listeners.
    fn set(&self, what: Property, f: impl FnOnce(&mut Look)) -> Answer {
        if self.become_one(f) {
            self.tell(what);
        }
        OK
    }

    fn tell(&self, what: Property) {
        let name = Font::MEMBERS.iter().find(|m| m.id == what).map_or("", |m| m.name);
        self.points.iter().for_each(|p| p.changed(what.into(), name));
    }

    fn scale(&self, ratio: Ratio) -> Answer {
        let gone = self.state.with(|s| {
            s.ratio = ratio;
            s.hold.take()
        });
        drop(gone);
        OK
    }

    /// The font with its handle, which GDI makes if there is none yet.
    fn realize(&self) -> Result<(Look, cache::Hold), u32> {
        loop {
            let (look, ratio, hold) = self.state.with(|s| (s.look, s.ratio, s.hold.clone()));
            if let Some(hold) = hold {
                return Ok((look, hold));
            }
            let hold = cache::get(&look.logfont(ratio))?;
            let real = look.with(hold.get(), ratio)?;
            let mut kept = Some(hold.clone());
            self.state.with(|s| {
                // Another thread may have changed it, or been first.
                if s.hold.is_none() && s.look == look && s.ratio == ratio {
                    s.look = real;
                    s.hold = kept.take();
                }
            });
            if kept.is_none() {
                return Ok((real, hold));
            }
        }
    }

    /// What it says that it is: as it was made, when GDI has no more handles.
    fn seen(&self) -> Look {
        let known = self.state.with(|s| s.hold.is_some().then_some(s.look));
        known.or_else(|| self.realize().map(|(look, _)| look).ok()).unwrap_or_else(|| self.look())
    }

    /// What it was made, or what GDI made of that if anybody asked.
    fn look(&self) -> Look {
        self.state.with(|s| s.look)
    }

    fn put_name(&self, name: GuestPtr<u16>) -> Answer {
        let face = Face::read(name)?;
        // The same name in other letters is no change (native run D27).
        self.set(Property::Name, |l| {
            if !face.is(&l.face) {
                l.face = face;
            }
        })
    }

    fn put_size(&self, size: i64) -> Answer {
        // The limits are native run D24's.
        const MOST: i64 = 1 << 33;
        match size {
            ..=0 => Err(CTL_E_INVALIDPROPERTYVALUE),
            MOST.. => Err(CTL_E_OVERFLOW),
            _ => self.set(Property::Size, |l| l.size = size),
        }
    }

    fn put_charset(&self, charset: i16) -> Answer {
        let charset = u8::try_from(charset).map_err(|_| CTL_E_INVALIDPROPERTYVALUE)?;
        self.set(Property::Charset, |l| l.charset = charset)
    }

    /// Another weight that is bold already is the usual one then (native run D25).
    fn put_bold(&self, bold: bool) -> Answer {
        self.set(Property::Bold, |l| l.weight = weight_of(bold))
    }

    /// The flag of a `BOOL`, whose lowest bit says it (native run D25). The listeners
    /// hear of every value but 0 and 1, which it may have been already (native run
    /// D27).
    fn put_flag(&self, what: Property, value: u32, flag: impl FnOnce(&mut Look) -> &mut bool) -> Answer {
        if self.become_one(|l| *flag(l) = value & 1 != 0) || value > 1 {
            self.tell(what);
        }
        OK
    }

    fn put_weight(&self, weight: i16) -> Answer {
        // 1000 is taken and 32767 is not (native run D24); that the limit is that
        // of a LOGFONT is inferred.
        if !(0..=1000).contains(&weight) {
            return Err(CTL_E_INVALIDPROPERTYVALUE);
        }
        self.set(Property::Weight, |l| l.weight = weight)
    }
}

implement! {
    IFont for Font {
        fn get_name(s: Uncounted, out: GuestPtr<GuestPtr<BStr>>) {
            cleared(out)?;
            Bstr::new(s.seen().face.units())?.give(out);
            OK
        }
        fn put_name(s, name: GuestPtr<BStr>) { s.put_name(name.cast()) }
        fn get_size(s: Uncounted, out: GuestPtr<i64>) {
            there(out)?.write(s.seen().size);
            OK
        }
        fn put_size(s, size: i64) { s.put_size(size) }
        fn get_bold(s: Uncounted, out: GuestPtr<u32>) {
            there(out)?.write(is_bold(s.seen().weight).into());
            OK
        }
        fn put_bold(s, bold: u32) { s.put_bold(bold != 0) }
        fn get_italic(s: Uncounted, out: GuestPtr<u32>) {
            there(out)?.write(s.seen().italic.into());
            OK
        }
        fn put_italic(s, italic: u32) { s.put_flag(Property::Italic, italic, |l| &mut l.italic) }
        fn get_underline(s: Uncounted, out: GuestPtr<u32>) {
            there(out)?.write(s.seen().underline.into());
            OK
        }
        fn put_underline(s, underline: u32) { s.put_flag(Property::Underline, underline, |l| &mut l.underline) }
        fn get_strikethrough(s: Uncounted, out: GuestPtr<u32>) {
            there(out)?.write(s.seen().strike.into());
            OK
        }
        fn put_strikethrough(s, strike: u32) { s.put_flag(Property::Strikethrough, strike, |l| &mut l.strike) }
        fn get_weight(s: Uncounted, out: GuestPtr<i16>) {
            there(out)?.write(s.seen().weight);
            OK
        }
        fn put_weight(s, weight: i16) { s.put_weight(weight) }
        fn get_charset(s: Uncounted, out: GuestPtr<i16>) {
            there(out)?.write(s.seen().charset.into());
            OK
        }
        fn put_charset(s, charset: i16) { s.put_charset(charset) }
        fn get_handle(s: Uncounted, out: GuestPtr<HFont>) {
            let out = there(out)?;
            out.write(HFont::NULL);
            out.write(s.realize()?.1.get());
            OK
        }
        fn clone(s: Uncounted, out: GuestPtr<GuestPtr<IFont>>) {
            cleared(out)?;
            let (look, ratio, hold) = s.state.with(|s| (s.look, s.ratio, s.hold.clone()));
            let new = make(look, ratio)?;
            new.state.with(|s| s.hold = hold);
            new.into_com().give(out);
            OK
        }
        fn is_equal(s, other: GuestPtr<IFont>) {
            let (ours, theirs) = (s.seen(), read(there(other)?)?);
            // With another ratio they are two (native run D24). A font of another
            // DLL's says nothing of that.
            let ratio = |f: &Font| f.state.with(|s| s.ratio);
            let scaled = Shared::<Font>::of_ptr(other).is_none_or(|o| ratio(&o) == ratio(s));
            let same = scaled && ours.face.is(&theirs.face) && Look { face: theirs.face, ..ours } == theirs;
            if same { OK } else { FALSE }
        }
        fn set_ratio(s: Uncounted, logical: i32, himetric: i32) {
            if logical == 0 || himetric == 0 {
                return Err(hr::E_FAIL);
            }
            s.scale(Ratio { logical, himetric })
        }
        fn query_text_metrics(s: Uncounted, out: GuestPtr<TextMetricW>) {
            touch(there(out)?);
            let (_, hold) = s.realize()?;
            out.write(in_a_dc(hold.get(), metrics)?);
            OK
        }
        fn add_ref_hfont(s: Uncounted, font: HFont) { cache::lock(font) }
        fn release_hfont(s: Uncounted, font: HFont) { cache::unlock(font) }
        /// It changes nothing, whatever it gets and whatever Learn says (native run
        /// D25).
        fn set_hdc(s: Uncounted, _dc: HDc) { OK }
    }
}

/// What the font object of anyone, at `p`, is.
fn read(p: GuestPtr<IFont>) -> Result<Look, u32> {
    macro_rules! ask {
        ($m:ident) => {{
            let mut v = Default::default();
            check(p.$m(GuestPtr::of(&mut v)))?;
            v
        }};
    }
    let name = Bstr::from_raw(ask!(get_name));
    let face = name.map_or(Ok(Face::cut([].into_iter())), |name| Face::read(name.ptr().cast()))?;
    let [italic, underline, strike]: [u32; 3] = [ask!(get_italic), ask!(get_underline), ask!(get_strikethrough)];
    let charset: i16 = ask!(get_charset);
    Ok(Look {
        face,
        size: ask!(get_size),
        weight: ask!(get_weight),
        charset: charset as u8,
        italic: italic != 0,
        underline: underline != 0,
        strike: strike != 0,
    })
}

const fn property(name: &'static str, id: Property, t: u16) -> Member<Property> {
    Member { name, id, what: What::Property(t, true) }
}

const fn bool_of(b: bool) -> Val {
    Val::Bool(if b { -1 } else { 0 })
}

/// The flag that `v`, a `VT_BOOL`, has.
fn flag(v: Held) -> Result<bool, u32> {
    if let Val::Bool(b) = v.val()? { Ok(b != 0) } else { Err(hr::DISP_E_TYPEMISMATCH) }
}

/// The number that `v`, a `VT_I2`, has.
fn short(v: Held) -> Result<i16, u32> {
    if let Val::Int(n, _) = v.val()? { Ok(n as i16) } else { Err(hr::DISP_E_TYPEMISMATCH) }
}

impl Members for Font {
    type Id = Property;
    const MEMBERS: &'static [Member<Property>] = &[
        property("Name", Property::Name, vt::BSTR),
        property("Size", Property::Size, vt::CY),
        property("Bold", Property::Bold, vt::BOOL),
        property("Italic", Property::Italic, vt::BOOL),
        property("Underline", Property::Underline, vt::BOOL),
        property("Strikethrough", Property::Strikethrough, vt::BOOL),
        property("Weight", Property::Weight, vt::I2),
        property("Charset", Property::Charset, vt::I2),
    ];

    fn get(&self, id: Property) -> Result<Held, u32> {
        let look = self.seen();
        Ok(Held::of(match id {
            Property::Name => return Bstr::new(look.face.units()).map(Held::of_text),
            Property::Size => Val::Cy(look.size),
            Property::Bold => bool_of(is_bold(look.weight)),
            Property::Italic => bool_of(look.italic),
            Property::Underline => bool_of(look.underline),
            Property::Strikethrough => bool_of(look.strike),
            Property::Weight => Val::Int(look.weight.into(), vt::I2),
            Property::Charset => Val::Int(look.charset.into(), vt::I2),
        }))
    }

    fn put(&self, id: Property, v: Held) -> Answer {
        match id {
            Property::Name => self.put_name(v.into_text().ok_or(hr::DISP_E_TYPEMISMATCH)?.ptr().cast()),
            Property::Size => match v.val()? {
                Val::Cy(size) => self.put_size(size),
                _ => Err(hr::DISP_E_TYPEMISMATCH),
            },
            Property::Bold => self.put_bold(flag(v)?),
            Property::Italic => {
                let on = flag(v)?;
                self.set(id, |l| l.italic = on)
            }
            Property::Underline => {
                let on = flag(v)?;
                self.set(id, |l| l.underline = on)
            }
            Property::Strikethrough => {
                let on = flag(v)?;
                self.set(id, |l| l.strike = on)
            }
            Property::Weight => self.put_weight(short(v)?),
            Property::Charset => self.put_charset(short(v)?),
        }
    }

    fn call(&self, _id: Property, _args: Arguments) -> Answer {
        Err(hr::DISP_E_MEMBERNOTFOUND)
    }
}

dispatch!(IFontDisp for Font);
container!(Font);

implement! {
    /// The font in a stream. It always says that it was changed since (native run
    /// D24).
    IPersistStream for Font {
        IPersist {
            fn get_class_id(s: Uncounted, out: GuestPtr<Guid>) {
                there(out)?.write(CLSID_STDFONT);
                OK
            }
        }
        IPersistStream {
            fn is_dirty(s: Uncounted) { OK }
            fn load_from(s, stream: GuestPtr<IStream>) {
                let stream = there(stream)?.base();
                let mut head = [0; saved::HEAD];
                read_all(stream, &mut head)?;
                let (f, n) = Saved::read(head).ok_or(hr::E_FAIL)?;
                let mut name = [0; Face::ROOM - 1];
                // Not cut off (native run D25).
                let name = name.get_mut(..n.into()).ok_or(hr::E_FAIL)?;
                read_all(stream, name)?;
                let look = Look {
                    face: Face::cut(to_units(name)?.into_iter()),
                    size: f.size.into(),
                    // 550 is bold here and not in a description (native run D24).
                    weight: weight_of(f.weight >= 550),
                    charset: f.charset as u8,
                    italic: f.italic,
                    underline: f.underline,
                    strike: f.strike,
                };
                // Nobody is told (native run D24).
                s.become_one(|l| *l = look);
                OK
            }
            fn save(s, stream: GuestPtr<IStream>, clear_dirty: u32) {
                let (stream, look) = (there(stream)?.base(), s.look());
                let name = to_bytes(look.face.units())?;
                let name = &name[..name.len().min(saved::MAX_NAME)];
                let f = Saved {
                    charset: look.charset.into(),
                    italic: look.italic,
                    underline: look.underline,
                    strike: look.strike,
                    weight: look.weight,
                    size: u32::try_from(look.size).unwrap_or(0),
                };
                write_all(stream, &f.head(name.len() as u8))?;
                write_all(stream, name)?;
                OK
            }
            fn get_size_max(s: Uncounted, out: GuestPtr<u64>) {
                // The head and 32 bytes, whatever the name (native run D24).
                there(out)?.write((saved::HEAD + Face::ROOM) as u64);
                OK
            }
        }
    }
}

fn to_bytes(s: &[u16]) -> Result<Vector<u8>, u32> {
    let mut b = zeroed(4 * s.len())?;
    let (len, room, none) = (s.len() as i32, b.len() as i32, GuestPtr::null());
    let n = k::WideCharToMultiByte(0, 0, start_of(s), len, start_of_mut(&mut b), room, none, GuestPtr::null());
    b.truncate(usize::try_from(n).unwrap_or(0));
    Ok(b)
}

fn to_units(s: &[u8]) -> Result<Vector<u16>, u32> {
    let mut u = Vector::new_in(HEAP);
    u.try_reserve_exact(s.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
    u.resize(s.len(), 0);
    let n = s.len() as i32;
    let n = k::MultiByteToWideChar(0, 0, start_of(s), n, start_of_mut(&mut u), n);
    u.truncate(usize::try_from(n).unwrap_or(0));
    Ok(u)
}

/// `WINOLECTLAPI OleCreateFontIndirect(LPFONTDESC lpFontDesc, REFIID riid,
/// LPVOID *lplpvObj)`: without a description the font is a default one.
pub extern "system" fn OleCreateFontIndirect(
    desc: GuestPtr<FontDesc>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    code((|| {
        cleared(out)?;
        if iid.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let iid = iid.read();
        let look = if desc.is_null() {
            Look::plain()
        } else {
            // Nothing but the name is refused (native run D24).
            let d = desc.read();
            Look {
                face: Face::read(GuestPtr::new(wide(d.name)))?,
                size: (d.height as u32).into(),
                weight: d.weight,
                charset: d.charset as u8,
                italic: d.italic != 0,
                underline: d.underline != 0,
                strike: d.strike != 0,
            }
        };
        on_screen(look)?.as_ptr::<IFont>().query_as(&iid)?.give(out);
        OK
    })())
}

/// The handles of the process's font objects: fonts that are the same have the
/// same one (Learn, `IFont`).
mod cache {
    use super::*;

    struct Cached {
        font: LogFontW,
        handle: Owned<HFont>,
        /// How many [`Hold`]s there are.
        users: i32,
        /// `AddRefHfont`'s, less `ReleaseHfont`'s: a program can let go what the fonts
        /// hold too, which keep it all the same.
        locks: i32,
    }

    impl Cached {
        /// Nobody has it any more.
        fn is_spare(&self) -> bool {
            self.users == 0 && self.locks <= 0
        }
    }

    /// The handles that nobody has any more, but a program may still use:
    /// "The font object can remove font handles from this cache at will".
    const SPARE: usize = 16;

    /// Those nobody has are in the order in which they were let go. GDI is not
    /// called while this is held.
    static CACHE: SpinLock<Option<Vector<Cached>>> = SpinLock::new(None);

    fn list(all: &mut Option<Vector<Cached>>) -> &mut Vector<Cached> {
        all.get_or_insert(Vector::new_in(HEAP))
    }

    /// A handle that stays for as long as this lives.
    #[derive(Debug)]
    pub struct Hold(HFont);

    impl Hold {
        pub fn get(&self) -> HFont {
            self.0
        }
    }

    impl Clone for Hold {
        fn clone(&self) -> Hold {
            change(self.0, |c| c.users += 1);
            Hold(self.0)
        }
    }

    /// Not while a lock is held: the end of a handle calls GDI.
    impl Drop for Hold {
        fn drop(&mut self) {
            change(self.0, |c| {
                c.users -= 1;
                // Of a handle that is spare nothing is left to be let go.
                if c.is_spare() {
                    c.locks = 0;
                }
            });
            let old = CACHE.with(|all| {
                let all = list(all);
                let many = all.iter().filter(|c| c.is_spare()).count() > SPARE;
                many.then(|| all.iter().position(Cached::is_spare).map(|i| all.remove(i))).flatten()
            });
            drop(old);
        }
    }

    pub fn get(font: &LogFontW) -> Result<Hold, u32> {
        let known = |all: &mut Option<Vector<Cached>>| {
            let c = list(all).iter_mut().find(|c| c.font == *font)?;
            c.users += 1;
            Some(Hold(c.handle.get()))
        };
        if let Some(hold) = CACHE.with(known) {
            return Ok(hold);
        }
        let mut f = *font;
        let handle = Owned::made(gdi32::CreateFontIndirectW(GuestPtr::of(&mut f)), hr::E_UNEXPECTED)?;
        let mut new = Some(Cached { font: *font, handle, users: 0, locks: 0 });
        // Another thread may have been first; then the new handle goes, after the
        // lock.
        with_room(&CACHE, list, |all| {
            known(all).or_else(|| {
                list(all).extend(new.take());
                known(all)
            })
        })?
        .ok_or(hr::E_UNEXPECTED)
    }

    /// Change the entry of `handle`, and move it to the end.
    fn change<R>(handle: HFont, f: impl FnOnce(&mut Cached) -> R) -> Option<R> {
        CACHE.with(|all| {
            let all = list(all);
            let i = all.iter().position(|c| c.handle.get() == handle)?;
            let r = f(&mut all[i]);
            all[i..].rotate_left(1);
            Some(r)
        })
    }

    /// `AddRefHfont`: `S_FALSE` for a handle that is no font object's (native run
    /// D24).
    pub fn lock(handle: HFont) -> Answer {
        if handle.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        if change(handle, |c| c.locks = c.locks.saturating_add(1)).is_some() { OK } else { FALSE }
    }

    /// `ReleaseHfont`: `S_FALSE` when it was let go as often as it was held, by the
    /// fonts too (native runs D25 and D26). A font's own hold stays.
    pub fn unlock(handle: HFont) -> Answer {
        if handle.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let held = change(handle, |c| {
            let held = c.users.saturating_add(c.locks) > 0;
            c.locks -= i32::from(held);
            held
        });
        if held == Some(true) { OK } else { FALSE }
    }
}
