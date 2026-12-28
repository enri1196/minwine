//! The standard font object (D1320): `IFont`, its properties through
//! `IDispatch` as `IFontDisp`, a stream's `StdFont`, and those who listen.

use automation::font::{self as saved, HIMETRIC, Saved, is_bold, logical, on_screen};
use com::guid::{of, ole};
use com::hr;
use com::variant::{Val, vt};
use guest_common::interface;
use guest_common::object::{Answer, Class, Com, OK, Shared, code, create, write_guid};
use guest_common::ptr::{GuestPtr, addr_of, start_of, start_of_mut, write_ptr, write_u16, write_u32, write_u64};
use guest_common::sync::SpinLock;
use nt_types::abi::{
    DispParams, FontDesc, IConnectionPointContainerVtbl, IDispatchVtbl, IFontVtbl, IPersistStreamVtbl,
    IPropertyNotifySinkVtbl, LogFontW,
};
use nt_types::{Ptr, narrow, wide};

use crate::base::{self, HEAP, Vector, clear, copied, hand_out, place, read_all, write_all, zeroed};
use crate::bstr::Bstr;
use crate::connect::{IID_ICONNECTIONPOINTCONTAINER, Listeners, container};
use crate::imports::{self as k, ProcessHeap};
use crate::late::gdi32;
use crate::members::{Member, Members, What, dispatch};
use crate::variant::Held;

use com::guid::CLSID_STDFONT;
const IID_IFONT: [u8; 16] = in_olectl(0xBEF6_E002);
const IID_IFONTDISP: [u8; 16] = in_olectl(0xBEF6_E003);
const IID_IFONTEVENTSDISP: [u8; 16] = of(0x4EF6_100A, 0xAF88, 0x11D0, [0x98, 0x46, 0x00, 0xC0, 0x4F, 0xC2, 0x99, 0x93]);
pub const IID_IDISPATCH: [u8; 16] = ole(0x0002_0400);
pub const IID_IPERSIST: [u8; 16] = ole(0x0000_010C);
pub const IID_IPERSISTSTREAM: [u8; 16] = ole(0x0000_0109);
pub const IID_IPROPERTYNOTIFYSINK: [u8; 16] =
    of(0x9BFB_BC02, 0xEFF1, 0x101A, [0x84, 0xED, 0x00, 0xAA, 0x00, 0x34, 0x1D, 0x07]);

const fn in_olectl(d1: u32) -> [u8; 16] {
    of(d1, 0xA874, 0x101A, [0x8B, 0xBA, 0x00, 0xAA, 0x00, 0x30, 0x0C, 0xAB])
}

const NAME: i32 = 0;
const SIZE: i32 = 2;
const BOLD: i32 = 3;
const ITALIC: i32 = 4;
const UNDERLINE: i32 = 5;
const STRIKE: i32 = 6;
const WEIGHT: i32 = 7;
const CHARSET: i32 = 8;
/// More than one property.
const ALL: i32 = -1;
/// `DISPID_FONT_CHANGED`, `IFontEventsDisp`'s one member.
const FONT_CHANGED: i32 = 9;

const FW_NORMAL: i16 = 400;
const FW_BOLD: i16 = 700;

/// A font is normal or bold: weights of 100 and 300 are read as 400, and 900 as
/// 700 (native run r2, `m11_b_p15_font`; that this is so of a description and a
/// stream too, and where the two meet, is inferred).
fn either(weight: i16) -> i16 {
    if is_bold(weight) { FW_BOLD } else { FW_NORMAL }
}

const LOGPIXELSY: i32 = 90;

/// What a font is.
struct Look {
    name: Vector<u16>,
    /// Ten-thousandths of a point.
    size: i64,
    weight: i16,
    charset: i16,
    italic: bool,
    underline: bool,
    strike: bool,
}

impl Look {
    fn copy(&self) -> Result<Look, u32> {
        Ok(Look { name: copied(&self.name)?, ..*self })
    }

