//! Functions of DLLs that oleaut32 loads when it first needs them, and keeps:
//! most programs that use oleaut32 want its strings and VARIANTs alone.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::ptr::start_of;

use crate::handle::Handle;
use crate::imports as k;

const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;

/// A function's address, once it has been looked for.
#[derive(Debug)]
pub struct Late(AtomicU64);

impl Late {
    pub const fn new() -> Late {
        Late(AtomicU64::new(0))
    }

    /// The function `name` of `dll`, both NUL-terminated.
    pub fn get(&self, dll: &'static [u16], name: &'static [u8]) -> Option<u64> {
        let known = self.0.load(Ordering::Acquire);
        if known != 0 {
            return Some(known);
        }
        // The DLL stays: each function that is looked for keeps it once more.
        let module = k::LoadLibraryExW(start_of(dll), Handle::NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
        if module.is_null() {
            return None;
        }
        let f = k::GetProcAddress(module, start_of(name)).addr();
        self.0.store(f, Ordering::Release);
        (f != 0).then_some(f)
    }
}

/// The units of an ASCII name and a NUL.
pub const fn units<const N: usize>(s: &str) -> [u16; N] {
    let (b, mut w, mut i) = (s.as_bytes(), [0; N], 0);
    while i < b.len() {
        w[i] = b[i] as u16;
        i += 1;
    }
    w
}

/// `late! { "a.dll"; fn DeleteObject(h: HGdiObj) -> u32; }`: functions of the
/// same names, `None` when the DLL has none.
macro_rules! late {
    ($dll:literal; $(fn $f:ident($($a:ident: $t:ty),* $(,)?) -> $r:ty;)*) => {
        /// The place of each function in the list.
        #[allow(non_camel_case_types, clippy::enum_variant_names)]
        #[derive(Clone, Copy)]
        enum Place { $($f),* }
        const NAMES: &[&str] = &[$(concat!(stringify!($f), "\0")),*];

        fn find(place: Place) -> Option<u64> {
            static DLL: [u16; $dll.len() + 1] = $crate::late::units($dll);
            static ALL: [$crate::late::Late; NAMES.len()] = [const { $crate::late::Late::new() }; NAMES.len()];
            ALL[place as usize].get(&DLL, NAMES[place as usize].as_bytes())
        }

        /// Look for all of them. After that a call takes no lock of the loader's,
        /// so one can be made while a lock of this DLL's is held.
        #[allow(dead_code)] // The DLLs that are called without a lock.
        pub fn ready() {
            static DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
            if !DONE.load(core::sync::atomic::Ordering::Acquire) {
                [$(Place::$f),*].into_iter().for_each(|f| _ = find(f));
                DONE.store(true, core::sync::atomic::Ordering::Release);
            }
        }

        $(
            #[allow(non_snake_case, clippy::too_many_arguments)]
            pub fn $f($($a: $t),*) -> Option<$r> {
                let f = find(Place::$f)?;
                Some(guest_common::ptr::GuestFn::<extern "system" fn($($t),*) -> $r>::new(f).call(($($a,)*)))
            }
        )*
    };
}

pub mod ole32 {
    use guest_common::com::{IBindCtx, IMoniker, IRunningObjectTable};
    use guest_common::ptr::GuestPtr;
    late! { "ole32.dll";
        fn GetRunningObjectTable(reserved: u32, out: GuestPtr<GuestPtr<IRunningObjectTable>>) -> u32;
        fn CreateBindCtx(reserved: u32, out: GuestPtr<GuestPtr<IBindCtx>>) -> u32;
        fn MkParseDisplayName(
            context: GuestPtr<IBindCtx>, name: GuestPtr<u16>, eaten: GuestPtr<u32>,
            out: GuestPtr<GuestPtr<IMoniker>>,
        ) -> u32;
        fn CreateItemMoniker(delimiter: GuestPtr<u16>, item: GuestPtr<u16>, out: GuestPtr<GuestPtr<IMoniker>>) -> u32;
    }
}

pub mod user32 {
    use guest_common::message::{LParam, LResult, WParam};
    use guest_common::ptr::{FnPtr, GuestPtr};
    use nt_types::Ptr;
    use nt_types::abi::{IconInfo, Msg, NonClientMetricsW, Point, Rect};

