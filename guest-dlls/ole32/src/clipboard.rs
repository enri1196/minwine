//! The OLE clipboard over user32's (D1319, D1484).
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

use com::hr;
use guest_common::com::{Com, IAdviseSink, IDataObject, IEnumFORMATETC, IEnumSTATDATA, IOleObject};
use guest_common::message::{LParam, LResult, WParam};
use guest_common::object::{Item, OK, Shared, check, code, create};
use guest_common::{class, implement};
use nt_types::abi::{FormatEtc, StgMedium, WndClassExW};
use nt_types::{Ptr, narrow};

use crate::base::{HEAP, Kept, Vector, append, cleared, enumerate, give, push};
use crate::enums::Format;
use crate::handle::{HData, HMenu, HModule, Hwnd, WndProc};
use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::medium::{
    Content, GMEM_MOVEABLE, HGLOBAL, ISTORAGE, ISTREAM, Locked, Medium, global_from, global_of, natural,
};
use crate::ptr::{FnPtr, GuestPtr, GuestSlice, start_of};

const WM_DESTROY: u32 = 0x2;
const WM_RENDERFORMAT: u32 = 0x305;
const WM_RENDERALLFORMATS: u32 = 0x306;
const WM_DESTROYCLIPBOARD: u32 = 0x307;
const HWND_MESSAGE: Hwnd = Hwnd::from_wide(u64::MAX - 2);

pub const DVASPECT_CONTENT: u32 = 1;
const DATADIR_GET: u32 = 1;
pub const DATA_S_SAMEFORMATETC: u32 = 0x0004_0130;
/// More formats than any program offers: an enumerator that never ends does
/// not hold the caller for ever.
const MAX_FORMATS: usize = 4096;

/// A data object of the program's.
type Data = Shared<Kept<IDataObject>>;

/// The data object on the clipboard.
struct Source {
    window: Hwnd,
    thread: u32,
    object: Data,
    formats: Vector<Format>,
}

static SOURCE: RwLock<Option<Source>> = RwLock::new(None);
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
    k::RegisterClipboardFormatW(start_of(&units::<16>("DataObject")))
}

fn private_format() -> u32 {
    k::RegisterClipboardFormatW(start_of(&units::<20>("Ole Private Data")))
}

/// The open clipboard.
struct Open;