    /// The font of a program that describes none (inferred: no page says).
    pub fn default() -> Result<Look, u32> {
        let mut name = Vector::new_in(HEAP);
        name.try_reserve(6).map_err(|_| hr::E_OUTOFMEMORY)?;
        name.extend("System".encode_utf16());
        let plain =
            Look { name, size: 97_500, weight: FW_NORMAL, charset: 0, italic: false, underline: false, strike: false };
        Ok(plain)
    }

    fn logfont(&self, ratio: (i32, i32)) -> LogFontW {
        let mut f = LogFontW {
            height: -logical(self.size, ratio.0, ratio.1),
            weight: self.weight.into(),
            italic: self.italic.into(),
            underline: self.underline.into(),
            strike_out: self.strike.into(),
            char_set: self.charset as u8,
            ..LogFontW::default()
        };
        let most = f.face_name.len() - 1;
        f.face_name.iter_mut().zip(self.name.iter().take(most)).for_each(|(to, &c)| *to = c);
        f
    }
}

struct State {
    look: Look,
    /// Logical units, and the `HIMETRIC` units they are.
    ratio: (i32, i32),
    /// The handle it has from the cache, or 0.
    handle: u64,
    dirty: bool,
}

/// A font object.
pub struct Font {
    state: SpinLock<State>,
    points: [Shared<Listeners>; 2],
}

impl Class for Font {
    type Heads = [Ptr; 4];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 4] {
        [FontVt::vtable(), DispVt::vtable(), StreamVt::vtable(), PointsVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        match *iid {
            IID_IFONT => Some(0),
            IID_IFONTDISP | IID_IDISPATCH => Some(1),
            IID_IPERSIST | IID_IPERSISTSTREAM => Some(2),
            IID_ICONNECTIONPOINTCONTAINER => Some(3),
            _ => None,
        }
    }
    fn end(&self) {
        cache::let_go(self.state.with(|s| core::mem::take(&mut s.handle)));
    }
}

/// The pixels in an inch of the screen.
pub fn screen_dpi() -> i32 {
    let dc = gdi32::CreateCompatibleDC(0).unwrap_or(0);
    let dpi = gdi32::GetDeviceCaps(dc, LOGPIXELSY).unwrap_or(0);
    gdi32::DeleteDC(dc);
    if dpi > 0 { dpi } else { 96 }
}

fn new(look: Look) -> Result<Com, u32> {
    let dpi = screen_dpi();
    make(Look { size: on_screen(look.size, dpi), ..look }, (dpi, HIMETRIC))
}

fn make(look: Look, ratio: (i32, i32)) -> Result<Com, u32> {
    let points = [Listeners::of(IID_IPROPERTYNOTIFYSINK)?, Listeners::of(IID_IFONTEVENTSDISP)?];
    let state = State { look, ratio, handle: 0, dirty: true };
    Ok(create(Font { state: SpinLock::new(state), points })?.into_interface(0))
}

/// A font as `CoCreateInstance` makes it.
pub fn blank() -> Result<Com, u32> {
    new(Look::default()?)
}

impl Font {
    /// Change the font, and tell the listeners that member `id` changed.
    fn change(&self, id: i32, f: impl FnOnce(&mut Look)) -> Answer {
        let old = self.state.with(|s| {
            f(&mut s.look);
            s.dirty = true;
            core::mem::take(&mut s.handle)
        });
        cache::let_go(old);
        self.points[0].each(|sink| {
            let _ = guest_common::invoke!(sink, IPropertyNotifySinkVtbl.on_changed(id));
        });
        let name = <Font as Members>::MEMBERS.iter().find(|m| m.id == id).map_or("", |m| m.name);
        self.points[1].each(|sink| {
            let _ = tell(sink, name);
        });
        OK
    }

    fn copy(&self) -> Result<Look, u32> {
        self.state.with(|s| s.look.copy())
    }

    /// Its handle, of the cache.
    fn handle(&self) -> Result<u64, u32> {
        loop {
            let (font, held) = self.state.with(|s| (s.look.logfont(s.ratio), s.handle));
            if held != 0 {
                return Ok(held);
            }
            let new = cache::get(font)?;
            // Another thread may have changed it, or been first.
            let kept = self.state.with(|s| {
                let ours = s.handle == 0 && s.look.logfont(s.ratio) == font;
                if ours {
                    s.handle = new;
                }
                ours
            });
            if kept {
                return Ok(new);
            }
            cache::let_go(new);
        }
    }