    use crate::handle::{HBrush, HDc, HIcon, HImage, HModule, Hwnd};

    /// A dialog box's procedure.
    pub type DlgProc = extern "system" fn(Hwnd, u32, WParam, LParam) -> LResult;

    late! { "user32.dll";
        fn CreateIconFromResourceEx(
            b: GuestPtr<u8>, n: u32, icon: u32, version: u32, cx: i32, cy: i32, flags: u32,
        ) -> HIcon;
        fn DestroyIcon(icon: HIcon) -> u32;
        fn DrawIconEx(
            dc: HDc, x: i32, y: i32, icon: HIcon, cx: i32, cy: i32, step: u32, brush: HBrush, flags: u32,
        ) -> u32;
        fn GetDC(window: Hwnd) -> HDc;
        fn GetIconInfo(icon: HIcon, out: GuestPtr<IconInfo>) -> u32;
        fn GetSystemMetrics(index: i32) -> i32;
        fn ReleaseDC(window: Hwnd, dc: HDc) -> i32;
        fn CopyImage(h: HImage, kind: u32, cx: i32, cy: i32, flags: u32) -> HImage;
        fn GetSysColor(index: i32) -> u32;
        // The property frame's.
        fn ClientToScreen(window: Hwnd, point: GuestPtr<Point>) -> u32;
        fn CreateDialogIndirectParamW(
            module: HModule, template: GuestPtr<u16>, owner: Hwnd, procedure: FnPtr<DlgProc>, with: LParam,
        ) -> Hwnd;
        fn DestroyWindow(window: Hwnd) -> u32;
        fn DispatchMessageW(m: GuestPtr<Msg>) -> LResult;
        fn EnableWindow(window: Hwnd, on: u32) -> u32;
        fn GetAncestor(window: Hwnd, which: u32) -> Hwnd;
        fn GetClientRect(window: Hwnd, out: GuestPtr<Rect>) -> u32;
        fn GetDlgItem(window: Hwnd, id: i32) -> Hwnd;
        fn GetMessageW(m: GuestPtr<Msg>, window: Hwnd, first: u32, last: u32) -> i32;
        fn GetWindowLongPtrW(window: Hwnd, i: i32) -> Ptr;
        fn GetWindowLongW(window: Hwnd, i: i32) -> Ptr;
        fn GetWindowRect(window: Hwnd, out: GuestPtr<Rect>) -> u32;
        fn IsChild(window: Hwnd, child: Hwnd) -> u32;
        fn IsDialogMessageW(window: Hwnd, m: GuestPtr<Msg>) -> u32;
        fn IsWindow(window: Hwnd) -> u32;
        fn IsWindowEnabled(window: Hwnd) -> u32;
        fn IsWindowVisible(window: Hwnd) -> u32;
        fn MapDialogRect(window: Hwnd, rect: GuestPtr<Rect>) -> u32;
        fn PostMessageW(window: Hwnd, message: u32, w: WParam, l: LParam) -> u32;
        fn PostQuitMessage(code: i32) -> ();
        fn SendMessageW(window: Hwnd, message: u32, w: WParam, l: LParam) -> LResult;
        fn SetWindowLongPtrW(window: Hwnd, i: i32, v: Ptr) -> Ptr;
        fn SetWindowLongW(window: Hwnd, i: i32, v: Ptr) -> Ptr;
        fn SetWindowPos(window: Hwnd, after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> u32;
        fn ShowWindow(window: Hwnd, how: i32) -> u32;
        fn SystemParametersInfoW(what: u32, n: u32, out: GuestPtr<NonClientMetricsW>, ini: u32) -> u32;
        fn TranslateMessage(m: GuestPtr<Msg>) -> u32;
    }
}

pub mod comctl32 {
    use guest_common::ptr::GuestPtr;
    use nt_types::abi::InitCommonControlsEx as Classes;
    late! { "comctl32.dll";
        fn InitCommonControlsEx(classes: GuestPtr<Classes>) -> u32;
    }
}

pub mod gdi32 {
    use guest_common::ptr::GuestPtr;
    use nt_types::abi::{Bitmap, BitmapInfoHeader, LogFontW, Point, Rect, Size, TextMetricW};

