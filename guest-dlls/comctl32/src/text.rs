//! The texts of the controls' items (D1348): the item's own copy, or the
//! marker that has the parent asked each time.

use crate::block::Word;
use crate::imports::{self as im, HeapBlock};
use crate::ptr::{self, GuestPtr, GuestSlice};

/// `LPSTR_TEXTCALLBACK`, -1 as an address of the program's width (D1347).
pub(crate) const TEXT_CALLBACK: GuestPtr<u16> = GuestPtr::new(u64::MAX);

/// An item's text: none, a heap copy that the item owns, or the callback
/// marker. A copy is freed with [`free`](Self::free) when the item goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ItemText(GuestPtr<u16>);

impl Word for ItemText {
    fn from_word(w: u64) -> ItemText {
        ItemText(GuestPtr::new(w))
    }
    fn word(self) -> u64 {
        self.0.addr()
    }
}

impl ItemText {
    pub(crate) const NONE: ItemText = ItemText(GuestPtr::null());
    pub(crate) const CALLBACK: ItemText = ItemText(TEXT_CALLBACK);

    /// A copy of the program's NUL-terminated string at `p`: Unicode, or ANSI
    /// converted (code page CP_ACP). None for NULL or the callback marker, or
    /// without memory.
    pub(crate) fn copy(p: GuestPtr<u16>, ansi: bool) -> ItemText {
        if p.is_null() || p == TEXT_CALLBACK {
            return ItemText::NONE;
        }
        let copy = if ansi {
            let n = im::MultiByteToWideChar(0, 0, p.cast(), -1, GuestPtr::null(), 0);
            if n <= 0 {
                return ItemText::NONE;
            }
            HeapBlock::new_zeroed(2 * n as u64).inspect(|w| {
                im::MultiByteToWideChar(0, 0, p.cast(), -1, GuestPtr::new(w.addr()), n);
            })
        } else {
            HeapBlock::from_units(ptr::wide_str(p).iter())
        };
        ItemText(GuestPtr::new(copy.map_or(0, HeapBlock::into_raw)))
    }

    /// A copy of `s`, up to its NUL if it has one; none without memory.
    pub(crate) fn of(s: &[u16]) -> ItemText {
        let units = s.iter().copied().take_while(|&c| c != 0);
        ItemText(GuestPtr::new(HeapBlock::from_units(units).map_or(0, HeapBlock::into_raw)))
    }

    /// As [`copy`](Self::copy), but the callback marker stays one.
    pub(crate) fn given(p: GuestPtr<u16>, ansi: bool) -> ItemText {
        if p == TEXT_CALLBACK { ItemText::CALLBACK } else { ItemText::copy(p, ansi) }
    }

    /// The same for a tree or list view's item, whose marker a program may
    /// also give with only its low half right.
    pub(crate) fn given_or_marked(p: nt_types::Ptr, ansi: bool) -> ItemText {
        if p as i32 == -1 { ItemText::CALLBACK } else { ItemText::copy(GuestPtr::new(nt_types::wide(p)), ansi) }
    }

    /// The item is done with it.
    pub(crate) fn free(self) {
        if self != ItemText::CALLBACK {
            drop(HeapBlock::from_raw(self.0.addr()));
        }
    }

    pub(crate) fn is_none(self) -> bool {
        self == ItemText::NONE
    }

    pub(crate) fn is_callback(self) -> bool {
        self == ItemText::CALLBACK
    }

    /// Where it is: NULL for none, or the marker.
    pub(crate) const fn ptr(self) -> GuestPtr<u16> {
        self.0
    }

    /// Its characters; none for a callback.
    pub(crate) fn chars(self) -> GuestSlice<u16> {
        if self.is_none() || self.is_callback() { GuestSlice::new(self.0, 0) } else { ptr::wide_str(self.0) }
    }

    /// How many characters it is, or bytes in ANSI.
    pub(crate) fn units(self, ansi: bool) -> usize {
        let s = self.chars();
        if !ansi {
            return s.len();
        }
        let none = GuestPtr::null();
        im::WideCharToMultiByte(0, 0, s.ptr(), s.len() as i32, none, 0, GuestPtr::null(), GuestPtr::null()).max(0)
            as usize
    }

    /// Copy it into the program's buffer; the characters copied.
    pub(crate) fn put(self, to: Buffer) -> usize {
        to.put(self.chars())
    }
}

/// A program's buffer for a text: `max` characters, Unicode or ANSI.
#[derive(Clone, Copy)]
pub(crate) struct Buffer {
    pub at: GuestPtr<u16>,
    pub max: i32,
    pub ansi: bool,
}

impl Buffer {
    /// Copy `s` there, NUL-terminated and cut to fit; the characters copied.
    pub(crate) fn put(self, s: GuestSlice<u16>) -> usize {
        if self.at.is_null() || self.max <= 0 {
            return 0;
        }
        let room = self.max - 1;
        let n = s.len().min(room as usize);
        if self.ansi {
            let to: GuestPtr<u8> = self.at.cast();
            let w = if n > 0 {
                im::WideCharToMultiByte(0, 0, s.ptr(), n as i32, to, room, GuestPtr::null(), GuestPtr::null()).max(0)
            } else {
                0
            };
            to.add(w as usize).write(0);
            return w as usize;
        }
        if n > 0 {
            ptr::copy(self.at.addr(), s.ptr().addr(), 2 * n as u64);
        }
        self.at.add(n).write(0);
        n
    }
}

/// An item's text, ready to draw or copy: the item's own string, or one
/// its parent gave for the callback marker.
pub(crate) struct Text {
    /// The parent's answer, kept here.
    own: Option<HeapBlock>,
    chars: GuestSlice<u16>,
}

impl Text {
    /// The item's own string.
    pub(crate) fn stored(s: ItemText) -> Text {
        Text { own: None, chars: s.chars() }
    }

    /// The parent's answer at `p`, copied.
    pub(crate) fn given(p: GuestPtr<u16>, ansi: bool) -> Text {
        let copy = ItemText::copy(p, ansi);
        Text { chars: copy.chars(), own: HeapBlock::from_raw(copy.ptr().addr()) }
    }

    /// The characters in `block`, up to a NUL.
    pub(crate) fn kept(block: HeapBlock) -> Text {
        Text { chars: ptr::wide_str(GuestPtr::new(block.addr())), own: Some(block) }
    }

    pub(crate) fn chars(&self) -> GuestSlice<u16> {
        self.chars
    }

    /// Is there no text at all, not even an empty one?
    pub(crate) fn is_none(&self) -> bool {
        self.chars.is_null()
    }

    /// For an item to keep: the parent's answer, or a copy of the item's.
    pub(crate) fn into_item(self) -> ItemText {
        match self.own {
            Some(b) => ItemText(GuestPtr::new(b.into_raw())),
            None => ItemText::copy(self.chars.ptr(), false),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.chars.len()
    }
}

/// The characters a *_GETDISPINFO notification has room for.
pub(crate) const CALLBACK_TEXT: i32 = 260;
