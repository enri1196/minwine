//! Original uxtheme (D437, D1121): the functions Notepad++ 8.9.9 and
//! SumatraPDF 3.6.1 import and the rest Delphi's VCL looks up, with visual
//! styles off.
//!
//! minwine has no visual styles, so this DLL is Windows with the classic
//! theme, a state programs must handle: OpenThemeData gives no theme, the
//! functions that take one refuse every handle with E_HANDLE, SetWindowTheme
//! and EnableThemeDialogTexture change nothing that can be seen, and the
//! functions that work without a theme on Windows work here:
//! DrawThemeParentBackground has the parent paint into the child's DC through
//! WM_ERASEBKGND and WM_PRINTCLIENT, and the buffered animation gives a
//! buffer whose final state is drawn at once (no cross-fade is played). The
//! checks are `controls::theme`'s; DC origins came with D438.
#![no_std]
#![allow(non_snake_case)]

use nt_types::Ptr;
use nt_types::SPtr;
mod imports;

use controls::theme::{self as th, AnimationArgs, Format, Rect};
use core::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use imports as im;
use nt_types::abi::{self, BpAnimationParams, BpPaintParams, Point};

guest_common::dll_entry!();

const S_OK: u32 = 0;
const E_HANDLE: u32 = 0x8007_0006;
const E_INVALIDARG: u32 = 0x8007_0057;
const E_POINTER: u32 = 0x8000_4003;
/// `HRESULT_FROM_WIN32(ERROR_NOT_FOUND)`: no class of the list matches.
const E_PROP_ID_UNSUPPORTED: u32 = 0x8007_0490;
/// `HRESULT_FROM_WIN32(ERROR_INVALID_WINDOW_HANDLE)`.
const E_INVALID_WINDOW: u32 = 0x8007_0578;

const GWL_STYLE: i32 = -16;
const WS_CHILD: u32 = 0x4000_0000;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_PRINTCLIENT: u32 = 0x0318;
const WM_THEMECHANGED: u32 = 0x031A;
const PRF_CLIENT: u64 = 0x4;
const SRCCOPY: u32 = 0x00CC_0020;

// ------------------------------------------------------------ diagnostics

use guest_common::log::log;

/// Diagnostics already written, one bit each.
static NOTED: AtomicU32 = AtomicU32::new(0);

fn note_once(bit: u32, parts: &[&[u8]]) {
    if NOTED.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        log(parts);
    }
}

fn read_rect(at: u64) -> Rect {
    let r = GuestPtr::<abi::Rect>::new(at).read();
    Rect { l: r.left, t: r.top, r: r.right, b: r.bottom }
}

// ------------------------------------------------------------ themes

/// `HTHEME OpenThemeData(HWND, LPCWSTR pszClassList)`: no visual style is
/// active, so no class matches: NULL with E_PROP_ID_UNSUPPORTED, or
/// E_POINTER for a NULL list (D437).
#[unsafe(no_mangle)]
pub extern "system" fn OpenThemeData(_hwnd: SPtr, list: Ptr) -> u64 {
    let list = nt_types::wide(list);
    ptr::set_last_error(if list == 0 { E_POINTER } else { E_PROP_ID_UNSUPPORTED });
    0
}

/// `HRESULT CloseThemeData(HTHEME)`: OpenThemeData hands out no theme, so
/// every handle is E_HANDLE.
#[unsafe(no_mangle)]
pub extern "system" fn CloseThemeData(_theme: Ptr) -> u32 {
    E_HANDLE
}

/// `HRESULT DrawThemeBackground(HTHEME, HDC, int, int, LPCRECT, LPCRECT)`
#[unsafe(no_mangle)]
pub extern "system" fn DrawThemeBackground(_t: Ptr, _dc: SPtr, _part: i32, _state: i32, _r: Ptr, _clip: Ptr) -> u32 {
    E_HANDLE
}

/// `HRESULT DrawThemeTextEx(HTHEME, HDC, int, int, LPCWSTR, int, DWORD,
/// LPRECT, const DTTOPTS *)`
#[unsafe(no_mangle)]
pub extern "system" fn DrawThemeTextEx(
    _t: Ptr,
    _dc: SPtr,
    _part: i32,
    _state: i32,
    _text: Ptr,
    _n: i32,
    _flags: u32,
    _r: Ptr,
    _opts: Ptr,
) -> u32 {
    E_HANDLE
}