impl Open {
    fn by(window: Hwnd) -> Result<Open, u32> {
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

/// The thread's window, or NULL.
fn window() -> Hwnd {
    let s = WINDOW.load(Ordering::Relaxed);
    if s == u32::MAX { Hwnd::NULL } else { Hwnd::from_wide(k::TlsGetValue(s)) }
}

fn set_window(w: Hwnd) {
    k::TlsSetValue(WINDOW.load(Ordering::Relaxed), w.wide());
}

fn make_window() -> Result<Hwnd, u32> {
    let w = window();
    if !w.is_null() {
        return Ok(w);
    }
    // The name of Windows' own (native run r1 of D1403).
    let name = units::<20>("CLIPBRDWNDCLASS");
    let name = start_of(&name);
    let mut class = WndClassExW {
        cb_size: size_of::<WndClassExW>() as u32,
        wnd_proc: narrow(FnPtr::of(window_proc as WndProc).addr()),
        class_name: name.arg(),
        ..Default::default()
    };
    // Refused when it is there already.
    k::RegisterClassExW(GuestPtr::of(&mut class));
    let none = GuestPtr::null();
    let w =
        k::CreateWindowExW(0, name, none, 0, 0, 0, 0, 0, HWND_MESSAGE, HMenu::NULL, HModule::NULL, GuestPtr::null());
    if w.is_null() {
        return Err(hr::E_FAIL);
    }
    set_window(w);
    Ok(w)
}

/// The thread's last `OleUninitialize`: its window goes. A data object that is
/// still there is neither asked for its data nor released, so a program that
/// wants them to stay calls `OleFlushClipboard` (native run r2).
pub fn end_thread() {
    let w = window();
    if !w.is_null() {
        core::mem::forget(taken_from(w));
        k::DestroyWindow(w);
        set_window(Hwnd::NULL);
    }
}

extern "system" fn window_proc(w: Hwnd, message: u32, wp: WParam, lp: LParam) -> LResult {
    match message {
        WM_RENDERFORMAT => {
            // The program that asked finds the format without data.
            let _ = render(w, wp.uint());
        }
        WM_RENDERALLFORMATS => {
            if let Ok(_open) = Open::by(w)
                && k::GetClipboardOwner() == w
            {
                render_all(w);
            }
        }
        WM_DESTROYCLIPBOARD => forget(w),
        WM_DESTROY => {
            forget(w);
            set_window(Hwnd::NULL);
        }
        _ => return k::DefWindowProcW(w, message, wp, lp),
    }
    LResult::ZERO
}

/// The data object of window `w`, which is not on the clipboard any more.
fn taken_from(w: Hwnd) -> Option<Source> {
    let mut source = SOURCE.write();
    if source.as_ref().is_some_and(|s| s.window == w) { source.take() } else { None }
}

/// Let the data object of window `w` go. Its last release runs the program's
/// code, outside the lock.
fn forget(w: Hwnd) {
    drop(taken_from(w));
}

/// The medium of `etc` a clipboard handle is made from.
fn best(etc: &FormatEtc) -> Option<u32> {
    [natural(etc.cf_format.into()), ISTREAM, ISTORAGE].into_iter().find(|t| etc.tymed & t != 0)
}

/// Put format `cf` of the data object of window `w` on the clipboard.
fn render(w: Hwnd, cf: u32) -> Result<(), u32> {
    let (object, format) = {
        let source = SOURCE.read();
        let s = source.as_ref().filter(|s| s.window == w).ok_or(hr::DV_E_FORMATETC)?;
        let f = s.formats.iter().find(|f| u32::from(f.etc.cf_format) == cf && best(&f.etc).is_some());
        (s.object.clone(), f.ok_or(hr::DV_E_FORMATETC)?.try_clone()?)
    };
    let tymed = best(&format.etc).ok_or(hr::DV_E_TYMED)?;
    let medium = Medium::get(object.ptr(), &FormatEtc { tymed, ..format.in_place() })?;
    set(cf, medium.into_content(cf)?)
}

/// `SetClipboardData`; what it refuses is freed.
fn set(cf: u32, content: Content) -> Result<(), u32> {
    let h = content.into_handle();
    if !k::SetClipboardData(cf, h).is_null() {
        return Ok(());
    }
    drop(Content::from_handle(h, cf));
    Err(hr::CLIPBRD_E_CANT_SET)
}

fn render_all(w: Hwnd) {
    let mut each = Vector::new_in(HEAP);
    {
        let source = SOURCE.read();
        let Some(s) = source.as_ref().filter(|s| s.window == w) else { return };
        if distinct(&s.formats, &mut each).is_err() {
            return;
        }
    }
    for cf in each {
        // One that cannot be rendered is not there for a reader either.
        let _ = render(w, cf);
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
fn window_block(w: Hwnd) -> Result<Content, u32> {
    global_of::<Ptr>(GMEM_MOVEABLE, w.raw()).map(Content::Global)
}

/// The formats `object` gives; one that says so has its class's in the
/// registry (native run r2, from `OleQueryCreateFromData`).
pub fn formats_of(object: GuestPtr<IDataObject>) -> Result<Vector<Format>, u32> {
    let mut list = GuestPtr::null();
    let answer = check(object.enum_format_etc(DATADIR_GET, GuestPtr::of(&mut list)))?;
    let list = Com::<IEnumFORMATETC>::from_raw(list);
    if answer == hr::OLE_S_USEREG {
        let mut clsid = [0u8; 16];
        let ole = object.query::<IOleObject>()?;
        check(ole.ptr().get_user_class_id(GuestPtr::of(&mut clsid)))?;
        return crate::classes::formats(&clsid, DATADIR_GET);
    }
    let list = list.ok_or(hr::E_POINTER)?;
    let mut v = Vector::new_in(HEAP);
    while v.len() < MAX_FORMATS
        && let Ok(Some(etc)) = list.ptr().next_one()
    {
        let format = Format::of(etc);
        Format::undo(etc);
        push(&mut v, format?)?;
    }
    Ok(v)
}

/// `Ole Private Data`, in 32-bit words: a version, then format, aspect, index
/// and media of each entry that is for no particular device.
fn private_data(v: &[Format]) -> Result<Vector<u8>, u32> {
    let mut data = Vector::new_in(HEAP);
    append(&mut data, &PRIVATE_VERSION.to_le_bytes())?;
    for f in v.iter().filter(|f| !f.has_device()) {
        let e = &f.etc;
        for word in [u32::from(e.cf_format), e.aspect, e.lindex.cast_unsigned(), e.tymed] {
            append(&mut data, &word.to_le_bytes())?;
        }
    }
    Ok(data)
}

const PRIVATE_VERSION: u32 = 0x314D_4C4F;

/// `HRESULT OleSetClipboard(LPDATAOBJECT pDataObj)`: NULL empties the
/// clipboard.
#[unsafe(no_mangle)]
pub extern "system" fn OleSetClipboard(object: GuestPtr<IDataObject>) -> u32 {
    code(set_clipboard(object).map(|()| hr::S_OK))
}

fn set_clipboard(object: GuestPtr<IDataObject>) -> Result<(), u32> {
    if crate::ole_count() == 0 {
        return Err(hr::CO_E_NOTINITIALIZED);
    }
    let w = make_window()?;
    let offer = match Com::of(object) {
        Some(object) => {
            let object = Kept::new(object)?;
            let formats = formats_of(object.ptr())?;
            Some((object, formats))
        }
        None => None,
    };
    let open = Open::by(w)?;
    // The last owner lets go of its data here; it may be this window.
    if k::EmptyClipboard() == 0 {
        return Err(hr::CLIPBRD_E_CANT_EMPTY);
    }
    if let Some((object, formats)) = offer {
        let mut each = Vector::new_in(HEAP);
        distinct(&formats, &mut each)?;
        let private = private_data(&formats)?;
        let own = window_block(w)?;
        let source = Source { window: w, thread: k::GetCurrentThreadId(), object, formats };
        let old = {
            let mut now = SOURCE.write();
            now.replace(source)
        };
        drop(old);
        set(data_object_format(), own).inspect_err(|_| forget(w))?;
        for cf in each {
            // A handle of NULL means that the window renders it.
            k::SetClipboardData(cf, HData::NULL);
        }
        set(private_format(), Content::Global(global_from(&private)?))?;
    }
    open.close()
}

/// The data object of this thread and its window, if it still is on the
/// clipboard.
fn own_source() -> Option<(Hwnd, Data)> {
    let me = k::GetCurrentThreadId();
    let (w, object) = {
        let source = SOURCE.read();
        let s = source.as_ref().filter(|s| s.thread == me)?;
        (s.window, s.object.clone())
    };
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
        // The object's code ran, and may have set another one.
        let old = {
            let mut source = SOURCE.write();
            let same = source.as_ref().is_some_and(|s| core::ptr::eq(&*s.object, &*object));
            if same { source.take() } else { None }
        };
        if old.is_some() {
            // The window has nothing behind it any more.
            set(data_object_format(), window_block(Hwnd::NULL)?)?;
        }
        drop((old, object));
        open.close()?;
        OK
    };
    code(flush())
}

/// `HRESULT OleIsCurrentClipboard(IDataObject *pDataObj)`: S_FALSE when the
/// object is not the one this thread set, or no longer there.
#[unsafe(no_mangle)]
pub extern "system" fn OleIsCurrentClipboard(object: GuestPtr<IDataObject>) -> u32 {
    if crate::ole_count() == 0 {
        return hr::CO_E_NOTINITIALIZED;
    }
    let current = !object.is_null() && own_source().is_some_and(|(_, o)| o.ptr() == object);
    if current { hr::S_OK } else { hr::S_FALSE }
}

// ------------------------------------------------------------ getting

/// What `OleGetClipboard` gives.
#[derive(Debug)]
struct Paste {
    /// The data object itself, for the thread that set it.
    direct: Option<Com<IDataObject>>,
}

class! { Paste in ProcessHeap { IDataObject } }

/// The formats on the open clipboard: the media `OleSetClipboard` told, and
/// whether it did; else what a handle of each format can be made into.
fn clipboard_formats() -> Result<(Vector<Format>, bool), u32> {
    let mut v = Vector::new_in(HEAP);
    let private = private_format();
    let of = |cf: u32, aspect: u32, lindex: i32, tymed: u32| {
        Format::of(FormatEtc { cf_format: cf as u16, aspect, lindex, tymed, ..Default::default() })
    };
    let h = k::GetClipboardData(private);
    if !h.is_null() {
        let block = Locked::of(h.into())?;
        let mut words = GuestSlice::<u32>::new(block.bytes().ptr().cast(), block.bytes().len() / 4).iter();
        if words.next() == Some(PRIVATE_VERSION) {
            while let (Some(cf), Some(aspect), Some(lindex), Some(tymed)) =
                (words.next(), words.next(), words.next(), words.next())
            {
                push(&mut v, of(cf, aspect, lindex.cast_signed(), tymed)?)?;
            }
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
            let tymed = match natural(cf) {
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
        if let Some(object) = &self.direct {
            let first = Medium::get(object.ptr(), etc);
            let Err(e) = first else { return first };
            if natural(cf) != HGLOBAL {
                return Err(e);
            }
            let other =
                others(etc.tymed).find_map(|tymed| Medium::get(object.ptr(), &FormatEtc { tymed, ..*etc }).ok());
            return other.ok_or(e)?.on(cf, etc.tymed);
        }
        let _open = Open::by(Hwnd::NULL)?;
        let (formats, told) = clipboard_formats()?;
        let tymed = match offered(&formats, etc) {
            // Learn: a storage is made of any block, though nothing says
            // that it is one.
            Err(hr::DV_E_TYMED) if !told && etc.tymed & ISTORAGE != 0 => ISTORAGE,
            r => r?,
        };
        let h = k::GetClipboardData(cf);
        if h.is_null() { Err(hr::CLIPBRD_E_BAD_DATA) } else { Medium::copy_of(h, cf, tymed) }
    }

    /// The formats there are.
    fn formats(&self) -> Result<Vector<Format>, u32> {
        match &self.direct {
            Some(object) => formats_of(object.ptr()),
            None => {
                let _open = Open::by(Hwnd::NULL)?;
                Ok(clipboard_formats()?.0)
            }
        }
    }
}

/// The `FORMATETC` a program passes; NULL is refused.
pub fn asked(etc: GuestPtr<FormatEtc>) -> Result<FormatEtc, u32> {
    if etc.is_null() { Err(hr::E_INVALIDARG) } else { Ok(etc.read()) }
}

implement! {
    IDataObject for Paste {
        fn get_data(s: Uncounted, format: GuestPtr<FormatEtc>, out: GuestPtr<StgMedium>) {
            let format = asked(format)?;
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            out.write(StgMedium::default());
            let s = s.shared();
            s.data(&format)?.give(out);
            OK
        }

        fn get_data_here(s: Uncounted, format: GuestPtr<FormatEtc>, medium: GuestPtr<StgMedium>) {
            let etc = asked(format)?;
            if medium.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let to = medium.read();
            let s = s.shared();
            if let Some(object) = &s.direct
                && let Ok(answer) = check(object.ptr().get_data_here(format, medium))
            {
                return Ok(answer);
            }
            let from = if to.tymed == ISTORAGE { ISTORAGE } else { HGLOBAL };
            s.data(&FormatEtc { tymed: from, ..etc })?.fill(&to)?;
            OK
        }

        // The object behind it is not asked, and the medium is not looked at:
        // `GetData` may still refuse it (native run r2).
        fn query_get_data(s: Uncounted, format: GuestPtr<FormatEtc>) {
            let etc = asked(format)?;
            let s = s.shared();
            match offered(&s.formats()?, &etc) {
                Err(hr::DV_E_FORMATETC) => Err(hr::DV_E_CLIPFORMAT),
                Ok(_) | Err(hr::DV_E_TYMED) => OK,
                Err(e) => Err(e),
            }
        }

        fn get_canonical_format_etc(s: Uncounted, format: GuestPtr<FormatEtc>, out: GuestPtr<FormatEtc>) {
            let etc = asked(format)?;
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            if s.direct.is_some() {
                let s = s.shared();
                let object = s.direct.as_ref().ok_or(hr::E_UNEXPECTED)?;
                return check(object.ptr().get_canonical_format_etc(format, out));
            }
            out.write(FormatEtc { ptd: 0, ..etc });
            Ok(DATA_S_SAMEFORMATETC)
        }

        // Passed on, as every other call is (inferred): on Windows a data
        // cache on the clipboard answers `S_OK` (D1403).
        fn set_data(s, format: GuestPtr<FormatEtc>, medium: GuestPtr<StgMedium>, release: u32) {
            let object = s.direct.as_ref().ok_or(hr::E_NOTIMPL)?;
            check(object.ptr().set_data(format, medium, release))
        }

        fn enum_format_etc(s: Uncounted, direction: u32, out: GuestPtr<GuestPtr<IEnumFORMATETC>>) {
            cleared(out)?;
            let s = s.shared();
            match &s.direct {
                _ if direction == DATADIR_GET => give(enumerate(s.formats()?), out),
                Some(object) => check(object.ptr().enum_format_etc(direction, out)),
                None => Err(hr::E_NOTIMPL),
            }
        }

        fn d_advise(
            s: Uncounted, _format: GuestPtr<FormatEtc>, _advf: u32, _sink: GuestPtr<IAdviseSink>,
            connection: GuestPtr<u32>,
        ) {
            if !connection.is_null() {
                connection.write(0);
            }
            Err(hr::OLE_E_ADVISENOTSUPPORTED)
        }

        fn d_unadvise(s: Uncounted, _connection: u32) {
            Err(hr::OLE_E_ADVISENOTSUPPORTED)
        }

        fn enum_d_advise(s: Uncounted, out: GuestPtr<GuestPtr<IEnumSTATDATA>>) {
            if !out.is_null() {
                out.write(GuestPtr::null());
            }
            Err(hr::OLE_E_ADVISENOTSUPPORTED)
        }
    }
}

/// `HRESULT OleGetClipboard(LPDATAOBJECT *ppDataObj)`: also of a thread
/// without `OleInitialize` (native run r2).
#[unsafe(no_mangle)]
pub extern "system" fn OleGetClipboard(out: GuestPtr<GuestPtr<IDataObject>>) -> u32 {
    let paste = || {
        cleared(out)?;
        let direct = own_source().map(|(_, object)| object.com());
        give(create(Paste { direct }).map(Shared::into_com), out)
    };
    code(paste())
}