    use crate::handle::{HBitmap, HDc, HEnhMetafile, HFont, HGdiObj, HMetafile, HPalette, Handle};
    late! { "gdi32.dll";
        fn CreateCompatibleDC(dc: HDc) -> HDc;
        fn CreateDIBSection(
            dc: HDc, info: GuestPtr<BitmapInfoHeader>, colours: u32, bits: GuestPtr<GuestPtr<u8>>, section: Handle,
            offset: u32,
        ) -> HBitmap;
        fn CreateDIBitmap(
            dc: HDc, head: GuestPtr<BitmapInfoHeader>, init: u32, bits: GuestPtr<u8>,
            info: GuestPtr<BitmapInfoHeader>, colours: u32,
        ) -> HBitmap;
        fn CreateFontIndirectW(font: GuestPtr<LogFontW>) -> HFont;
        fn DeleteDC(dc: HDc) -> u32;
        fn DeleteEnhMetaFile(h: HEnhMetafile) -> u32;
        fn DeleteMetaFile(h: HMetafile) -> u32;
        fn DeleteObject(h: HGdiObj) -> u32;
        fn GetDIBits(
            dc: HDc, bitmap: HBitmap, first: u32, rows: u32, out: GuestPtr<u8>, info: GuestPtr<BitmapInfoHeader>,
            colours: u32,
        ) -> u32;
        fn GetDeviceCaps(dc: HDc, index: i32) -> i32;
        fn GetEnhMetaFileBits(h: HEnhMetafile, n: u32, out: GuestPtr<u8>) -> u32;
        fn GetMetaFileBitsEx(h: HMetafile, n: u32, out: GuestPtr<u8>) -> u32;
        fn GetObjectW(h: HBitmap, n: u32, out: GuestPtr<Bitmap>) -> u32;
        fn GetPaletteEntries(palette: HPalette, first: u32, n: u32, out: GuestPtr<u32>) -> u32;
        fn GetTextFaceW(dc: HDc, n: i32, out: GuestPtr<u16>) -> u32;
        fn GetTextMetricsW(dc: HDc, out: GuestPtr<TextMetricW>) -> u32;
        fn IntersectClipRect(dc: HDc, left: i32, top: i32, right: i32, bottom: i32) -> i32;
        fn LPtoDP(dc: HDc, points: GuestPtr<Point>, n: i32) -> u32;
        fn PlayEnhMetaFile(dc: HDc, h: HEnhMetafile, to: GuestPtr<Rect>) -> u32;
        fn PlayMetaFile(dc: HDc, h: HMetafile) -> u32;
        fn RealizePalette(dc: HDc) -> u32;
        fn RestoreDC(dc: HDc, saved: i32) -> u32;
        fn SaveDC(dc: HDc) -> i32;
        fn SelectObject(dc: HDc, h: HGdiObj) -> HGdiObj;
        fn SelectPalette(dc: HDc, palette: HPalette, background: u32) -> HPalette;
        fn SetEnhMetaFileBits(n: u32, data: GuestPtr<u8>) -> HEnhMetafile;
        fn SetMapMode(dc: HDc, mode: i32) -> i32;
        fn SetMetaFileBitsEx(n: u32, data: GuestPtr<u8>) -> HMetafile;
        fn SetStretchBltMode(dc: HDc, mode: i32) -> i32;
        fn SetViewportExtEx(dc: HDc, width: i32, height: i32, old: GuestPtr<Size>) -> u32;
        fn SetViewportOrgEx(dc: HDc, x: i32, y: i32, old: GuestPtr<Point>) -> u32;
        fn SetWindowExtEx(dc: HDc, width: i32, height: i32, old: GuestPtr<Size>) -> u32;
        fn SetWindowOrgEx(dc: HDc, x: i32, y: i32, old: GuestPtr<Point>) -> u32;
        fn StretchBlt(
            dc: HDc, x: i32, y: i32, cx: i32, cy: i32, from: HDc, sx: i32, sy: i32, sw: i32, sh: i32, rop: u32,
        ) -> u32;
    }
}
