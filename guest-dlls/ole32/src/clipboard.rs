//! The OLE clipboard over user32's (D1319).
//!
//! `OleSetClipboard` keeps the program's data object and offers its formats
//! as delayed ones, from a hidden window of the calling thread; the window
//! renders a format when a program asks for it (`WM_RENDERFORMAT`). So a
//! reader on another thread is served by the object's own thread, and
//! nothing is marshaled. Two registered formats go with it: `DataObject`,
//! the window, and `Ole Private Data`, the media each format is on; the
//! layout of the second is minwine's own.
//!
//! What `OleGetClipboard` gives reads the clipboard at each call, or asks
//! the data object itself on the thread that set it. Either way data offered
//! on a storage can be had on a global block or a stream too, and data on
//! one of those on the other (Learn, `OleGetClipboard`).
//!
//! Not there: the OLE 1 formats (`OwnerLink`, `ObjectLink`, `Native`), and
//! files as a medium. Another process of the prefix has a clipboard of its
//! own (D368): what a program puts here does not reach it.

use core::sync::atomic::{AtomicU32, Ordering};

use com::guid::{IID_IDATAOBJECT, IID_IOLEOBJECT};
use com::hr;
use guest_common::object::{Class, Com, OK, create};
use guest_common::{interface, invoke};
use nt_types::abi::{FormatEtc, IDataObjectVtbl, IEnumVtbl, IOleObjectVtbl, WndClassExW};
use nt_types::{Ptr, SPtr, narrow, wide};

use crate::enums::Format;
use crate::imports::{self as k, ProcessHeap};
use crate::medium::{self, HGLOBAL, ISTORAGE, ISTREAM, Medium};
use crate::old::base::{Vector, append, enumerate, give, push};
use crate::ptr::{self, GuestPtr, Monitor, addr_of};

const WM_DESTROY: u32 = 0x2;
const WM_RENDERFORMAT: u32 = 0x305;
const WM_RENDERALLFORMATS: u32 = 0x306;
const WM_DESTROYCLIPBOARD: u32 = 0x307;
const HWND_MESSAGE: u64 = nt_types::wide_s(narrow(u64::MAX - 2));

pub const DVASPECT_CONTENT: u32 = 1;
const DATADIR_GET: u32 = 1;
pub const DATA_S_SAMEFORMATETC: u32 = 0x0004_0130;
/// More formats than any program offers: an enumerator that never ends does
/// not hold the caller for ever.
const MAX_FORMATS: usize = 4096;

/// The data object on the clipboard.
struct Source {
    window: u64,
    thread: u32,
    object: Com,
    formats: Vector<Format>,
}

static SOURCE: Monitor<Option<Source>> = Monitor::new(None);
/// The TLS slot of the thread's clipboard window.
static WINDOW: AtomicU32 = AtomicU32::new(u32::MAX);

pub fn attach() -> bool {
    let s = k::TlsAlloc();
    WINDOW.store(s, Ordering::Relaxed);
    s != u32::MAX
}

/// `name` in UTF-16 with a NUL.
fn units<const N: usize>(name: &str) -> [u16; N] {
    let mut u = [0u16; N];
    for (d, c) in u.iter_mut().zip(name.encode_utf16()) {
        *d = c;
    }
    u
}

fn data_object_format() -> u32 {
    k::RegisterClipboardFormatW(GuestPtr::of(&mut units::<16>("DataObject")).cast())
}

fn private_format() -> u32 {
    k::RegisterClipboardFormatW(GuestPtr::of(&mut units::<20>("Ole Private Data")).cast())
}

/// The open clipboard.
struct Open;

impl Open {
    fn by(window: u64) -> Result<Open, u32> {
        if k::OpenClipboard(window) == 0 { Err(hr::CLIPBRD_E_CANT_OPEN) } else { Ok(Open) }
    }

