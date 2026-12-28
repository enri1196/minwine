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
        let f = k::GetProcAddress(module, start_of(name));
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

/// `late! { "a.dll"; fn DeleteObject(h: Ptr) -> u32; }`: functions of the
/// same names, `None` when the DLL has none.
macro_rules! late {
    ($dll:literal; $(fn $f:ident($($a:ident: $t:ty),* $(,)?) -> $r:ty;)*) => {
        $(
            #[allow(non_snake_case, clippy::too_many_arguments)]
            pub fn $f($($a: $t),*) -> Option<$r> {
                static DLL: [u16; $dll.len() + 1] = $crate::late::units($dll);
                static F: $crate::late::Late = $crate::late::Late::new();
                let f = F.get(&DLL, concat!(stringify!($f), "\0").as_bytes())?;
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
    use nt_types::{Ptr, SPtr};

    use crate::handle::HImage;
    late! { "user32.dll";
        fn CreateIconFromResourceEx(b: Ptr, n: u32, icon: u32, version: u32, cx: i32, cy: i32, flags: u32) -> SPtr;
        fn DestroyIcon(icon: SPtr) -> u32;
        fn DrawIconEx(
            dc: SPtr, x: i32, y: i32, icon: SPtr, cx: i32, cy: i32, step: u32, brush: SPtr, flags: u32,
        ) -> u32;
        fn GetDC(window: SPtr) -> SPtr;
        fn GetIconInfo(icon: SPtr, out: Ptr) -> u32;
        fn GetSystemMetrics(index: i32) -> i32;
        fn ReleaseDC(window: SPtr, dc: SPtr) -> i32;
        fn CopyImage(h: HImage, kind: u32, cx: i32, cy: i32, flags: u32) -> HImage;
        fn GetSysColor(index: i32) -> u32;
        // The property frame's.
        fn ClientToScreen(window: SPtr, point: Ptr) -> u32;
        fn CreateDialogIndirectParamW(module: Ptr, template: Ptr, owner: SPtr, proc_: Ptr, param: SPtr) -> SPtr;
        fn DestroyWindow(window: SPtr) -> u32;
        fn DispatchMessageW(m: Ptr) -> SPtr;
        fn EnableWindow(window: SPtr, on: u32) -> u32;
        fn GetAncestor(window: SPtr, which: u32) -> SPtr;
        fn GetClientRect(window: SPtr, out: Ptr) -> u32;
        fn GetDlgItem(window: SPtr, id: i32) -> SPtr;
        fn GetMessageW(m: Ptr, window: SPtr, first: u32, last: u32) -> i32;
        fn GetWindowLongPtrW(window: SPtr, i: i32) -> SPtr;
        fn GetWindowLongW(window: SPtr, i: i32) -> SPtr;
        fn GetWindowRect(window: SPtr, out: Ptr) -> u32;
        fn IsDialogMessageW(window: SPtr, m: Ptr) -> u32;
        fn IsWindow(window: SPtr) -> u32;
        fn IsWindowEnabled(window: SPtr) -> u32;
        fn MapDialogRect(window: SPtr, rect: Ptr) -> u32;
        fn PostMessageW(window: SPtr, message: u32, w: Ptr, l: SPtr) -> u32;
        fn PostQuitMessage(code: i32) -> ();
        fn SendMessageW(window: SPtr, message: u32, w: Ptr, l: SPtr) -> SPtr;
        fn SetWindowLongPtrW(window: SPtr, i: i32, v: SPtr) -> SPtr;
        fn SetWindowLongW(window: SPtr, i: i32, v: SPtr) -> SPtr;
        fn SetWindowPos(window: SPtr, after: SPtr, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> u32;
        fn ShowWindow(window: SPtr, how: i32) -> u32;
        fn SystemParametersInfoW(what: u32, n: u32, out: Ptr, ini: u32) -> u32;
        fn TranslateMessage(m: Ptr) -> u32;
    }
}

pub mod comctl32 {
    use nt_types::Ptr;
    late! { "comctl32.dll";
        fn InitCommonControlsEx(classes: Ptr) -> u32;
    }
}

pub mod gdi32 {
    use guest_common::ptr::GuestPtr;
    use nt_types::Ptr;

    use crate::handle::HPalette;
    late! { "gdi32.dll";
        fn CreateCompatibleDC(dc: Ptr) -> Ptr;
        fn CreateDIBSection(dc: Ptr, info: Ptr, usage: u32, bits: Ptr, section: Ptr, offset: u32) -> Ptr;
        fn CreateDIBitmap(dc: Ptr, head: Ptr, flags: u32, bits: Ptr, info: Ptr, usage: u32) -> Ptr;
        fn CreateFontIndirectW(font: Ptr) -> Ptr;
        fn DeleteDC(dc: Ptr) -> u32;
        fn DeleteObject(h: Ptr) -> u32;
        fn DPtoLP(dc: Ptr, points: Ptr, n: i32) -> u32;
        fn GetDIBits(dc: Ptr, bitmap: Ptr, from: u32, n: u32, bits: Ptr, info: Ptr, usage: u32) -> i32;
        fn GetDeviceCaps(dc: Ptr, index: i32) -> i32;
        fn GetObjectW(h: Ptr, n: i32, out: Ptr) -> i32;
        fn GetPaletteEntries(palette: HPalette, first: u32, n: u32, out: GuestPtr<u32>) -> u32;
        fn GetTextMetricsW(dc: Ptr, out: Ptr) -> u32;
        fn RealizePalette(dc: Ptr) -> u32;
        fn SelectObject(dc: Ptr, h: Ptr) -> Ptr;
        fn SelectPalette(dc: Ptr, palette: Ptr, background: u32) -> Ptr;
        fn SetStretchBltMode(dc: Ptr, mode: i32) -> i32;
        fn StretchBlt(
            dc: Ptr, x: i32, y: i32, cx: i32, cy: i32, from: Ptr, sx: i32, sy: i32, sw: i32, sh: i32, rop: u32,
        ) -> u32;
    }
}
