//! The handles comdlg32 uses, each as a type of its own (D1344), and the
//! owners of what it opens or makes itself.

pub use guest_common::handle::{HModule, Handle};
pub use guest_common::hwnd::Hwnd;

use nt_types::abi::{LogFontW, Rect, ShItemId, Win32FindDataW};

use crate::imports as k;
use crate::ptr::GuestPtr;
use crate::text;

guest_common::handle_types! {
    /// `HDC`.
    HDc;
    /// `HBRUSH`.
    HBrush;
    /// `HFONT`.
    HFont;
    /// `HGDIOBJ`: any object a device context can hold.
    HGdiObj;
    /// `HGLOBAL`: a global memory handle.
    HGlobal;
    /// `HTREEITEM`: an item of a tree view, or one of its special values.
    HTreeItem;
}

impl From<HBrush> for HGdiObj {
    fn from(b: HBrush) -> HGdiObj {
        HGdiObj::from_wide(b.wide())
    }
}

impl From<HFont> for HGdiObj {
    fn from(f: HFont) -> HGdiObj {
        HGdiObj::from_wide(f.wide())
    }
}

const INVALID_HANDLE_VALUE: Handle = Handle::from_wide(u64::MAX);

/// A search for files, closed when dropped.
pub struct Search(Handle);

impl Search {
    /// Look for `pattern`: the first match goes into `data`; `None` when there
    /// is none.
    pub fn first(pattern: &[u16], data: &mut Win32FindDataW) -> Option<Search> {
        let h = k::FindFirstFileW(text::z(pattern).ptr(), GuestPtr::of(data));
        // `then`, not `then_some`, which would make and drop an owner of the
        // invalid handle (D1343).
        (h != INVALID_HANDLE_VALUE).then(|| Search(h))
    }

    /// The next match into `data`; false when there is none.
    pub fn next(&self, data: &mut Win32FindDataW) -> bool {
        k::FindNextFileW(self.0, GuestPtr::of(data)) != 0
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        k::FindClose(self.0);
    }
}

/// The name of a match.
pub fn found_name(data: &Win32FindDataW) -> &[u16] {
    text::until_nul(&data.file_name)
}

/// The screen's device context, released when dropped.
pub struct ScreenDc(HDc);

impl ScreenDc {
    pub fn get() -> ScreenDc {
        ScreenDc(k::GetDC(Hwnd::NULL))
    }

    pub fn dc(&self) -> HDc {
        self.0
    }
}

impl Drop for ScreenDc {
    fn drop(&mut self) {
        k::ReleaseDC(Hwnd::NULL, self.0);
    }
}

/// A brush of one colour, deleted when dropped.
pub struct Brush(HBrush);

impl Brush {
    pub fn solid(color: u32) -> Brush {
        Brush(k::CreateSolidBrush(color))
    }

    /// Fill `r` in `dc`.
    pub fn fill(&self, dc: HDc, r: &Rect) {
        let mut r = *r;
        k::FillRect(dc, GuestPtr::of(&mut r), self.0);
    }
}

impl Drop for Brush {
    fn drop(&mut self) {
        k::DeleteObject(self.0.into());
    }
}

/// A font, deleted when dropped.
pub struct Font(HFont);

impl Font {
    pub fn of(mut lf: LogFontW) -> Font {
        Font(k::CreateFontIndirectW(GuestPtr::of(&mut lf)))
    }

    /// Run `draw` with this font in `dc`, then put `dc`'s own back.
    pub fn within(&self, dc: HDc, draw: impl FnOnce()) {
        let old = k::SelectObject(dc, self.0.into());
        draw();
        k::SelectObject(dc, old);
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        k::DeleteObject(self.0.into());
    }
}

/// The address of an ID list (`PIDLIST_ABSOLUTE`), or NULL.
pub type Pidl = GuestPtr<ShItemId>;

/// An ID list that shell32 made, freed when dropped.
pub struct IdList(Pidl);

impl IdList {
    /// What a shell32 function gave; `None` for NULL.
    pub fn given(list: Pidl) -> Option<IdList> {
        (!list.is_null()).then(|| IdList(list))
    }

    /// The list of the file or folder at `path`, if it is there.
    pub fn of_path(path: &[u16]) -> Option<IdList> {
        IdList::given(k::ILCreateFromPathW(text::z(path).ptr()))
    }

    pub fn pidl(&self) -> Pidl {
        self.0
    }

    /// Hand the list over, for `ILFree`.
    pub fn into_raw(self) -> Pidl {
        let list = self.0;
        core::mem::forget(self);
        list
    }
}

impl Drop for IdList {
    fn drop(&mut self) {
        k::ILFree(self.0);
    }
}