    fn close(self) -> Result<(), u32> {
        core::mem::forget(self);
        if k::CloseClipboard() == 0 { Err(hr::CLIPBRD_E_CANT_CLOSE) } else { Ok(()) }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        k::CloseClipboard();
    }
}

// ------------------------------------------------------------ the window

/// The thread's window, or 0.
fn window() -> u64 {
    let s = WINDOW.load(Ordering::Relaxed);
    if s == u32::MAX { 0 } else { k::TlsGetValue(s) }
}

fn make_window() -> Result<u64, u32> {
    let w = window();
    if w != 0 {
        return Ok(w);
    }
    // The name of Windows' own (native run r1 of D1403).
    let mut name = units::<20>("CLIPBRDWNDCLASS");
    let mut class = WndClassExW {
        cb_size: size_of::<WndClassExW>() as u32,
        wnd_proc: narrow(window_proc as *const () as u64),
        class_name: narrow(name.as_ptr() as u64),
        ..Default::default()
    };
    // Refused when it is there already.
    k::RegisterClassExW(addr_of(&mut class));
    let w = k::CreateWindowExW(0, addr_of(&mut name), 0, 0, 0, 0, 0, 0, HWND_MESSAGE, 0, 0, 0);
    if w == 0 {
        return Err(hr::E_FAIL);
    }
    k::TlsSetValue(WINDOW.load(Ordering::Relaxed), w);
    Ok(w)
}

/// The thread's last `OleUninitialize`: its window goes. A data object that is
/// still there is neither asked for its data nor released, so a program that
/// wants them to stay calls `OleFlushClipboard` (native run r2).
pub fn end_thread() {
    let w = window();
    if w != 0 {
        core::mem::forget(SOURCE.with(|s| if s.as_ref().is_some_and(|s| s.window == w) { s.take() } else { None }));
        k::DestroyWindow(w);
        k::TlsSetValue(WINDOW.load(Ordering::Relaxed), 0);
    }
}

extern "system" fn window_proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    match m {
        WM_RENDERFORMAT => {
            let _ = render(h, wide(wp) as u32);
        }
        WM_RENDERALLFORMATS => {
            if let Ok(_open) = Open::by(h)
                && k::GetClipboardOwner() == h
            {
                render_all(h);
            }
        }
        WM_DESTROYCLIPBOARD => forget(h),
        WM_DESTROY => {
            forget(h);
            k::TlsSetValue(WINDOW.load(Ordering::Relaxed), 0);
        }
        _ => return k::DefWindowProcW(h, m, wide(wp), nt_types::wide_s(lp)),
    }
    0
}

/// Let the data object of window `w` go.
fn forget(w: u64) {
    let gone = SOURCE.with(|s| if s.as_ref().is_some_and(|s| s.window == w) { s.take() } else { None });
    // Its last release runs the program's code, outside the lock.
    drop(gone);
}

/// The medium of `etc` a clipboard handle is made from.
fn best(etc: &FormatEtc) -> Option<u32> {
    [medium::natural(u32::from(etc.cf_format)), ISTREAM, ISTORAGE].into_iter().find(|t| etc.tymed & t != 0)
}

/// Put format `cf` of the data object of window `w` on the clipboard.
fn render(w: u64, cf: u32) -> Result<(), u32> {
    let found = SOURCE.with(|s| {
        let s = s.as_ref().filter(|s| s.window == w)?;
        let f = s.formats.iter().find(|f| u32::from(f.etc.cf_format) == cf && best(&f.etc).is_some())?;
        Some((s.object.clone(), f.try_clone()))
    });
    let (object, format) = found.flatten().ok_or(hr::DV_E_FORMATETC)?;
    let format = format?;
    let tymed = best(&format.etc).ok_or(hr::DV_E_TYMED)?;
    let h = Medium::get(&object, &FormatEtc { tymed, ..format.in_place() })?.into_handle(cf)?;
    set(cf, h)
}