/// `HRESULT GetThemeBackgroundContentRect(HTHEME, HDC, int, int, LPCRECT,
/// LPRECT)`: the output is left alone.
#[unsafe(no_mangle)]
pub extern "system" fn GetThemeBackgroundContentRect(
    _t: Ptr,
    _dc: SPtr,
    _part: i32,
    _state: i32,
    _bounds: Ptr,
    _out: Ptr,
) -> u32 {
    E_HANDLE
}

/// `HRESULT GetThemeColor(HTHEME, int, int, int, COLORREF *)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThemeColor(_t: Ptr, _part: i32, _state: i32, _prop: i32, _out: Ptr) -> u32 {
    E_HANDLE
}

/// `HRESULT GetThemeFont(HTHEME, HDC, int, int, int, LOGFONTW *)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThemeFont(_t: Ptr, _dc: SPtr, _part: i32, _state: i32, _prop: i32, _out: Ptr) -> u32 {
    E_HANDLE
}

/// `HRESULT GetThemePartSize(HTHEME, HDC, int, int, LPCRECT, THEMESIZE,
/// SIZE *)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThemePartSize(
    _t: Ptr,
    _dc: SPtr,
    _part: i32,
    _state: i32,
    _r: Ptr,
    _size: u32,
    _out: Ptr,
) -> u32 {
    E_HANDLE
}

/// `HRESULT GetThemeTransitionDuration(HTHEME, int, int, int, int, DWORD *)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThemeTransitionDuration(
    _t: Ptr,
    _part: i32,
    _from: i32,
    _to: i32,
    _prop: i32,
    _out: Ptr,
) -> u32 {
    E_HANDLE
}

