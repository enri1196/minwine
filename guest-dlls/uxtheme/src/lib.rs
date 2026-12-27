//! Original uxtheme (D437, D1139): the functions Notepad++ 8.9.9 and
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
//! buffer (`buffer.rs`) whose final state is drawn at once (no cross-fade is
//! played). The checks are `controls::theme`'s; DC origins came with D438, and
//! the types that say what a pointer or a handle is with D1357.
#![no_std]
#![allow(non_snake_case)]

mod buffer;
mod handle;
mod imports;
mod ptr;
mod result;

use buffer::{Blend, Buffer, Paint};
use controls::theme::{self as th, AnimationArgs};
use core::sync::atomic::{AtomicU32, Ordering};
use guest_common::field;
use guest_common::log::Once;
use guest_common::message::{LParam, WParam};
use handle::{HAnimationBuffer, HBitmap, HBrush, HDc, HImageList, HModule, HRgn, HTheme, Hwnd, SavedDc};
use imports as im;
use nt_types::abi::{BpAnimationParams, BpPaintParams, LogFontW, Point, Rect, Size, TextMetricW};
use ptr::GuestPtr;
use result::HResult;

guest_common::dll_entry!();

const GWL_STYLE: i32 = -16;
const WS_CHILD: u32 = 0x4000_0000;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_PRINTCLIENT: u32 = 0x0318;
const WM_THEMECHANGED: u32 = 0x031A;
const PRF_CLIENT: u64 = 0x4;

/// What the log says once.
static NOTED: Once = Once::new();
const NOTE_ANIMATION: u64 = 1;
const NOTE_FULL: u64 = 2;

/// The program's `RECT` at `at`, if it gave one.
fn rect(at: GuestPtr<Rect>) -> Option<th::Rect> {
    (!at.is_null()).then(|| {
        let r = at.read();
        th::Rect { l: r.left, t: r.top, r: r.right, b: r.bottom }
    })
}

/// Structures that only a theme's functions take: none is read or written, as
/// there is no theme (D437).
pub mod untouched {
    /// `DTBGOPTS`.
    #[derive(Debug)]
    pub struct BackgroundOptions;
    /// `DTTOPTS`.
    #[derive(Debug)]
    pub struct TextOptions;
    /// `MARGINS`.
    #[derive(Debug)]
    pub struct Margins;
    /// `INTLIST`.
    #[derive(Debug)]
    pub struct IntList;
    /// `PROPERTYORIGIN`.
    #[derive(Debug)]
    pub struct PropertyOrigin;
}
use untouched::{BackgroundOptions, IntList, Margins, PropertyOrigin, TextOptions};

// ------------------------------------------------------------ themes

/// `HTHEME OpenThemeData(HWND, LPCWSTR pszClassList)`: no visual style is
/// active, so no class matches: NULL with E_PROP_ID_UNSUPPORTED, or
/// E_POINTER for a NULL list (D437).
#[unsafe(no_mangle)]
pub extern "system" fn OpenThemeData(_window: Hwnd, classes: GuestPtr<u16>) -> HTheme {
    let why = if classes.is_null() { HResult::Pointer } else { HResult::NotFound };
    why.set_last_error();
    HTheme::NULL
}