/// `SetClipboardData`; a handle it refuses is freed.
fn set(cf: u32, h: u64) -> Result<(), u32> {
    if k::SetClipboardData(cf, h) != 0 {
        return Ok(());
    }
    match medium::natural(cf) {
        HGLOBAL => drop(k::GlobalBlock::from_raw(h)),
        kind => medium::delete_gdi(kind, h),
    }
    Err(hr::CLIPBRD_E_CANT_SET)
}

fn render_all(w: u64) {
    let mut done = Vector::new_in(crate::old::base::HEAP);
    let all = SOURCE.with(|s| {
        let s = s.as_ref().filter(|s| s.window == w)?;
        distinct(&s.formats, &mut done).ok()
    });
    if all.flatten().is_some() {
        for cf in &done {
            // One that cannot be rendered is not there for a reader either.
            let _ = render(w, *cf);
        }
    }
}

/// Each clipboard format of `v` once, in its order.
fn distinct(v: &[Format], out: &mut Vector<u32>) -> Result<(), u32> {
    for f in v {
        let cf = u32::from(f.etc.cf_format);
        if cf != 0 && !out.contains(&cf) {
            push(out, cf)?;
        }
    }
    Ok(())
}

// ------------------------------------------------------------ setting

/// What `DataObject` has: the window, in as many bytes as the program's
/// handles (native run r1 of D1403).
fn window_block(w: u64) -> Result<u64, u32> {
    medium::new_global(medium::GMEM_MOVEABLE, size_of::<Ptr>() as u64, |p| ptr::write_ptr(p, w))
}

/// The formats `object` gives; one that says so has its class's in the
/// registry (native run r2, from `OleQueryCreateFromData`).
pub fn formats_of(object: &Com) -> Result<Vector<Format>, u32> {
    let mut list = 0;
    let code = invoke!(object.addr(), IDataObjectVtbl.enum_format_etc(DATADIR_GET, addr_of(&mut list)))?;
    let list = Com::from_raw(wide(list));
    if code == hr::OLE_S_USEREG {
        let mut clsid = [0u8; 16];
        let ole = object.query(&IID_IOLEOBJECT)?;
        invoke!(ole.addr(), IOleObjectVtbl.get_user_class_id(addr_of(&mut clsid)))?;
        return crate::classes::formats(&clsid, DATADIR_GET);
    }
    let list = list.ok_or(hr::E_POINTER)?;
    let mut v = Vector::new_in(crate::old::base::HEAP);
    while v.len() < MAX_FORMATS {
        let (mut etc, mut n) = (FormatEtc::default(), 0u32);
        if invoke!(list.addr(), IEnumVtbl.next(1u32, addr_of(&mut etc), addr_of(&mut n))) != OK {
            break;
        }
        let device = k::CoTaskBlock::from_raw(wide(etc.ptd));
        let f = Format::of(etc);
        drop(device);
        push(&mut v, f?)?;
    }
    Ok(v)
}

/// The words of `Ole Private Data`: a version, then format, aspect, index
/// and media of each entry that is for no particular device.
fn private_data(v: &[Format]) -> Result<Vector<u32>, u32> {
    let mut words = Vector::new_in(crate::old::base::HEAP);
    push(&mut words, PRIVATE_VERSION)?;
    for f in v.iter().filter(|f| !f.has_device()) {
        let e = &f.etc;
        append(&mut words, &[u32::from(e.cf_format), e.aspect, e.lindex as u32, e.tymed])?;
    }
    Ok(words)
}

const PRIVATE_VERSION: u32 = 0x314D_4C4F;

/// `HRESULT OleSetClipboard(LPDATAOBJECT pDataObj)`: NULL empties the
/// clipboard.
#[unsafe(no_mangle)]
pub extern "system" fn OleSetClipboard(object: Ptr) -> u32 {
    guest_common::object::code(set_clipboard(Com::of(wide(object))).map(|()| hr::S_OK))
}