    fn put_name(&self, name: u64) -> Answer {
        let name = base::text(place(name)?)?;
        self.change(NAME, |l| l.name = name)
    }

    fn put_size(&self, size: i64) -> Answer {
        // Learn: E_POINTER for no usable size.
        if size <= 0 {
            return Err(hr::E_POINTER);
        }
        let size = on_screen(size, screen_dpi());
        self.change(SIZE, |l| l.size = size)
    }

    fn put_charset(&self, charset: i16) -> Answer {
        if !(0..=255).contains(&charset) {
            return Err(hr::E_INVALIDARG);
        }
        self.change(CHARSET, |l| l.charset = charset)
    }

    fn put_bold(&self, bold: bool) -> Answer {
        self.change(BOLD, |l| l.weight = if bold { FW_BOLD } else { FW_NORMAL })
    }

    fn put_weight(&self, weight: i16) -> Answer {
        if weight < 0 {
            return Err(hr::E_INVALIDARG);
        }
        self.change(WEIGHT, |l| l.weight = either(weight))
    }
}

/// `IFontEventsDisp::FontChanged(PropertyName)`.
fn tell(sink: u64, name: &str) -> Answer {
    let mut units = Vector::new_in(HEAP);
    units.try_reserve(name.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
    units.extend(name.encode_utf16());
    let mut arg = Held::of_text(Bstr::new(&units)?);
    let mut params = DispParams { args: narrow(arg.addr()), arg_count: 1, ..DispParams::default() };
    let (mut none, mut result) = ([0u8; 16], Held::new());
    const DISPATCH_METHOD: u16 = 1;
    guest_common::invoke!(
        sink,
        IDispatchVtbl.invoke(
            FONT_CHANGED,
            addr_of(&mut none),
            0u32,
            DISPATCH_METHOD,
            addr_of(&mut params),
            result.addr(),
            0u64,
            0u64
        )
    )
}

interface! {
    FontVt: IFontVtbl for Font[0] {
        fn get_name(s, out: P) {
            let out = clear(out)?;
            write_ptr(out, Bstr::new(&s.copy()?.name)?.into_addr());
            OK
        }
        fn put_name(s, name: P) { s.put_name(name) }
        fn get_size(s, out: P) {
            write_u64(place(out)?, s.state.with(|s| s.look.size) as u64);
            OK
        }
        fn put_size(s, size: u64) { s.put_size(size as i64) }
        fn get_bold(s, out: P) {
            write_u32(place(out)?, s.state.with(|s| is_bold(s.look.weight)).into());
            OK
        }
        fn put_bold(s, bold: u32) { s.put_bold(bold != 0) }
        fn get_italic(s, out: P) {
            write_u32(place(out)?, s.state.with(|s| s.look.italic).into());
            OK
        }
        fn put_italic(s, italic: u32) { s.change(ITALIC, |l| l.italic = italic != 0) }
        fn get_underline(s, out: P) {
            write_u32(place(out)?, s.state.with(|s| s.look.underline).into());
            OK
        }
        fn put_underline(s, underline: u32) { s.change(UNDERLINE, |l| l.underline = underline != 0) }
        fn get_strikethrough(s, out: P) {
            write_u32(place(out)?, s.state.with(|s| s.look.strike).into());
            OK
        }
        fn put_strikethrough(s, strike: u32) { s.change(STRIKE, |l| l.strike = strike != 0) }
        fn get_weight(s, out: P) {
            write_u16(place(out)?, s.state.with(|s| s.look.weight) as u16);
            OK
        }
        fn put_weight(s, weight: i16) { s.put_weight(weight) }
        fn get_charset(s, out: P) {
            write_u16(place(out)?, s.state.with(|s| s.look.charset) as u16);
            OK
        }
        fn put_charset(s, charset: i16) { s.put_charset(charset) }
        fn get_handle(s, out: P) {
            let out = clear(out)?;
            write_ptr(out, s.handle()?);
            OK
        }
        fn clone(s, out: P) {
            let out = clear(out)?;
            let ratio = s.state.with(|s| s.ratio);
            make(s.copy()?, ratio)?.give(out);
            OK
        }
        fn is_equal(s, other: P) {
            let (ours, theirs) = (s.copy()?, read(place(other)?)?);
            let same = ours.name.len() == theirs.name.len()
                && ours.name.iter().zip(&theirs.name).all(|(&a, &b)| upper(a) == upper(b))
                && (ours.size, ours.weight, ours.charset) == (theirs.size, theirs.weight, theirs.charset)
                && (ours.italic, ours.underline, ours.strike) == (theirs.italic, theirs.underline, theirs.strike);
            Ok((!same).into())
        }
        fn set_ratio(s, logical: i32, himetric: i32) {
            if logical == 0 || himetric == 0 {
                return Err(hr::E_INVALIDARG);
            }
            s.scale((logical, himetric))
        }
        fn query_text_metrics(s, out: P) {
            let (out, font) = (place(out)?, s.handle()?);
            let dc = gdi32::CreateCompatibleDC(0).filter(|&dc| dc != 0).ok_or(hr::E_UNEXPECTED)?;
            let old = gdi32::SelectObject(dc, narrow(font)).unwrap_or(0);
            let done = gdi32::GetTextMetricsW(dc, narrow(out)).unwrap_or(0);
            gdi32::SelectObject(dc, old);
            gdi32::DeleteDC(dc);
            if done == 0 { Err(hr::E_UNEXPECTED) } else { OK }
        }
        fn add_ref_hfont(s, font: P) { cache::lock(font) }
        fn release_hfont(s, font: P) { cache::unlock(font) }
        fn set_hdc(s, dc: P) {
            if dc == 0 {
                return Err(hr::E_INVALIDARG);
            }
            // The logical units of an inch of the context.
            let dpi = gdi32::GetDeviceCaps(narrow(dc), LOGPIXELSY).filter(|&d| d > 0).ok_or(hr::E_INVALIDARG)?;
            let mut inch = [0, 0, 0, dpi];
            if gdi32::DPtoLP(narrow(dc), narrow(addr_of(&mut inch)), 2) != Some(1) {
                return Err(hr::E_INVALIDARG);
            }
            let [_, from, _, to] = inch;
            s.scale((from.abs_diff(to).clamp(1, i32::MAX as u32) as i32, HIMETRIC))
        }
    }
}

impl Font {
    fn scale(&self, ratio: (i32, i32)) -> Answer {
        let old = self.state.with(|s| {
            s.ratio = ratio;
            core::mem::take(&mut s.handle)
        });
        cache::let_go(old);
        OK
    }
}

fn upper(c: u16) -> u16 {
    if (0x61..=0x7A).contains(&c) { c - 0x20 } else { c }
}

/// What the font object of anyone, at `p`, is.
fn read(p: u64) -> Result<Look, u32> {
    macro_rules! ask {
        ($m:ident, $t:ty) => {{
            let mut v: $t = Default::default();
            guest_common::invoke!(p, IFontVtbl.$m(addr_of(&mut v)))?;
            v
        }};
    }
    let name = Bstr::take(wide(ask!(get_name, Ptr)));
    let name = name.map_or(Ok(Vector::new_in(HEAP)), |n| base::text(n.addr()))?;
    Ok(Look {
        name,
        size: ask!(get_size, i64),
        weight: ask!(get_weight, i16),
        charset: ask!(get_charset, i16),
        italic: ask!(get_italic, u32) != 0,
        underline: ask!(get_underline, u32) != 0,
        strike: ask!(get_strikethrough, u32) != 0,
    })
}

const fn property(name: &'static str, id: i32, t: u16) -> Member {
    Member { name, id, what: What::Property(t, true) }
}

const fn bool_of(b: bool) -> Val {
    Val::Bool(if b { -1 } else { 0 })
}

impl Members for Font {
    const MEMBERS: &'static [Member] = &[
        property("Name", NAME, vt::BSTR),
        property("Size", SIZE, vt::CY),
        property("Bold", BOLD, vt::BOOL),
        property("Italic", ITALIC, vt::BOOL),
        property("Underline", UNDERLINE, vt::BOOL),
        property("Strikethrough", STRIKE, vt::BOOL),
        property("Weight", WEIGHT, vt::I2),
        property("Charset", CHARSET, vt::I2),
    ];

    fn get(&self, id: i32) -> Result<Held, u32> {
        if id == NAME {
            return Ok(Held::of_text(Bstr::new(&self.copy()?.name)?));
        }
        Ok(Held::of(self.state.with(|s| match id {
            SIZE => Val::Cy(s.look.size),
            BOLD => bool_of(is_bold(s.look.weight)),
            ITALIC => bool_of(s.look.italic),
            UNDERLINE => bool_of(s.look.underline),
            STRIKE => bool_of(s.look.strike),
            WEIGHT => Val::Int(s.look.weight.into(), vt::I2),
            _ => Val::Int(s.look.charset.into(), vt::I2),
        })))
    }

    fn put(&self, id: i32, v: Held) -> Answer {
        if id == NAME {
            return self.put_name(v.into_text().ok_or(hr::DISP_E_TYPEMISMATCH)?.addr());
        }
        match (id, v.val()?) {
            (SIZE, Val::Cy(n)) => self.put_size(n),
            (BOLD, Val::Bool(b)) => self.put_bold(b != 0),
            (ITALIC, Val::Bool(b)) => self.change(ITALIC, |l| l.italic = b != 0),
            (UNDERLINE, Val::Bool(b)) => self.change(UNDERLINE, |l| l.underline = b != 0),
            (STRIKE, Val::Bool(b)) => self.change(STRIKE, |l| l.strike = b != 0),
            (WEIGHT, Val::Int(n, _)) => self.put_weight(n as i16),
            (CHARSET, Val::Int(n, _)) => self.put_charset(n as i16),
            _ => Err(hr::DISP_E_TYPEMISMATCH),
        }
    }

    fn call(&self, _id: i32, _args: &mut dyn Iterator<Item = u64>, _lcid: u32) -> Answer {
        Err(hr::DISP_E_MEMBERNOTFOUND)
    }
}

