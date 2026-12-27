//! What a control keeps: the 8-byte [`Slot`]s of its block, each with the type
//! of what is in it (D1348), and its arrays of [`Items`].

use core::marker::PhantomData;
use core::mem::size_of;

use guest_common::field;
use guest_common::message::LParam;

use crate::handle::*;
use crate::imports::HeapBlock;
use crate::ptr::{self, GuestPtr, Pod};

/// What a [`Slot`] can hold.
pub(crate) trait Word: Copy {
    fn from_word(w: u64) -> Self;
    fn word(self) -> u64;
}

macro_rules! words {
    ($($t:ty: |$w:ident| $from:expr, |$v:ident| $to:expr;)*) => { $(
        impl Word for $t {
            fn from_word($w: u64) -> $t {
                $from
            }
            fn word(self) -> u64 {
                let $v = self;
                $to
            }
        }
    )* };
}

words! {
    bool: |w| w != 0, |v| u64::from(v);
    u8: |w| w as u8, |v| u64::from(v);
    i32: |w| w as i32, |v| v as i64 as u64;
    u32: |w| w as u32, |v| u64::from(v);
    usize: |w| w as usize, |v| v as u64;
    Hwnd: |w| Hwnd::from_wide(w), |v| v.wide();
    LParam: |w| LParam::number(w), |v| v.wide();
}

macro_rules! handle_words {
    ($($t:ty),*) => { words! { $( $t: |w| <$t>::from_wide(w), |v| v.wide(); )* } };
}
handle_words!(HModule, HPalette, HBrush, HFont, HBitmap, HIcon, HImageList);

/// A number that may not be set: bit 32 says that it is.
impl Word for Option<u32> {
    fn from_word(w: u64) -> Option<u32> {
        (w >> 32 != 0).then_some(w as u32)
    }
    fn word(self) -> u64 {
        self.map_or(0, |v| 1 << 32 | u64::from(v))
    }
}

/// A point.
impl Word for (i32, i32) {
    fn from_word(w: u64) -> (i32, i32) {
        (w as i32, (w >> 32) as i32)
    }
    fn word(self) -> u64 {
        u64::from(self.0 as u32) | u64::from(self.1 as u32) << 32
    }
}

/// A number or an address of the program's own, which only the program can
/// tell apart.
#[cfg(target_pointer_width = "64")]
impl Word for nt_types::Ptr {
    fn from_word(w: u64) -> nt_types::Ptr {
        w
    }
    fn word(self) -> u64 {
        self
    }
}

impl<T> Word for GuestPtr<T> {
    fn from_word(w: u64) -> GuestPtr<T> {
        GuestPtr::new(w)
    }
    fn word(self) -> u64 {
        self.addr()
    }
}

/// An index, -1 for none.
impl Word for Option<usize> {
    fn from_word(w: u64) -> Option<usize> {
        (w != u64::MAX).then_some(w as usize)
    }
    fn word(self) -> u64 {
        self.map_or(u64::MAX, |i| i as u64)
    }
}

/// 8 bytes of a control's block that hold a `T`. The blocks' sizes and layouts
/// are the ones a program can see (D688 rule 3), whatever the program's width,
/// so a handle or an address has 8 bytes in both. All zero is what a new block
/// has: no window, no handle, 0, false.
#[repr(transparent)]
pub(crate) struct Slot<T>(u64, PhantomData<fn() -> T>);

impl<T> Clone for Slot<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Slot<T> {}

impl Slot<crate::text::ItemText> {
    /// No text.
    pub(crate) const NONE: Self = Slot(0, PhantomData);
}

impl Slot<guest_common::message::LParam> {
    /// Zero.
    pub(crate) const NOTHING: Self = Slot(0, PhantomData);
}

impl<T: Word> Slot<T> {
    pub(crate) fn new(v: T) -> Slot<T> {
        Slot(v.word(), PhantomData)
    }

    pub(crate) fn get(self) -> T {
        T::from_word(self.0)
    }
}

/// A field of a block as [`get!`](crate::get) and [`set!`](crate::set) copy
/// it: a [`Slot`] as what it holds, a number as itself.
pub(crate) trait Kept: Pod {
    type Value;
    fn value(self) -> Self::Value;
    fn keep(v: Self::Value) -> Self;
}