fn set_clipboard(object: Option<Com>) -> Result<(), u32> {
    if crate::ole_count() == 0 {
        return Err(hr::CO_E_NOTINITIALIZED);
    }
    let w = make_window()?;
    let formats = object.as_ref().map(formats_of).transpose()?;
    let open = Open::by(w)?;
    // The last owner lets go of its data here; it may be this window.
    if k::EmptyClipboard() == 0 {
        return Err(hr::CLIPBRD_E_CANT_EMPTY);
    }
    if let (Some(object), Some(formats)) = (object, formats) {
        let mut each = Vector::new_in(crate::old::base::HEAP);
        distinct(&formats, &mut each)?;
        let words = private_data(&formats)?;
        let own = window_block(w)?;
        let old = SOURCE.with(|s| s.replace(Source { window: w, thread: k::GetCurrentThreadId(), object, formats }));
        drop(old);
        set(data_object_format(), own).inspect_err(|_| forget(w))?;
        for cf in each {
            // A handle of 0 means that the window renders it.
            k::SetClipboardData(cf, 0);
        }
        let n = size_of_val(&words[..]) as u64;
        let h = medium::new_global(medium::GMEM_MOVEABLE, n, |p| ptr::copy(p, words.as_ptr() as u64, n))?;
        set(private_format(), h)?;
    }
    open.close()
}

/// The data object of this thread, if it still is on the clipboard.
fn own_source() -> Option<(u64, Com)> {
    let me = k::GetCurrentThreadId();
    let (w, object) =
        SOURCE.with(|s| s.as_ref().filter(|s| s.thread == me).map(|s| (s.window, s.object.clone()))).flatten()?;
    (k::GetClipboardOwner() == w).then_some((w, object))
}

/// `HRESULT OleFlushClipboard(void)`: what the thread's data object offers
/// is put on the clipboard, and the object released. A thread without one there
/// has `E_FAIL` (native run r2).
#[unsafe(no_mangle)]
pub extern "system" fn OleFlushClipboard() -> u32 {
    let flush = || {
        // Not `CO_E_NOTINITIALIZED`, as from the others (D1403).
        if crate::ole_count() == 0 {
            return Err(hr::E_FAIL);
        }
        let (w, object) = own_source().ok_or(hr::E_FAIL)?;
        let open = Open::by(w)?;
        render_all(w);
        // The window has nothing behind it any more.
        set(data_object_format(), window_block(0)?)?;
        drop(object);
        forget(w);
        open.close()?;
        OK
    };
    guest_common::object::code(flush())
}

/// `HRESULT OleIsCurrentClipboard(IDataObject *pDataObj)`: S_FALSE when the
/// object is not the one this thread set, or no longer there.
#[unsafe(no_mangle)]
pub extern "system" fn OleIsCurrentClipboard(object: Ptr) -> u32 {
    let object = wide(object);
    if crate::ole_count() == 0 {
        return hr::CO_E_NOTINITIALIZED;
    }
    let current = object != 0 && own_source().is_some_and(|(_, o)| o.addr() == object);
    if current { hr::S_OK } else { hr::S_FALSE }
}

// ------------------------------------------------------------ getting

/// What `OleGetClipboard` gives.
#[derive(Debug)]
struct Paste {
    /// The data object itself, for the thread that set it.
    direct: Option<Com>,
}

impl Class for Paste {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [PasteVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_IDATAOBJECT).then_some(0)
    }
}

