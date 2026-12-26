//! Dialog templates built in code (D753 §2: guest DLLs carry no
//! resources): a `DLGTEMPLATE` and its `DLGITEMTEMPLATE`s, in dialog
//! units, as comctl32's task dialog builds its own (D434).

use alloc::vec::Vec;
use core::mem::size_of;

use guest_common::field;
use nt_types::abi::{DlgTemplate, NonClientMetricsW};

use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{GuestPtr, start_of};

/// The predefined classes' atoms.
pub const BUTTON: u16 = 0x80;
pub const EDIT: u16 = 0x81;
pub const STATIC: u16 = 0x82;
pub const LISTBOX: u16 = 0x83;
pub const COMBOBOX: u16 = 0x85;

// Window styles.
pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_DISABLED: u32 = 0x0800_0000;
pub const WS_BORDER: u32 = 0x0080_0000;
pub const WS_VSCROLL: u32 = 0x0020_0000;
pub const WS_GROUP: u32 = 0x0002_0000;
pub const WS_TABSTOP: u32 = 0x0001_0000;
pub const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
/// A visible child.
pub const CHILD: u32 = WS_CHILD | WS_VISIBLE;

/// WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME | DS_SETFONT |
/// DS_3DLOOK; shown by the dialog manager (WS_VISIBLE).
pub const DIALOG: u32 = 0x8000_0000 | 0x00C0_0000 | 0x0008_0000 | 0x80 | 0x40 | 0x4 | WS_VISIBLE;
/// A child dialog that is part of its parent's tab order: WS_CHILD |
/// WS_CLIPSIBLINGS | DS_CONTROL | DS_3DLOOK (the Explorer hook's, D753 §3).
pub const CHILD_DIALOG: u32 = WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | 0x400 | 0x4;

/// A template being written, in 16-bit units.
pub struct Tpl {
    u: Vec<u16, ProcessHeap>,
    count: u16,
}

impl Tpl {
    /// A dialog of `style`, `cx` by `cy` dialog units, titled `title`, in
    /// the message font (D434's choice) at 8 points.
    pub fn new(style: u32, cx: i16, cy: i16, title: &[u16]) -> Tpl {
        let mut t = Tpl { u: Vec::new_in(ProcessHeap::new()), count: 0 };
        t.dw(style);
        t.dw(0);
        t.w(0); // cdit, set as items are added
        for v in [0i16, 0, cx, cy] {
            t.w(v as u16);
        }
        t.w(0); // menu
        t.w(0); // class
        t.text(title);
        if style & 0x40 != 0 {
            t.w(8);
            let face = message_face();
            let n = face.iter().position(|&c| c == 0).unwrap_or(face.len());
            t.text(&face[..n]);
        }
        t
    }

    fn w(&mut self, v: u16) {
        self.u.push(v);
    }

    fn dw(&mut self, v: u32) {
        self.w(v as u16);
        self.w((v >> 16) as u16);
    }

    fn text(&mut self, s: &[u16]) {
        self.u.extend_from_slice(s);
        self.w(0);
    }

    /// A control of `class` at (`x`, `y`), `cx` by `cy` dialog units.
    #[allow(clippy::too_many_arguments)]
    pub fn item(&mut self, class: u16, style: u32, id: u16, x: i16, y: i16, cx: i16, cy: i16, text: &[u16]) {
        self.head(style, id, [x, y, cx, cy]);
        self.w(0xFFFF);
        self.w(class);
        self.tail(text);
    }

    /// [`Tpl::item`] of the class called `class`.
    #[allow(clippy::too_many_arguments)]
    pub fn item_of(&mut self, class: &[u16], style: u32, id: u16, x: i16, y: i16, cx: i16, cy: i16, text: &[u16]) {
        self.head(style, id, [x, y, cx, cy]);
        self.text(class);
        self.tail(text);
    }

    /// An item up to its class.
    fn head(&mut self, style: u32, id: u16, place: [i16; 4]) {
        if self.u.len() % 2 == 1 {
            self.w(0);
        }
        self.dw(style);
        self.dw(0);
        for v in place {
            self.w(v as u16);
        }
        self.w(id);
    }

    /// An item's text and its end.
    fn tail(&mut self, text: &[u16]) {
        self.text(text);
        self.w(0); // no creation data
        self.count += 1;
        self.u[4] = self.count;
    }

    /// The template's address (comdlg32's heap block, valid while `self`
    /// lives).
    pub fn ptr(&self) -> GuestPtr<DlgTemplate> {
        start_of(&self.u).cast()
    }
}

/// The message font's face, as the task dialog takes it (D434); "Segoe
/// UI" without an answer.
fn message_face() -> [u16; 33] {
    let mut ncm = NonClientMetricsW { cb_size: size_of::<NonClientMetricsW>() as u32, ..NonClientMetricsW::default() };
    let np = GuestPtr::of(&mut ncm);
    let mut face = [0u16; 33];
    // SPI_GETNONCLIENTMETRICS.
    if k::SystemParametersInfoW(0x29, size_of::<NonClientMetricsW>() as u32, np, 0) != 0 {
        face[..32].copy_from_slice(&field!(np, NonClientMetricsW.message_font).read().face_name);
        if face[0] != 0 {
            return face;
        }
    }
    for (i, c) in "Segoe UI".encode_utf16().enumerate() {
        face[i] = c;
    }
    face
}