dispatch!(DispVt for Font[1]);
container!(PointsVt for Font[3]);

interface! {
    StreamVt: IPersistStreamVtbl for Font[2] {
        fn get_class_id(s, out: P) {
            write_guid(place(out)?, &CLSID_STDFONT);
            OK
        }
        fn is_dirty(s) { Ok(s.state.with(|s| !s.dirty).into()) }
        fn load(s, stream: P) {
            let stream = place(stream)?;
            let mut head = [0; saved::HEAD];
            read_all(stream, &mut head)?;
            let (f, n) = Saved::read(head).ok_or(hr::E_FAIL)?;
            let mut name = zeroed(n.into())?;
            read_all(stream, &mut name)?;
            let name = to_units(&name)?;
            let size = on_screen(f.size.into(), screen_dpi());
            s.change(ALL, |l| {
                *l = Look {
                    name,
                    size,
                    weight: either(f.weight),
                    charset: f.charset,
                    italic: f.italic,
                    underline: f.underline,
                    strike: f.strike,
                };
            })?;
            s.state.with(|s| s.dirty = false);
            OK
        }
        fn save(s, stream: P, clear_dirty: u32) {
            let (stream, look) = (place(stream)?, s.copy()?);
            let name = to_bytes(&look.name)?;
            let name = &name[..name.len().min(saved::MAX_NAME)];
            let f = Saved {
                charset: look.charset,
                italic: look.italic,
                underline: look.underline,
                strike: look.strike,
                weight: look.weight,
                size: u32::try_from(look.size).unwrap_or(0),
            };
            write_all(stream, &f.head(name.len() as u8))?;
            write_all(stream, name)?;
            if clear_dirty != 0 {
                s.state.with(|s| s.dirty = false);
            }
            OK
        }
        fn get_size_max(s, out: P) {
            let n = to_bytes(&s.copy()?.name)?.len().min(saved::MAX_NAME);
            write_u64(place(out)?, (saved::HEAD + n) as u64);
            OK
        }
    }
}