/// The formats on the open clipboard: the media `OleSetClipboard` told, and
/// whether it did; else what a handle of each format can be made into.
fn clipboard_formats() -> Result<(Vector<Format>, bool), u32> {
    let mut v = Vector::new_in(crate::old::base::HEAP);
    let private = private_format();
    let of = |cf: u32, aspect: u32, lindex: i32, tymed: u32| {
        Format::of(FormatEtc { cf_format: cf as u16, aspect, lindex, tymed, ..Default::default() })
    };
    let h = k::GetClipboardData(private);
    if h != 0 {
        let told = medium::with_global(h, |p, n| {
            let words = crate::old::base::array::<u32>(p, (n / 4) as usize);
            let mut words = words.iter();
            if words.next() != Some(PRIVATE_VERSION) {
                return Ok::<_, u32>(false);
            }
            while let (Some(cf), Some(aspect), Some(lindex), Some(tymed)) =
                (words.next(), words.next(), words.next(), words.next())
            {
                push(&mut v, of(cf, aspect, lindex as i32, tymed)?)?;
            }
            Ok(true)
        })??;
        if told {
            return Ok((v, true));
        }
    }
    let object = data_object_format();
    let mut cf = 0;
    while v.len() < MAX_FORMATS {
        cf = k::EnumClipboardFormats(cf);
        if cf == 0 {
            break;
        }
        if cf != private && cf != object {
            let tymed = match medium::natural(cf) {
                HGLOBAL => HGLOBAL | ISTREAM,
                own => own,
            };
            push(&mut v, of(cf, DVASPECT_CONTENT, -1, tymed)?)?;
        }
    }
    Ok((v, false))
}

/// The media on which data offered on `tymed` can be had: "any structured
/// data is available on any structured or flat medium, and any flat data is
/// available on any flat medium"; GDI's objects only on their own (Learn).
fn available(tymed: u32) -> u32 {
    if tymed & (HGLOBAL | ISTREAM | ISTORAGE) == 0 { tymed } else { tymed | HGLOBAL | ISTREAM }
}

/// Whether one of `v` gives what `etc` asks for: the media both have, those
/// the data were offered on before the others.
fn offered(v: &[Format], etc: &FormatEtc) -> Result<u32, u32> {
    let mut e = hr::DV_E_FORMATETC;
    for f in v.iter().filter(|f| f.etc.cf_format == etc.cf_format) {
        if f.etc.aspect != etc.aspect {
            e = hr::DV_E_DVASPECT;
        } else if f.etc.lindex != etc.lindex {
            e = hr::DV_E_LINDEX;
        } else {
            match [f.etc.tymed, available(f.etc.tymed)].map(|t| t & etc.tymed) {
                [0, 0] => e = hr::DV_E_TYMED,
                [0, t] | [t, _] => return Ok(t),
            }
        }
    }
    Err(e)
}

/// The media to ask a data object for when it does not have `tymed`: each
/// flat one is made of the other, and of a storage.
fn others(tymed: u32) -> impl Iterator<Item = u32> {
    let flat = tymed & (HGLOBAL | ISTREAM) != 0;
    [HGLOBAL | ISTREAM, ISTORAGE].into_iter().filter(move |_| flat)
}

impl Paste {
    /// The data for `etc`, on one of its media: the program's own object's,
    /// or the clipboard's.
    fn data(&self, etc: &FormatEtc) -> Result<Medium, u32> {
        let cf = u32::from(etc.cf_format);
        if let Some(o) = &self.direct {
            let first = Medium::get(o, etc);
            let Err(e) = first else { return first };
            if medium::natural(cf) != HGLOBAL {
                return Err(e);
            }
            let other = others(etc.tymed).find_map(|tymed| Medium::get(o, &FormatEtc { tymed, ..*etc }).ok());
            return other.ok_or(e)?.on(cf, etc.tymed);
        }
        let _open = Open::by(0)?;
        let (formats, told) = clipboard_formats()?;
        let tymed = match offered(&formats, etc) {
            // Learn: a storage is made of any block, though nothing says
            // that it is one.
            Err(hr::DV_E_TYMED) if !told && etc.tymed & ISTORAGE != 0 => ISTORAGE,
            r => r?,
        };
        match k::GetClipboardData(cf) {
            0 => Err(hr::CLIPBRD_E_BAD_DATA),
            h => Medium::copy_of(h, cf, tymed),
        }
    }
}

/// The `FORMATETC` a program passes; NULL is refused.
pub fn asked(etc: u64) -> Result<FormatEtc, u32> {
    if etc == 0 { Err(hr::E_INVALIDARG) } else { Ok(GuestPtr::<FormatEtc>::new(etc).read()) }
}