impl<T: Word> Kept for Slot<T> {
    type Value = T;
    fn value(self) -> T {
        self.get()
    }
    fn keep(v: T) -> Slot<T> {
        Slot::new(v)
    }
}

macro_rules! kept_as_itself {
    ($($t:ty),*) => { $(
        impl Kept for $t {
            type Value = $t;
            fn value(self) -> $t {
                self
            }
            fn keep(v: $t) -> $t {
                v
            }
        }
    )* };
}
kept_as_itself!(u8, u16, i16, i32, u32, nt_types::abi::Rect);

/// Copying a field of a block or an item in and out.
pub(crate) trait Place<F: Kept>: Copy {
    fn get(self) -> F::Value;
    fn set(self, v: F::Value);

    /// Store `v`; what was there.
    fn swap(self, v: F::Value) -> F::Value {
        let old = self.get();
        self.set(v);
        old
    }
}

impl<F: Kept> Place<F> for GuestPtr<F> {
    fn get(self) -> F::Value {
        self.read().value()
    }
    fn set(self, v: F::Value) {
        self.write(F::keep(v));
    }
}

/// The heap block that a field of a control's block keeps, taken out of it.
pub(crate) fn taken<T>(place: GuestPtr<Slot<GuestPtr<T>>>) -> Option<HeapBlock> {
    HeapBlock::from_raw(place.swap(GuestPtr::null()).addr())
}

/// `get!(c, Block.field)`: a field of the block of the control `c`.
#[macro_export]
macro_rules! get {
    ($c:expr, $t:ident . $f:ident) => {
        $crate::block::Place::get(guest_common::field!($c.block, $t.$f))
    };
}

/// `set!(c, Block.field, v)`: `v` stored there. `v` is worked out first.
#[macro_export]
macro_rules! set {
    ($c:expr, $t:ident . $f:ident, $v:expr) => {{
        let v = $v;
        $crate::block::Place::set(guest_common::field!($c.block, $t.$f), v)
    }};
}

nt_types::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// Where a store's items are, how many there are and how many the items
    /// block holds: three slots of a block.
    #[repr(C)]
    pub(crate) struct ItemSlots {
        pub items: Slot<GuestPtr<u8>> = 0,
        pub len: Slot<usize> = 8,
        pub cap: Slot<usize> = 16,
    }
}

/// A growable array of `T`s whose [`ItemSlots`] are in a block, with the
/// layout and growth the controls' item arrays had before step 7 (zeroed
/// items blocks of the stride times 8, 16, 32, ... items), so a control's
/// items moved onto it without changing a block or an items block. The
/// stride is `size_of::<T>()`, plus the bytes a store's items carry after
/// their `T` ([`with_tail`](Self::with_tail): the tab control's program
/// data, whose size TCM_SETITEMEXTRA sets at run time).
///
/// The items block is comctl32's own process-heap block, whose address no
/// program is given. Like the block it is reached through `GuestPtr` and
/// copied in and out, never borrowed, and read again after every call out
/// of the DLL (D688 rule 1). It is not a `Vec`: the vector would live in
/// the block, which a program can reach through the window's extra bytes,
/// and would be borrowed there.
pub(crate) struct Items<T> {
    slots: GuestPtr<ItemSlots>,
    /// The bytes each item carries after its `T` (0 for most stores).
    tail: usize,
    _t: PhantomData<fn() -> T>,
}

impl<T> Clone for Items<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Items<T> {}

impl<T: Pod> Items<T> {
    /// The store at `slots` (a typed block's field).
    pub(crate) fn new(slots: GuestPtr<ItemSlots>) -> Items<T> {
        Items::with_tail(slots, 0)
    }

    /// The store at `slots` whose items each carry `tail` bytes after
    /// their `T` ([`tail`](Self::tail)), copied raw.
    pub(crate) fn with_tail(slots: GuestPtr<ItemSlots>, tail: usize) -> Items<T> {
        Items { slots, tail, _t: PhantomData }
    }

    fn block(self) -> GuestPtr<Slot<GuestPtr<u8>>> {
        field!(self.slots, ItemSlots.items)
    }