fn to_bytes(s: &[u16]) -> Result<Vector<u8>, u32> {
    let mut b = zeroed(4 * s.len())?;
    let (len, room) = (s.len() as i32, b.len() as i32);
    let n =
        k::WideCharToMultiByte(0, 0, start_of(s), len, start_of_mut(&mut b), room, GuestPtr::null(), GuestPtr::null());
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
/// LPVOID *lplpvObj)`: without a description the font is a default one, as
/// Learn has NO_ERROR for it.
pub extern "system" fn OleCreateFontIndirect(desc: Ptr, iid: Ptr, out: Ptr) -> u32 {
    code((|| {
        let out = clear(wide(out))?;
        if iid == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let font = if desc == 0 {
            blank()?
        } else {
            let d = GuestPtr::<FontDesc>::new(wide(desc)).read();
            if d.name == 0 {
                return Err(hr::E_INVALIDARG);
            }
            new(Look {
                name: base::text(wide(d.name))?,
                size: d.height as i64,
                weight: either(d.weight),
                charset: d.charset,
                italic: d.italic != 0,
                underline: d.underline != 0,
                strike: d.strike != 0,
            })?
        };
        hand_out(font, wide(iid), out)
    })())
}

/// The handles of the process's font objects: fonts that are the same have the
/// same one (Learn, `IFont`).
mod cache {
    use super::*;

    struct Cached {
        font: LogFontW,
        handle: u64,
        /// The objects that have it now.
        users: u32,
        /// `AddRefHfont`'s.
        locks: u32,
    }

    /// The handles that nobody has any more, but a program may still use:
    /// "The font object can remove font handles from this cache at will".
    const SPARE: usize = 16;

    /// Those nobody has are in the order in which they were let go.
    static CACHE: SpinLock<Option<Vector<Cached>>> = SpinLock::new(None);

    fn cached<R>(f: impl FnOnce(&mut Vector<Cached>) -> R) -> R {
        CACHE.with(|all| f(all.get_or_insert_with(|| Vector::new_in(HEAP))))
    }

    pub fn get(font: LogFontW) -> Result<u64, u32> {
        let known = |all: &mut Vector<Cached>| {
            let c = all.iter_mut().find(|c| c.font == font)?;
            c.users += 1;
            Some(c.handle)
        };
        if let Some(h) = cached(known) {
            return Ok(h);
        }
        let mut f = font;
        let new = gdi32::CreateFontIndirectW(narrow(addr_of(&mut f))).filter(|&h| h != 0);
        let new = wide(new.ok_or(hr::E_UNEXPECTED)?);
        let kept = cached(|all| match known(all) {
            Some(h) => Ok(h),
            None => base::push(all, Cached { font, handle: new, users: 1, locks: 0 }).map(|()| new),
        });
        if kept != Ok(new) {
            gdi32::DeleteObject(narrow(new));
        }
        kept
    }

    pub fn let_go(handle: u64) {
        if handle == 0 {
            return;
        }
        change(handle, |c| c.users = c.users.saturating_sub(1));
        let old = cached(|all| {
            let spare = |c: &Cached| c.users == 0 && c.locks == 0;
            if all.iter().filter(|c| spare(c)).count() <= SPARE {
                return None;
            }
            all.iter().position(spare).map(|i| all.remove(i).handle)
        });
        if let Some(h) = old {
            gdi32::DeleteObject(narrow(h));
        }
    }

    /// Change the entry of `handle`, and move it to the end.
    fn change<R>(handle: u64, f: impl FnOnce(&mut Cached) -> R) -> Option<R> {
        cached(|all| {
            let i = all.iter().position(|c| c.handle == handle)?;
            let r = f(&mut all[i]);
            all[i..].rotate_left(1);
            Some(r)
        })
    }

    pub fn lock(handle: u64) -> Answer {
        change(handle, |c| c.locks += 1).map(|()| 0).ok_or(hr::E_INVALIDARG)
    }

    pub fn unlock(handle: u64) -> Answer {
        if handle == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let was = change(handle, |c| {
            let was = c.locks;
            c.locks = was.saturating_sub(1);
            was
        });
        Ok((was.unwrap_or(0) == 0).into())
    }
}