interface! {
    PasteVt: IDataObjectVtbl for Paste[0] {
        fn get_data(s, etc: P, out: P) {
            let e = asked(etc)?;
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            GuestPtr::<nt_types::abi::StgMedium>::new(out).write(Default::default());
            s.data(&e)?.give(out);
            OK
        }
        fn get_data_here(s, etc: P, out: P) {
            let e = asked(etc)?;
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            if let Some(o) = &s.direct
                && let Ok(c) = invoke!(o.addr(), IDataObjectVtbl.get_data_here(etc, out))
            {
                return Ok(c);
            }
            let place = GuestPtr::<nt_types::abi::StgMedium>::new(out).read().tymed;
            let from = if place == ISTORAGE { ISTORAGE } else { HGLOBAL };
            s.data(&FormatEtc { tymed: from, ..e })?.fill(out)?;
            OK
        }
        // The object behind it is not asked, and the medium is not looked at:
        // `GetData` may still refuse it (native run r2).
        fn query_get_data(s, etc: P) {
            let e = asked(etc)?;
            let formats = match &s.direct {
                Some(o) => formats_of(o)?,
                None => {
                    let _open = Open::by(0)?;
                    clipboard_formats()?.0
                }
            };
            match offered(&formats, &e) {
                Err(hr::DV_E_FORMATETC) => Err(hr::DV_E_CLIPFORMAT),
                Ok(_) | Err(hr::DV_E_TYMED) => OK,
                Err(e) => Err(e),
            }
        }
        fn get_canonical_format_etc(s, etc: P, out: P) {
            let e = asked(etc)?;
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            if let Some(o) = &s.direct {
                return invoke!(o.addr(), IDataObjectVtbl.get_canonical_format_etc(etc, out));
            }
            GuestPtr::<FormatEtc>::new(out).write(FormatEtc { ptd: 0, ..e });
            Ok(DATA_S_SAMEFORMATETC)
        }
        // Passed on, as every other call is (inferred): on Windows a data
        // cache on the clipboard answers `S_OK` (D1403).
        fn set_data(s, etc: P, medium: P, release: u32) {
            let o = s.direct.as_ref().ok_or(hr::E_NOTIMPL)?;
            invoke!(o.addr(), IDataObjectVtbl.set_data(etc, medium, release))
        }
        fn enum_format_etc(s, direction: u32, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            ptr::write_ptr(out, 0);
            let formats = match &s.direct {
                Some(o) if direction == DATADIR_GET => formats_of(o)?,
                Some(o) => return invoke!(o.addr(), IDataObjectVtbl.enum_format_etc(direction, out)),
                None if direction != DATADIR_GET => return Err(hr::E_NOTIMPL),
                None => {
                    let _open = Open::by(0)?;
                    clipboard_formats()?.0
                }
            };
            give(enumerate(formats), out)
        }
        fn d_advise(s, _etc: P, _advf: u32, _sink: P, connection: P) {
            if connection != 0 {
                ptr::write_u32(connection, 0);
            }
            Err(hr::OLE_E_ADVISENOTSUPPORTED)
        }
        fn d_unadvise(s, _connection: u32) {
            Err(hr::OLE_E_ADVISENOTSUPPORTED)
        }
        fn enum_d_advise(s, out: P) {
            if out != 0 {
                ptr::write_ptr(out, 0);
            }
            Err(hr::OLE_E_ADVISENOTSUPPORTED)
        }
    }
}

/// `HRESULT OleGetClipboard(LPDATAOBJECT *ppDataObj)`: also of a thread
/// without `OleInitialize` (native run r2).
#[unsafe(no_mangle)]
pub extern "system" fn OleGetClipboard(out: Ptr) -> u32 {
    let out = wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    ptr::write_ptr(out, 0);
    let made = create(Paste { direct: own_source().map(|(_, o)| o) }).map(|p| p.into_interface(0));
    guest_common::object::code(give(made, out))
}