/// Functions of a theme handle: OpenThemeData hands out none, so each
/// answers E_HANDLE and leaves its outputs alone (D437, D1121).
macro_rules! refuse {
    ($($(#[$m:meta])* $name:ident($($t:ty),*);)*) => {
        $(
            $(#[$m])*
            #[unsafe(no_mangle)]
            pub extern "system" fn $name($(_: $t),*) -> u32 {
                E_HANDLE
            }
        )*
    };
}

refuse! {
    /// `(HTHEME, HDC, int part, int state, LPCRECT, const DTBGOPTS *)`
    DrawThemeBackgroundEx(Ptr, SPtr, i32, i32, Ptr, Ptr);
    /// `(HTHEME, HDC, int, int, LPCRECT, UINT edge, UINT flags, LPRECT)`
    DrawThemeEdge(Ptr, SPtr, i32, i32, Ptr, u32, u32, Ptr);
    /// `(HTHEME, HDC, int, int, LPCRECT, HIMAGELIST, int)`
    DrawThemeIcon(Ptr, SPtr, i32, i32, Ptr, Ptr, i32);
    /// `(HTHEME, HDC, int, int, LPCWSTR, int, DWORD, DWORD, LPCRECT)`
    DrawThemeText(Ptr, SPtr, i32, i32, Ptr, i32, u32, u32, Ptr);
    /// `(HTHEME, int, int, int prop, ULONG flags, HBITMAP *)`
    GetThemeBitmap(Ptr, i32, i32, i32, u32, Ptr);
    /// `(HTHEME, HDC, int, int, LPCRECT, LPRECT)`
    GetThemeBackgroundExtent(Ptr, SPtr, i32, i32, Ptr, Ptr);
    /// `(HTHEME, HDC, int, int, LPCRECT, HRGN *)`
    GetThemeBackgroundRegion(Ptr, SPtr, i32, i32, Ptr, Ptr);
    /// `(HTHEME, int, int, int prop, BOOL *)`
    GetThemeBool(Ptr, i32, i32, i32, Ptr);
    /// `(HTHEME, int, int, int prop, int *)`
    GetThemeEnumValue(Ptr, i32, i32, i32, Ptr);
    /// `(HTHEME, int, int, int prop, LPWSTR, int)`
    GetThemeFilename(Ptr, i32, i32, i32, Ptr, i32);
    /// `(HTHEME, int, int, int prop, int *)`
    GetThemeInt(Ptr, i32, i32, i32, Ptr);
    /// `(HTHEME, int, int, int prop, INTLIST *)`
    GetThemeIntList(Ptr, i32, i32, i32, Ptr);
    /// `(HTHEME, HDC, int, int, int prop, LPCRECT, MARGINS *)`
    GetThemeMargins(Ptr, SPtr, i32, i32, i32, Ptr, Ptr);
    /// `(HTHEME, HDC, int, int, int prop, int *)`
    GetThemeMetric(Ptr, SPtr, i32, i32, i32, Ptr);
    /// `(HTHEME, int, int, int prop, POINT *)`
    GetThemePosition(Ptr, i32, i32, i32, Ptr);
    /// `(HTHEME, int, int, int prop, PROPERTYORIGIN *)`
    GetThemePropertyOrigin(Ptr, i32, i32, i32, Ptr);
    /// `(HTHEME, int, int, int prop, LPRECT)`
    GetThemeRect(Ptr, i32, i32, i32, Ptr);
    /// `(HTHEME, int, int, int prop, void **, DWORD *, HINSTANCE)`
    GetThemeStream(Ptr, i32, i32, i32, Ptr, Ptr, SPtr);
    /// `(HTHEME, int, int, int prop, LPWSTR, int)`
    GetThemeString(Ptr, i32, i32, i32, Ptr, i32);
    /// `(HTHEME, int font, LOGFONTW *)`
    GetThemeSysFont(Ptr, i32, Ptr);
    /// `(HTHEME, int, int *)`
    GetThemeSysInt(Ptr, i32, Ptr);
    /// `(HTHEME, int, LPWSTR, int)`
    GetThemeSysString(Ptr, i32, Ptr, i32);
    /// `(HTHEME, HDC, int, int, LPCWSTR, int, DWORD, LPCRECT, LPRECT)`
    GetThemeTextExtent(Ptr, SPtr, i32, i32, Ptr, i32, u32, Ptr, Ptr);
    /// `(HTHEME, HDC, int, int, TEXTMETRICW *)`
    GetThemeTextMetrics(Ptr, SPtr, i32, i32, Ptr);
    /// `(HTHEME, HDC, int, int, DWORD, LPCRECT, HRGN, POINT by value, WORD *)`:
    /// the POINT is two arguments on x86 and one on x64.
    HitTestThemeBackground(Ptr, SPtr, i32, i32, u32, Ptr, SPtr, Point, Ptr);
}

/// A question about a theme handle that is a BOOL: no.
macro_rules! no {
    ($($(#[$m:meta])* $name:ident($($t:ty),*);)*) => {
        $(
            $(#[$m])*
            #[unsafe(no_mangle)]
            pub extern "system" fn $name($(_: $t),*) -> u32 {
                0
            }
        )*
    };
}

no! {
    /// `BOOL IsThemeActive(void)`: visual styles are off (D437).
    IsThemeActive();
    /// `BOOL IsAppThemed(void)`
    IsAppThemed();
    /// `BOOL IsThemePartDefined(HTHEME, int, int)`
    IsThemePartDefined(Ptr, i32, i32);
    /// `BOOL IsThemeBackgroundPartiallyTransparent(HTHEME, int, int)`
    IsThemeBackgroundPartiallyTransparent(Ptr, i32, i32);
    /// `BOOL IsThemeDialogTextureEnabled(HWND)`
    IsThemeDialogTextureEnabled(SPtr);
}

/// `BOOL IsCompositionActive(void)`: composition is on (D437, as dwmapi's
/// DwmIsCompositionEnabled answers).
#[unsafe(no_mangle)]
pub extern "system" fn IsCompositionActive() -> u32 {
    1
}

/// `HTHEME OpenThemeDataEx(HWND, LPCWSTR, DWORD)`: as OpenThemeData.
#[unsafe(no_mangle)]
pub extern "system" fn OpenThemeDataEx(hwnd: SPtr, list: Ptr, _flags: u32) -> u64 {
    OpenThemeData(hwnd, list)
}

/// `HTHEME OpenThemeDataForDpi(HWND, LPCWSTR, UINT)`: as OpenThemeData.
#[unsafe(no_mangle)]
pub extern "system" fn OpenThemeDataForDpi(hwnd: SPtr, list: Ptr, _dpi: u32) -> u64 {
    OpenThemeData(hwnd, list)
}

/// `HTHEME GetWindowTheme(HWND)`: no window has opened a theme.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowTheme(_hwnd: SPtr) -> u64 {
    0
}

/// `HRESULT EnableTheming(BOOL)`: styles are off either way.
#[unsafe(no_mangle)]
pub extern "system" fn EnableTheming(_enable: u32) -> u32 {
    S_OK
}

/// STAP_ALLOW_NONCLIENT and STAP_ALLOW_CONTROLS, what a process starts
/// with.
static APP_PROPERTIES: AtomicU32 = AtomicU32::new(3);

/// `DWORD GetThemeAppProperties(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThemeAppProperties() -> u32 {
    APP_PROPERTIES.load(Ordering::Relaxed)
}

/// `void SetThemeAppProperties(DWORD)`: kept for GetThemeAppProperties.
#[unsafe(no_mangle)]
pub extern "system" fn SetThemeAppProperties(flags: u32) {
    APP_PROPERTIES.store(flags, Ordering::Relaxed);
}

/// `HRESULT GetCurrentThemeName(LPWSTR, int, LPWSTR, int, LPWSTR, int)`:
/// no style is active.
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentThemeName(_: Ptr, _: i32, _: Ptr, _: i32, _: Ptr, _: i32) -> u32 {
    E_PROP_ID_UNSUPPORTED
}

/// `HRESULT GetThemeDocumentationProperty(LPCWSTR file, LPCWSTR name,
/// LPWSTR, int)`: there are no style files.
#[unsafe(no_mangle)]
pub extern "system" fn GetThemeDocumentationProperty(_file: Ptr, _name: Ptr, _out: Ptr, _n: i32) -> u32 {
    E_PROP_ID_UNSUPPORTED
}

/// A system metric with the theme handle's rule: Learn has a NULL handle
/// ask the system itself. Any other one is stale, with E_HANDLE as the
/// last error.
fn of_system<T: Default>(theme: Ptr, ask: impl FnOnce() -> T) -> T {
    if nt_types::wide(theme) != 0 {
        ptr::set_last_error(E_HANDLE);
        return T::default();
    }
    ask()
}

/// `COLORREF GetThemeSysColor(HTHEME, int)`: GetSysColor's.
#[unsafe(no_mangle)]
pub extern "system" fn GetThemeSysColor(theme: Ptr, id: i32) -> u32 {
    of_system(theme, || im::GetSysColor(id))
}

/// `HBRUSH GetThemeSysColorBrush(HTHEME, int)`: a brush the caller
/// deletes, of GetSysColor's colour.
#[unsafe(no_mangle)]
pub extern "system" fn GetThemeSysColorBrush(theme: Ptr, id: i32) -> u64 {
    of_system(theme, || im::CreateSolidBrush(im::GetSysColor(id)))
}

/// `int GetThemeSysSize(HTHEME, int)`: GetSystemMetrics'.
#[unsafe(no_mangle)]
pub extern "system" fn GetThemeSysSize(theme: Ptr, id: i32) -> i32 {
    of_system(theme, || im::GetSystemMetrics(id))
}

/// `BOOL GetThemeSysBool(HTHEME, int)`: TMT_FLATMENUS (1001), the only one,
/// is SPI_GETFLATMENU.
#[unsafe(no_mangle)]
pub extern "system" fn GetThemeSysBool(theme: Ptr, id: i32) -> u32 {
    const TMT_FLATMENUS: i32 = 1001;
    const SPI_GETFLATMENU: u32 = 0x1022;
    of_system(theme, || {
        let mut flat = 0u32;
        if id == TMT_FLATMENUS {
            im::SystemParametersInfoW(SPI_GETFLATMENU, 0, ptr::addr_of(&mut flat), 0);
        }
        flat
    })
}

/// `HRESULT SetWindowTheme(HWND, LPCWSTR pszSubAppName, LPCWSTR
/// pszSubIdList)`: the window is sent WM_THEMECHANGED, as Learn says, and
/// only it (Wine 11.22 too); a window that does not exist is E_HANDLE. The
/// names are not kept: without visual styles nothing reads them (D437).
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowTheme(hwnd: SPtr, _app: Ptr, _ids: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    if im::IsWindow(hwnd) == 0 {
        return E_HANDLE;
    }
    im::SendMessageW(hwnd, WM_THEMECHANGED, 0, 0);
    S_OK
}

/// `HRESULT EnableThemeDialogTexture(HWND, DWORD)`: without visual styles a
/// dialog has no texture to enable, so any flags are S_OK and nothing is
/// sent (Wine 11.22 the same); a window that does not exist is
/// `HRESULT_FROM_WIN32(ERROR_INVALID_WINDOW_HANDLE)`.
#[unsafe(no_mangle)]
pub extern "system" fn EnableThemeDialogTexture(hwnd: SPtr, _flags: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    if im::IsWindow(hwnd) == 0 {
        return E_INVALID_WINDOW;
    }
    S_OK
}

// ------------------------------------------------------------ the parent's background

/// `HRESULT DrawThemeParentBackground(HWND, HDC, const RECT *)`: the
/// parent paints the part of itself the child covers through WM_ERASEBKGND
/// then WM_PRINTCLIENT(PRF_CLIENT), handed the child's own DC with its
/// origin moved to the parent's client origin and its clip narrowed to the
/// rectangle (child client coordinates) when one is given; the DC's state
/// is saved and restored around it (D437, D438). A window that is not a
/// child, or has no parent, is S_OK with nothing sent (Wine 11.22 the
/// same).
#[unsafe(no_mangle)]
pub extern "system" fn DrawThemeParentBackground(hwnd: SPtr, hdc: SPtr, prc: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let hdc = nt_types::wide_s(hdc);
    let prc = nt_types::wide(prc);
    if im::GetWindowLongW(hwnd, GWL_STYLE) & WS_CHILD == 0 {
        return S_OK;
    }
    let parent = im::GetParent(hwnd);
    if parent == 0 {
        return S_OK;
    }
    if hdc == 0 {
        return E_INVALIDARG;
    }
    let mut origin = Point::default();
    im::MapWindowPoints(hwnd, parent, ptr::addr_of(&mut origin), 1);
    let saved = im::SaveDC(hdc);
    if saved == 0 {
        return E_INVALIDARG;
    }
    if prc != 0 {
        let r = read_rect(prc);
        im::IntersectClipRect(hdc, r.l, r.t, r.r, r.b);
    }
    // Parent client coordinates: its origin lands at the child's.
    im::OffsetWindowOrgEx(hdc, origin.x, origin.y, 0);
    im::SendMessageW(parent, WM_ERASEBKGND, hdc, 0);
    im::SendMessageW(parent, WM_PRINTCLIENT, hdc, PRF_CLIENT);
    im::RestoreDC(hdc, saved);
    S_OK
}

// ------------------------------------------------------------ buffered animation

/// A live animation buffer. `handle` is 0 when free, [`BUSY`] while being
/// filled or ended, else the handle given out.
struct Slot {
    handle: AtomicU64,
    mem: AtomicU64,
    bitmap: AtomicU64,
    old: AtomicU64,
    target: AtomicU64,
    rect: [AtomicI32; 4],
    /// BP_PAINTPARAMS' excluded rectangle (`has_exclude`) and blend
    /// function (`blend`, 0 for none: AC_SRC_OVER with SourceConstantAlpha
    /// 0 is no blend worth keeping), applied by the final copy (D438).
    has_exclude: AtomicU32,
    exclude: [AtomicI32; 4],
    blend: AtomicU32,
}

const BUSY: u64 = u64::MAX;
const SLOTS: usize = 64;

#[allow(clippy::declare_interior_mutable_const)]
const FREE: Slot = Slot {
    handle: AtomicU64::new(0),
    mem: AtomicU64::new(0),
    bitmap: AtomicU64::new(0),
    old: AtomicU64::new(0),
    target: AtomicU64::new(0),
    rect: [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)],
    has_exclude: AtomicU32::new(0),
    exclude: [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)],
    blend: AtomicU32::new(0),
};
static TABLE: [Slot; SLOTS] = [FREE; SLOTS];
/// Handles are `(serial << 8) | (slot + 1)`, so a stale one is refused.
static SERIAL: AtomicU64 = AtomicU64::new(1);

const NOTE_ANIMATION: u32 = 1;
const NOTE_FULL: u32 = 8;

/// The buffer's bitmap in `format`, `w` by `h`.
fn buffer_bitmap(target: u64, format: Format, w: i32, h: i32) -> u64 {
    let (top_down, bits) = match format {
        Format::Compatible => return im::CreateCompatibleBitmap(target, w, h),
        Format::Dib => (false, 32u16),
        Format::TopDownDib => (true, 32),
        Format::TopDownMonoDib => (true, 1),
    };
    // Two palette entries, black and white, for 1 bit.
    let mut info = abi::BitmapInfo2 {
        header: abi::BitmapInfoHeader {
            size: size_of::<abi::BitmapInfoHeader>() as u32,
            width: w,
            height: if top_down { -h } else { h },
            planes: 1,
            bit_count: bits,
            ..Default::default()
        },
        colors: [0, 0x00FF_FFFF],
    };
    let mut out = 0u64;
    im::CreateDIBSection(target, ptr::addr_of(&mut info), 0, ptr::addr_of(&mut out), 0, 0)
}

/// `HANIMATIONBUFFER BeginBufferedAnimation(HWND, HDC hdcTarget, const RECT
/// *prcTarget, BP_BUFFERFORMAT, BP_PAINTPARAMS *, BP_ANIMATIONPARAMS *, HDC
/// *phdcFrom, HDC *phdcTo)`: a buffer the target rectangle's size whose DC
/// uses the target's coordinates (its viewport origin, D438); the final
/// state is drawn at once whatever the duration, so `*phdcFrom` is NULL
/// and `*phdcTo` the buffer, Learn's zero-duration form, and
/// EndBufferedAnimation copies it to the target, outside the excluded
/// rectangle and through the blend function when BP_PAINTPARAMS gives
/// them. A nonzero duration is written once as a diagnostic: no cross-fade
/// is played. NULL is the documented failure, which the caller handles by
/// painting the target itself (`controls::theme::Refusal`, D437).
#[unsafe(no_mangle)]
pub extern "system" fn BeginBufferedAnimation(
    _hwnd: SPtr,
    target: SPtr,
    prc: Ptr,
    format: u32,
    paint: Ptr,
    animation: Ptr,
    from: Ptr,
    to: Ptr,
) -> u64 {
    let target = nt_types::wide_s(target);
    let prc = nt_types::wide(prc);
    let paint = nt_types::wide(paint);
    let animation = nt_types::wide(animation);
    let from = nt_types::wide(from);
    let to = nt_types::wide(to);
    // Each structure is read by field, cbSize first, as the checks need.
    let paint = GuestPtr::<BpPaintParams>::new(paint);
    let animation = GuestPtr::<BpAnimationParams>::new(animation);
    let args = AnimationArgs {
        target: (prc != 0).then(|| read_rect(prc)),
        format,
        paint: (!paint.is_null()).then(|| field!(paint, BpPaintParams.cb_size).read()),
        animation: (!animation.is_null()).then(|| {
            (field!(animation, BpAnimationParams.cb_size).read(), field!(animation, BpAnimationParams.duration).read())
        }),
    };
    if target == 0 {
        return 0;
    }
    let Ok(b) = th::animation_buffer(&args) else { return 0 };
    let (exclude, blend) = if !paint.is_null() {
        let (ex, bl) =
            (field!(paint, BpPaintParams.exclude).read(), field!(paint, BpPaintParams.blend_function).read());
        ((ex != 0).then(|| read_rect(nt_types::wide(ex))), if bl != 0 { ptr::read_u32(nt_types::wide(bl)) } else { 0 })
    } else {
        (None, 0)
    };
    let Some(i) =
        TABLE.iter().position(|s| s.handle.compare_exchange(0, BUSY, Ordering::Acquire, Ordering::Relaxed).is_ok())
    else {
        note_once(NOTE_FULL, &[b"uxtheme: BeginBufferedAnimation: 64 buffers are live already (D437)"]);
        return 0;
    };
    let slot = &TABLE[i];
    let mem = im::CreateCompatibleDC(target);
    let bitmap = if mem != 0 { buffer_bitmap(target, b.format, b.width, b.height) } else { 0 };
    if bitmap == 0 {
        if mem != 0 {
            im::DeleteDC(mem);
        }
        slot.handle.store(0, Ordering::Release);
        return 0;
    }
    slot.mem.store(mem, Ordering::Relaxed);
    slot.bitmap.store(bitmap, Ordering::Relaxed);
    slot.old.store(im::SelectObject(mem, bitmap), Ordering::Relaxed);
    slot.target.store(target, Ordering::Relaxed);
    for (dst, v) in slot.rect.iter().zip([b.target.l, b.target.t, b.target.r, b.target.b]) {
        dst.store(v, Ordering::Relaxed);
    }
    let ex = exclude.unwrap_or_default();
    slot.has_exclude.store(u32::from(exclude.is_some()), Ordering::Relaxed);
    for (dst, v) in slot.exclude.iter().zip([ex.l, ex.t, ex.r, ex.b]) {
        dst.store(v, Ordering::Relaxed);
    }
    slot.blend.store(blend, Ordering::Relaxed);
    // The target rectangle's top-left is the buffer's (0, 0).
    im::SetViewportOrgEx(mem, -b.target.l, -b.target.t, 0);
    if b.animated {
        note_once(
            NOTE_ANIMATION,
            &[b"uxtheme: BeginBufferedAnimation: animations are not played; the final state is drawn at once (D437)"],
        );
    }
    if from != 0 {
        ptr::write_ptr(from, 0);
    }
    if to != 0 {
        ptr::write_ptr(to, mem);
    }
    let handle = (SERIAL.fetch_add(1, Ordering::Relaxed) << 8) | (i as u64 + 1);
    slot.handle.store(handle, Ordering::Release);
    handle
}

/// `HRESULT EndBufferedAnimation(HANIMATIONBUFFER, BOOL fUpdateTarget)`:
/// the buffer is copied to the target when asked, then freed; a handle
/// that is not live is E_INVALIDARG (D437).
#[unsafe(no_mangle)]
pub extern "system" fn EndBufferedAnimation(handle: SPtr, update: u32) -> u32 {
    let handle = nt_types::wide_s(handle);
    let i = (handle & 0xFF) as usize;
    if handle == BUSY || i == 0 || i > SLOTS {
        return E_INVALIDARG;
    }
    let slot = &TABLE[i - 1];
    if slot.handle.compare_exchange(handle, BUSY, Ordering::Acquire, Ordering::Relaxed).is_err() {
        return E_INVALIDARG;
    }
    let mem = slot.mem.load(Ordering::Relaxed);
    let [l, t, r, b] = [0, 1, 2, 3].map(|k| slot.rect[k].load(Ordering::Relaxed));
    if update != 0 {
        let target = slot.target.load(Ordering::Relaxed);
        let saved = im::SaveDC(target);
        if slot.has_exclude.load(Ordering::Relaxed) != 0 {
            let [el, et, er, eb] = [0, 1, 2, 3].map(|k| slot.exclude[k].load(Ordering::Relaxed));
            im::ExcludeClipRect(target, el, et, er, eb);
        }
        match slot.blend.load(Ordering::Relaxed) {
            0 => im::BitBlt(target, l, t, r - l, b - t, mem, l, t, SRCCOPY),
            f => im::GdiAlphaBlend(target, l, t, r - l, b - t, mem, l, t, r - l, b - t, f),
        };
        if saved != 0 {
            im::RestoreDC(target, saved);
        }
    }
    im::SelectObject(mem, slot.old.load(Ordering::Relaxed));
    im::DeleteObject(slot.bitmap.load(Ordering::Relaxed));
    im::DeleteDC(mem);
    slot.handle.store(0, Ordering::Release);
    S_OK
}

/// `BOOL BufferedPaintRenderAnimation(HWND, HDC)`: no animation is ever
/// playing, so there is no frame to paint: FALSE, and the caller paints.
#[unsafe(no_mangle)]
pub extern "system" fn BufferedPaintRenderAnimation(_hwnd: SPtr, _hdc: SPtr) -> u32 {
    0
}

/// `HRESULT BufferedPaintStopAllAnimations(HWND)`: none is playing.
#[unsafe(no_mangle)]
pub extern "system" fn BufferedPaintStopAllAnimations(_hwnd: SPtr) -> u32 {
    S_OK
}