    fn count(self) -> GuestPtr<Slot<usize>> {
        field!(self.slots, ItemSlots.len)
    }

    fn cap(self) -> GuestPtr<Slot<usize>> {
        field!(self.slots, ItemSlots.cap)
    }

    /// One item's bytes: its `T` and its tail.
    fn stride(self) -> usize {
        size_of::<T>() + self.tail
    }

    pub(crate) fn len(self) -> usize {
        self.count().get()
    }

    pub(crate) fn is_empty(self) -> bool {
        self.len() == 0
    }

    /// The array itself, NULL while there is none: what a program is given
    /// by TBM_GETPTICS (D743), valid until the items change.
    pub(crate) fn base(self) -> GuestPtr<T> {
        self.block().get().cast()
    }

    /// Item `i` (below [`len`](Self::len); the caller checks).
    pub(crate) fn at(self, i: usize) -> GuestPtr<T> {
        self.block().get().add(self.stride() * i).cast()
    }

    /// The bytes item `i` carries after its `T` (as [`at`](Self::at)).
    pub(crate) fn tail(self, i: usize) -> GuestPtr<u8> {
        self.at(i).add(1).cast()
    }

    /// Item `i`'s place, if there is one.
    pub(crate) fn find(self, i: usize) -> Option<GuestPtr<T>> {
        (i < self.len()).then(|| self.at(i))
    }

    /// Item `i` copied out; `None` past the end.
    pub(crate) fn get(self, i: usize) -> Option<T> {
        self.find(i).map(GuestPtr::read)
    }

    /// The items' places, in order.
    pub(crate) fn places(self) -> impl Iterator<Item = GuestPtr<T>> {
        (0..self.len()).map(move |i| self.at(i))
    }

    /// `n` items' bytes, or as many between two places.
    fn bytes(self, n: usize) -> u64 {
        (self.stride() * n) as u64
    }

    /// A zeroed item inserted at `i` (clamped to the end); `None` without
    /// memory.
    pub(crate) fn insert(self, i: usize) -> Option<GuestPtr<T>> {
        let n = self.len();
        let i = i.min(n);
        let cap = self.cap().get();
        if n == cap {
            let new_cap = (cap * 2).max(8);
            let items = HeapBlock::new_zeroed(self.bytes(new_cap))?;
            if let Some(old) = HeapBlock::from_raw(self.block().get().addr()) {
                ptr::copy(items.addr(), old.addr(), self.bytes(n));
            }
            // The block's slots own the items until `clear`.
            self.block().set(GuestPtr::new(items.into_raw()));
            self.cap().set(new_cap);
        }
        let at = self.at(i);
        ptr::copy(self.at(i + 1).addr(), at.addr(), self.bytes(n - i));
        ptr::fill(at.addr(), self.bytes(1), 0);
        self.count().set(n + 1);
        Some(at)
    }

    /// Item `i` out (the caller freed what it owned).
    pub(crate) fn remove(self, i: usize) {
        let n = self.len();
        if i >= n {
            return;
        }
        ptr::copy(self.at(i).addr(), self.at(i + 1).addr(), self.bytes(n - i - 1));
        self.count().set(n - 1);
    }

    /// Every item out and the memory freed.
    pub(crate) fn clear(self) {
        drop(HeapBlock::from_raw(self.block().get().addr()));
        self.block().set(GuestPtr::null());
        self.count().set(0);
        self.cap().set(0);
    }

    /// Move item `from` to `to`.
    pub(crate) fn shift(self, from: usize, to: usize) {
        let n = self.len();
        if from >= n || to >= n || from == to {
            return;
        }
        let item = self.at(from).read();
        // The tail, up to 256 bytes, as the item arrays moved an item's
        // bytes before step 7.
        let mut tail = [0u8; 256];
        let tail = &mut tail[..self.tail.min(256)];
        ptr::read_bytes_into(self.tail(from), tail);
        if from < to {
            ptr::copy(self.at(from).addr(), self.at(from + 1).addr(), self.bytes(to - from));
        } else {
            ptr::copy(self.at(to + 1).addr(), self.at(to).addr(), self.bytes(from - to));
        }
        self.at(to).write(item);
        ptr::write_bytes(self.tail(to), tail);
    }
}