/// Functions of a theme handle: OpenThemeData hands out none, so each
/// answers E_HANDLE and leaves its outputs alone (D437, D1139).
macro_rules! refuse {
    ($($(#[$m:meta])* $name:ident($($t:ty),*);)*) => {
        $(
            $(#[$m])*
            #[unsafe(no_mangle)]
            pub extern "system" fn $name($(_: $t),*) -> HResult {
                HResult::Handle
            }
        )*
    };
}

refuse! {
    /// `(HTHEME)`
    CloseThemeData(HTheme);
    /// `(HTHEME, HDC, int part, int state, LPCRECT, LPCRECT clip)`
    DrawThemeBackground(HTheme, HDc, i32, i32, GuestPtr<Rect>, GuestPtr<Rect>);
    /// `(HTHEME, HDC, int part, int state, LPCRECT, const DTBGOPTS *)`
    DrawThemeBackgroundEx(HTheme, HDc, i32, i32, GuestPtr<Rect>, GuestPtr<BackgroundOptions>);
    /// `(HTHEME, HDC, int, int, LPCRECT, UINT edge, UINT flags, LPRECT)`
    DrawThemeEdge(HTheme, HDc, i32, i32, GuestPtr<Rect>, u32, u32, GuestPtr<Rect>);
    /// `(HTHEME, HDC, int, int, LPCRECT, HIMAGELIST, int)`
    DrawThemeIcon(HTheme, HDc, i32, i32, GuestPtr<Rect>, HImageList, i32);
    /// `(HTHEME, HDC, int, int, LPCWSTR, int, DWORD, DWORD, LPCRECT)`
    DrawThemeText(HTheme, HDc, i32, i32, GuestPtr<u16>, i32, u32, u32, GuestPtr<Rect>);
    /// `(HTHEME, HDC, int, int, LPCWSTR, int, DWORD, LPRECT, const DTTOPTS *)`
    DrawThemeTextEx(HTheme, HDc, i32, i32, GuestPtr<u16>, i32, u32, GuestPtr<Rect>, GuestPtr<TextOptions>);
    /// `(HTHEME, int, int, int prop, ULONG flags, HBITMAP *)`
    GetThemeBitmap(HTheme, i32, i32, i32, u32, GuestPtr<HBitmap>);
    /// `(HTHEME, HDC, int, int, LPCRECT, LPRECT)`
    GetThemeBackgroundContentRect(HTheme, HDc, i32, i32, GuestPtr<Rect>, GuestPtr<Rect>);
    /// `(HTHEME, HDC, int, int, LPCRECT, LPRECT)`
    GetThemeBackgroundExtent(HTheme, HDc, i32, i32, GuestPtr<Rect>, GuestPtr<Rect>);
    /// `(HTHEME, HDC, int, int, LPCRECT, HRGN *)`
    GetThemeBackgroundRegion(HTheme, HDc, i32, i32, GuestPtr<Rect>, GuestPtr<HRgn>);
    /// `(HTHEME, int, int, int prop, BOOL *)`
    GetThemeBool(HTheme, i32, i32, i32, GuestPtr<u32>);
    /// `(HTHEME, int, int, int prop, COLORREF *)`
    GetThemeColor(HTheme, i32, i32, i32, GuestPtr<u32>);
    /// `(HTHEME, int, int, int prop, int *)`
    GetThemeEnumValue(HTheme, i32, i32, i32, GuestPtr<i32>);
    /// `(HTHEME, int, int, int prop, LPWSTR, int)`
    GetThemeFilename(HTheme, i32, i32, i32, GuestPtr<u16>, i32);
    /// `(HTHEME, HDC, int, int, int prop, LOGFONTW *)`
    GetThemeFont(HTheme, HDc, i32, i32, i32, GuestPtr<LogFontW>);
    /// `(HTHEME, int, int, int prop, int *)`
    GetThemeInt(HTheme, i32, i32, i32, GuestPtr<i32>);
    /// `(HTHEME, int, int, int prop, INTLIST *)`
    GetThemeIntList(HTheme, i32, i32, i32, GuestPtr<IntList>);
    /// `(HTHEME, HDC, int, int, int prop, LPCRECT, MARGINS *)`
    GetThemeMargins(HTheme, HDc, i32, i32, i32, GuestPtr<Rect>, GuestPtr<Margins>);
    /// `(HTHEME, HDC, int, int, int prop, int *)`
    GetThemeMetric(HTheme, HDc, i32, i32, i32, GuestPtr<i32>);
    /// `(HTHEME, HDC, int, int, LPCRECT, THEMESIZE, SIZE *)`
    GetThemePartSize(HTheme, HDc, i32, i32, GuestPtr<Rect>, u32, GuestPtr<Size>);
    /// `(HTHEME, int, int, int prop, POINT *)`
    GetThemePosition(HTheme, i32, i32, i32, GuestPtr<Point>);
    /// `(HTHEME, int, int, int prop, PROPERTYORIGIN *)`
    GetThemePropertyOrigin(HTheme, i32, i32, i32, GuestPtr<PropertyOrigin>);
    /// `(HTHEME, int, int, int prop, LPRECT)`
    GetThemeRect(HTheme, i32, i32, i32, GuestPtr<Rect>);
    /// `(HTHEME, int, int, int prop, void **, DWORD *, HINSTANCE)`
    GetThemeStream(HTheme, i32, i32, i32, GuestPtr<GuestPtr<u8>>, GuestPtr<u32>, HModule);
    /// `(HTHEME, int, int, int prop, LPWSTR, int)`
    GetThemeString(HTheme, i32, i32, i32, GuestPtr<u16>, i32);
    /// `(HTHEME, int font, LOGFONTW *)`
    GetThemeSysFont(HTheme, i32, GuestPtr<LogFontW>);
    /// `(HTHEME, int, int *)`
    GetThemeSysInt(HTheme, i32, GuestPtr<i32>);
    /// `(HTHEME, int, LPWSTR, int)`
    GetThemeSysString(HTheme, i32, GuestPtr<u16>, i32);
    /// `(HTHEME, HDC, int, int, LPCWSTR, int, DWORD, LPCRECT, LPRECT)`
    GetThemeTextExtent(HTheme, HDc, i32, i32, GuestPtr<u16>, i32, u32, GuestPtr<Rect>, GuestPtr<Rect>);
    /// `(HTHEME, HDC, int, int, TEXTMETRICW *)`
    GetThemeTextMetrics(HTheme, HDc, i32, i32, GuestPtr<TextMetricW>);
    /// `(HTHEME, int part, int from, int to, int prop, DWORD *)`
    GetThemeTransitionDuration(HTheme, i32, i32, i32, i32, GuestPtr<u32>);
    /// `(HTHEME, HDC, int, int, DWORD, LPCRECT, HRGN, POINT by value, WORD *)`:
    /// the POINT is two arguments on x86 and one on x64.
    HitTestThemeBackground(HTheme, HDc, i32, i32, u32, GuestPtr<Rect>, HRgn, Point, GuestPtr<u16>);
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
    IsThemePartDefined(HTheme, i32, i32);
    /// `BOOL IsThemeBackgroundPartiallyTransparent(HTHEME, int, int)`
    IsThemeBackgroundPartiallyTransparent(HTheme, i32, i32);
    /// `BOOL IsThemeDialogTextureEnabled(HWND)`
    IsThemeDialogTextureEnabled(Hwnd);
}

/// `BOOL IsCompositionActive(void)`: composition is on (D437, as dwmapi's
/// DwmIsCompositionEnabled answers).
#[unsafe(no_mangle)]
pub extern "system" fn IsCompositionActive() -> u32 {
    1
}

/// `HTHEME OpenThemeDataEx(HWND, LPCWSTR, DWORD)`: as OpenThemeData.
#[unsafe(no_mangle)]
pub extern "system" fn OpenThemeDataEx(window: Hwnd, classes: GuestPtr<u16>, _flags: u32) -> HTheme {
    OpenThemeData(window, classes)
}

/// `HTHEME OpenThemeDataForDpi(HWND, LPCWSTR, UINT)`: as OpenThemeData.
#[unsafe(no_mangle)]
pub extern "system" fn OpenThemeDataForDpi(window: Hwnd, classes: GuestPtr<u16>, _dpi: u32) -> HTheme {
    OpenThemeData(window, classes)
}

/// `HTHEME GetWindowTheme(HWND)`: no window has opened a theme.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowTheme(_window: Hwnd) -> HTheme {
    HTheme::NULL
}

/// `HRESULT EnableTheming(BOOL)`: styles are off either way.
#[unsafe(no_mangle)]
pub extern "system" fn EnableTheming(_enable: u32) -> HResult {
    HResult::Ok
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
pub extern "system" fn GetCurrentThemeName(
    _file: GuestPtr<u16>,
    _file_len: i32,
    _colour: GuestPtr<u16>,
    _colour_len: i32,
    _size: GuestPtr<u16>,
    _size_len: i32,
) -> HResult {
    HResult::NotFound
}

/// `HRESULT GetThemeDocumentationProperty(LPCWSTR file, LPCWSTR name,
/// LPWSTR, int)`: there are no style files.
#[unsafe(no_mangle)]
pub extern "system" fn GetThemeDocumentationProperty(
    _file: GuestPtr<u16>,
    _name: GuestPtr<u16>,
    _out: GuestPtr<u16>,
    _len: i32,
) -> HResult {
    HResult::NotFound
}

impl HTheme {
    /// Ask the system itself, as Learn has a NULL theme do. Any other one is
    /// stale: nothing, with E_HANDLE as the last error.
    fn system<T: Default>(self, ask: impl FnOnce() -> T) -> T {
        if self.is_null() {
            return ask();
        }
        HResult::Handle.set_last_error();
        T::default()
    }
}

/// `COLORREF GetThemeSysColor(HTHEME, int)`: GetSysColor's.
#[unsafe(no_mangle)]
pub extern "system" fn GetThemeSysColor(theme: HTheme, id: i32) -> u32 {
    theme.system(|| im::GetSysColor(id))
}

/// `HBRUSH GetThemeSysColorBrush(HTHEME, int)`: a brush the caller
/// deletes, of GetSysColor's colour.
#[unsafe(no_mangle)]
pub extern "system" fn GetThemeSysColorBrush(theme: HTheme, id: i32) -> HBrush {
    theme.system(|| im::CreateSolidBrush(im::GetSysColor(id)))
}

/// `int GetThemeSysSize(HTHEME, int)`: GetSystemMetrics'.
#[unsafe(no_mangle)]
pub extern "system" fn GetThemeSysSize(theme: HTheme, id: i32) -> i32 {
    theme.system(|| im::GetSystemMetrics(id))
}

/// `BOOL GetThemeSysBool(HTHEME, int)`: TMT_FLATMENUS (1001), the only one,
/// is SPI_GETFLATMENU.
#[unsafe(no_mangle)]
pub extern "system" fn GetThemeSysBool(theme: HTheme, id: i32) -> u32 {
    const TMT_FLATMENUS: i32 = 1001;
    const SPI_GETFLATMENU: u32 = 0x1022;
    theme.system(|| {
        let mut flat = 0u32;
        if id == TMT_FLATMENUS {
            im::SystemParametersInfoW(SPI_GETFLATMENU, 0, GuestPtr::of(&mut flat), 0);
        }
        flat
    })
}

/// `HRESULT SetWindowTheme(HWND, LPCWSTR pszSubAppName, LPCWSTR
/// pszSubIdList)`: the window is sent WM_THEMECHANGED, as Learn says, and
/// only it (Wine 11.22 too); a window that does not exist is E_HANDLE. The
/// names are not kept: without visual styles nothing reads them (D437).
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowTheme(window: Hwnd, _app: GuestPtr<u16>, _ids: GuestPtr<u16>) -> HResult {
    if im::IsWindow(window) == 0 {
        return HResult::Handle;
    }
    im::SendMessageW(window, WM_THEMECHANGED, WParam::ZERO, LParam::ZERO);
    HResult::Ok
}

/// `HRESULT EnableThemeDialogTexture(HWND, DWORD)`: without visual styles a
/// dialog has no texture to enable, so any flags are S_OK and nothing is
/// sent (Wine 11.22 the same); a window that does not exist is
/// `HRESULT_FROM_WIN32(ERROR_INVALID_WINDOW_HANDLE)`.
#[unsafe(no_mangle)]
pub extern "system" fn EnableThemeDialogTexture(window: Hwnd, _flags: u32) -> HResult {
    if im::IsWindow(window) == 0 { HResult::InvalidWindow } else { HResult::Ok }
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
pub extern "system" fn DrawThemeParentBackground(window: Hwnd, dc: HDc, clip: GuestPtr<Rect>) -> HResult {
    if im::GetWindowLongW(window, GWL_STYLE) & WS_CHILD == 0 {
        return HResult::Ok;
    }
    let parent = im::GetParent(window);
    if parent.is_null() {
        return HResult::Ok;
    }
    if dc.is_null() {
        return HResult::InvalidArgument;
    }
    let mut origin = Point::default();
    im::MapWindowPoints(window, parent, GuestPtr::of(&mut origin), 1);
    let Some(_saved) = SavedDc::save(dc) else { return HResult::InvalidArgument };
    if let Some(r) = rect(clip) {
        im::IntersectClipRect(dc, r.l, r.t, r.r, r.b);
    }
    // Parent client coordinates: its origin lands at the child's.
    im::OffsetWindowOrgEx(dc, origin.x, origin.y, GuestPtr::null());
    let wp = WParam::number(dc.wide());
    im::SendMessageW(parent, WM_ERASEBKGND, wp, LParam::ZERO);
    im::SendMessageW(parent, WM_PRINTCLIENT, wp, LParam::number(PRF_CLIENT));
    HResult::Ok
}

// ------------------------------------------------------------ buffered animation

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
/// painting the target itself (`controls::theme::Refusal`, D437); both
/// outputs are NULL then: Windows does not leave them as they were (native
/// run r2, D1419; that it writes NULL is inferred).
///
/// Windows gave no buffer in that run to threads that never called
/// BufferedPaintInit, as Learn says they must. minwine has no
/// BufferedPaintInit and gives them one.
#[unsafe(no_mangle)]
pub extern "system" fn BeginBufferedAnimation(
    _window: Hwnd,
    target: HDc,
    rectangle: GuestPtr<Rect>,
    format: u32,
    paint: GuestPtr<BpPaintParams>,
    animation: GuestPtr<BpAnimationParams>,
    from: GuestPtr<HDc>,
    to: GuestPtr<HDc>,
) -> HAnimationBuffer {
    for output in [from, to] {
        if !output.is_null() {
            output.write(HDc::NULL);
        }
    }
    // Each structure is read by field, cbSize first, as the checks need.
    let args = AnimationArgs {
        target: rect(rectangle),
        format,
        paint: (!paint.is_null()).then(|| field!(paint, BpPaintParams.cb_size).read()),
        animation: (!animation.is_null()).then(|| {
            (field!(animation, BpAnimationParams.cb_size).read(), field!(animation, BpAnimationParams.duration).read())
        }),
    };
    if target.is_null() {
        return HAnimationBuffer::NULL;
    }
    let Ok(shape) = th::animation_buffer(&args) else { return HAnimationBuffer::NULL };
    let paint = if paint.is_null() { Paint::default() } else { Paint::of(paint) };
    let Some(buffer) = Buffer::new(target, &shape, paint) else { return HAnimationBuffer::NULL };
    let dc = buffer.dc();
    let Ok(handle) = buffer::keep(buffer) else {
        NOTED.log(NOTE_FULL, &[b"uxtheme: BeginBufferedAnimation: 64 buffers are live already (D437)"]);
        return HAnimationBuffer::NULL;
    };
    if shape.animated {
        NOTED.log(
            NOTE_ANIMATION,
            &[b"uxtheme: BeginBufferedAnimation: animations are not played; the final state is drawn at once (D437)"],
        );
    }
    if !to.is_null() {
        to.write(dc);
    }
    handle
}

impl Paint {
    /// What the program's parameters say.
    fn of(params: GuestPtr<BpPaintParams>) -> Paint {
        let exclude = GuestPtr::<Rect>::new(nt_types::wide(field!(params, BpPaintParams.exclude).read()));
        let blend = GuestPtr::<Blend>::new(nt_types::wide(field!(params, BpPaintParams.blend_function).read()));
        Paint { exclude: rect(exclude), blend: (!blend.is_null()).then(|| blend.read()) }
    }
}

/// `HRESULT EndBufferedAnimation(HANIMATIONBUFFER, BOOL fUpdateTarget)`:
/// the buffer is copied to the target when asked, then freed; a handle
/// that is not live is E_INVALIDARG (D437).
#[unsafe(no_mangle)]
pub extern "system" fn EndBufferedAnimation(handle: HAnimationBuffer, update: u32) -> HResult {
    let Some(buffer) = buffer::take(handle) else { return HResult::InvalidArgument };
    if update != 0 {
        buffer.show();
    }
    HResult::Ok
}

/// `BOOL BufferedPaintRenderAnimation(HWND, HDC)`: no animation is ever
/// playing, so there is no frame to paint: FALSE, and the caller paints.
#[unsafe(no_mangle)]
pub extern "system" fn BufferedPaintRenderAnimation(_window: Hwnd, _dc: HDc) -> u32 {
    0
}

/// `HRESULT BufferedPaintStopAllAnimations(HWND)`: none is playing.
#[unsafe(no_mangle)]
pub extern "system" fn BufferedPaintStopAllAnimations(_window: Hwnd) -> HResult {
    HResult::Ok
}
