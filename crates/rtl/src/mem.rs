//! Guest memory as the container and compression functions use it (D1275):
//! the structures of bitmaps, trees, tables, atom tables, handle tables and
//! memory zones live in the program's memory, often embedded in its own, so
//! the logic works on addresses through [`Memory`]. ntdll implements it with
//! `ptr.rs`; the tests with a byte vector in both pointer widths.

use core::marker::PhantomData;

use nt_types::status::NtStatus;

/// A pointer-sized word of a process: `u64` on x64, `u32` on x86. The
/// structures are generic over it, so the tests check both layouts.
pub trait Word: Value {
    const BYTES: u64;
    /// Zero-extended.
    fn wide(self) -> u64;
    /// The low half on x86.
    fn narrow(v: u64) -> Self;
}

/// An integer a process's memory holds.
pub trait Value: Copy {
    fn load<M: Memory + ?Sized>(m: &M, at: u64) -> Self;
    fn store<M: Memory + ?Sized>(self, m: &mut M, at: u64);
}

macro_rules! values {
    ($($t:ty, $read:ident, $write:ident;)*) => { $(
        impl Value for $t {
            fn load<M: Memory + ?Sized>(m: &M, at: u64) -> Self {
                m.$read(at)
            }
            fn store<M: Memory + ?Sized>(self, m: &mut M, at: u64) {
                m.$write(at, self)
            }
        }
    )* };
}
values! {
    u8, read_u8, write_u8;
    u16, read_u16, write_u16;
    u32, read_u32, write_u32;
    u64, read_u64, write_u64;
}

impl Word for u64 {
    const BYTES: u64 = 8;
    fn wide(self) -> u64 {
        self
    }
    fn narrow(v: u64) -> u64 {
        v
    }
}

impl Word for u32 {
    const BYTES: u64 = 4;
    fn wide(self) -> u64 {
        u64::from(self)
    }
    fn narrow(v: u64) -> u32 {
        v as u32
    }
}

/// The address of a `T` in the process.
#[derive(Debug)]
pub struct At<T> {
    addr: u64,
    _type: PhantomData<fn() -> T>,
}

impl<T> Clone for At<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for At<T> {}

impl<T> At<T> {
    pub const fn new(addr: u64) -> At<T> {
        At { addr, _type: PhantomData }
    }

    pub const fn addr(self) -> u64 {
        self.addr
    }

    pub const fn is_null(self) -> bool {
        self.addr == 0
    }

    /// The same address, of a `U`.
    pub const fn cast<U>(self) -> At<U> {
        At::new(self.addr)
    }

    /// The `n`th `T` from here.
    pub const fn add(self, n: u64) -> At<T> {
        At::new(self.addr + n * size_of::<T>() as u64)
    }

    /// The field at `offset`; [`field!`](crate::field) names it.
    pub fn project<F>(self, offset: usize, _field: fn(T) -> F) -> At<F> {
        At::new(self.addr + offset as u64)
    }
}

/// The address of a field: `field!(at, Type<..>, name)`, where `at` is the
/// structure's address as a `u64`.
#[macro_export]
macro_rules! field {
    ($at:expr, $type:ty, $name:ident) => {
        $crate::mem::At::<$type>::new($at).project(core::mem::offset_of!($type, $name), |s: $type| s.$name)
    };
}

/// Reads and writes of a process. A bad address faults, as in the Windows
/// functions.
pub trait Memory {
    type Ptr: Word;

    fn read_u8(&self, at: u64) -> u8;
    fn read_u16(&self, at: u64) -> u16;
    fn read_u32(&self, at: u64) -> u32;
    fn read_u64(&self, at: u64) -> u64;
    fn write_u8(&mut self, at: u64, v: u8);
    fn write_u16(&mut self, at: u64, v: u16);
    fn write_u32(&mut self, at: u64, v: u32);
    fn write_u64(&mut self, at: u64, v: u64);
    /// `memmove`.
    fn copy(&mut self, dst: u64, src: u64, len: u64);
    fn fill(&mut self, at: u64, len: u64, byte: u8);

    fn get<T: Value>(&self, at: At<T>) -> T {
        T::load(self, at.addr)
    }

    fn set<T: Value>(&mut self, at: At<T>, v: T) {
        v.store(self, at.addr)
    }

    /// The pointer at `at`, zero-extended.
    fn ptr(&self, at: At<Self::Ptr>) -> u64 {
        self.get(at).wide()
    }

    fn set_ptr(&mut self, at: At<Self::Ptr>, v: u64) {
        self.set(at, Self::Ptr::narrow(v))
    }
}

/// A process with a heap.
pub trait Heap: Memory {
    /// `len` zeroed bytes, 0 without memory.
    fn allocate(&mut self, len: u64) -> u64;
    /// Free an [`allocate`](Heap::allocate) block; 0 is nothing.
    fn free(&mut self, at: u64);
}

/// A process whose address space the caller may change.
pub trait Pages: Memory {
    /// `len` bytes of zeroed pages, 0 without memory.
    fn map(&mut self, len: u64) -> u64;
    /// Give back a whole [`map`](Pages::map).
    fn unmap(&mut self, at: u64);
    /// Lock pages in memory, or unlock them.
    fn pin(&mut self, at: u64, len: u64, on: bool) -> NtStatus;
}

/// `LIST_ENTRY`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct ListEntry<P> {
    pub flink: P,
    pub blink: P,
}

/// Doubly linked lists of [`ListEntry`]s.
pub mod list {
    use super::{At, ListEntry, Memory};

    fn flink<M: Memory>(entry: u64) -> At<M::Ptr> {
        field!(entry, ListEntry<M::Ptr>, flink)
    }

    fn blink<M: Memory>(entry: u64) -> At<M::Ptr> {
        field!(entry, ListEntry<M::Ptr>, blink)
    }

    /// Make the entry at `head` an empty list.
    pub fn init<M: Memory>(m: &mut M, head: u64) {
        m.set_ptr(flink::<M>(head), head);
        m.set_ptr(blink::<M>(head), head);
    }

    pub fn next<M: Memory>(m: &M, entry: u64) -> u64 {
        m.ptr(flink::<M>(entry))
    }

    pub fn prev<M: Memory>(m: &M, entry: u64) -> u64 {
        m.ptr(blink::<M>(entry))
    }

    pub fn is_empty<M: Memory>(m: &M, head: u64) -> bool {
        next(m, head) == head
    }

    /// Link `entry` between `after` and the entry behind it.
    pub fn insert_after<M: Memory>(m: &mut M, after: u64, entry: u64) {
        let next = next(m, after);
        m.set_ptr(flink::<M>(entry), next);
        m.set_ptr(blink::<M>(entry), after);
        m.set_ptr(flink::<M>(after), entry);
        m.set_ptr(blink::<M>(next), entry);
    }

    /// `InsertTailList`.
    pub fn push_back<M: Memory>(m: &mut M, head: u64, entry: u64) {
        let last = prev(m, head);
        insert_after(m, last, entry);
    }

    /// `RemoveEntryList`.
    pub fn remove<M: Memory>(m: &mut M, entry: u64) {
        let (next, prev) = (next(m, entry), prev(m, entry));
        m.set_ptr(flink::<M>(prev), next);
        m.set_ptr(blink::<M>(next), prev);
    }
}

#[cfg(test)]
pub(crate) mod testing {
    extern crate std;
    use std::collections::BTreeSet;
    use std::vec::Vec;

    use super::{Heap, Memory, NtStatus, Pages, Word};

    /// The address of [`Fake`]'s first byte: above 0, so null is distinct.
    pub const BASE: u64 = 0x1_0000;

    /// A process with `P` pointers. An access outside it panics, as it would
    /// fault in the guest.
    pub struct Fake<P> {
        pub bytes: Vec<u8>,
        /// The heap blocks and mappings not freed yet.
        pub blocks: BTreeSet<u64>,
        /// The allocations after which every one fails.
        pub fail_after: Option<u32>,
        /// The ranges locked in memory, and how many may be.
        pub pinned: u32,
        pub pin_limit: u32,
        /// What [`Fake::alloc`] hands out next.
        next: u64,
        _ptr: core::marker::PhantomData<P>,
    }

    impl<P> Default for Fake<P> {
        fn default() -> Self {
            Fake {
                bytes: Vec::new(),
                blocks: BTreeSet::new(),
                fail_after: None,
                pinned: 0,
                pin_limit: 0,
                next: BASE,
                _ptr: core::marker::PhantomData,
            }
        }
    }

    impl<P> Fake<P> {
        /// `len` fresh bytes of 0xCC, 8-aligned, with a gap behind them.
        pub fn alloc(&mut self, len: u64) -> u64 {
            let at = self.next;
            self.next += (len + 15) & !7;
            self.bytes.resize((self.next - BASE) as usize, 0xCC);
            at
        }

        pub fn at(&self, at: u64, len: u64) -> &[u8] {
            let i = at.checked_sub(BASE).expect("address below the process") as usize;
            &self.bytes[i..i + len as usize]
        }

        pub fn at_mut(&mut self, at: u64, len: u64) -> &mut [u8] {
            let i = at.checked_sub(BASE).expect("address below the process") as usize;
            &mut self.bytes[i..i + len as usize]
        }

        /// A tracked block aligned to `align`, unless it is to fail.
        fn block(&mut self, len: u64, align: u64) -> u64 {
            if self.fail_after == Some(0) || len > 1 << 30 {
                return 0;
            }
            self.fail_after = self.fail_after.map(|n| n - 1);
            self.next = self.next.next_multiple_of(align);
            let at = self.alloc(len);
            self.blocks.insert(at);
            at
        }
    }

    impl<P: Word> Heap for Fake<P> {
        fn allocate(&mut self, len: u64) -> u64 {
            let at = self.block(len, 16);
            if at != 0 {
                self.fill(at, len, 0);
            }
            at
        }
        fn free(&mut self, at: u64) {
            assert!(at == 0 || self.blocks.remove(&at), "not a block: {at:#x}");
        }
    }

    impl<P: Word> Pages for Fake<P> {
        fn map(&mut self, len: u64) -> u64 {
            assert!(len.is_multiple_of(0x1000));
            let at = self.block(len, 0x1000);
            if at != 0 {
                self.fill(at, len, 0);
            }
            at
        }
        fn unmap(&mut self, at: u64) {
            self.free(at);
        }
        fn pin(&mut self, _at: u64, _len: u64, on: bool) -> NtStatus {
            if on && self.pinned == self.pin_limit {
                return NtStatus::WORKING_SET_QUOTA;
            }
            self.pinned = if on { self.pinned + 1 } else { self.pinned - 1 };
            NtStatus::SUCCESS
        }
    }

    impl<P: Word> Memory for Fake<P> {
        type Ptr = P;

        fn read_u8(&self, at: u64) -> u8 {
            self.at(at, 1)[0]
        }
        fn read_u16(&self, at: u64) -> u16 {
            u16::from_le_bytes(self.at(at, 2).try_into().unwrap())
        }
        fn read_u32(&self, at: u64) -> u32 {
            u32::from_le_bytes(self.at(at, 4).try_into().unwrap())
        }
        fn read_u64(&self, at: u64) -> u64 {
            u64::from_le_bytes(self.at(at, 8).try_into().unwrap())
        }
        fn write_u8(&mut self, at: u64, v: u8) {
            self.at_mut(at, 1)[0] = v;
        }
        fn write_u16(&mut self, at: u64, v: u16) {
            self.at_mut(at, 2).copy_from_slice(&v.to_le_bytes());
        }
        fn write_u32(&mut self, at: u64, v: u32) {
            self.at_mut(at, 4).copy_from_slice(&v.to_le_bytes());
        }
        fn write_u64(&mut self, at: u64, v: u64) {
            self.at_mut(at, 8).copy_from_slice(&v.to_le_bytes());
        }
        fn copy(&mut self, dst: u64, src: u64, len: u64) {
            if len == 0 {
                return;
            }
            let data = self.at(src, len).to_vec();
            self.at_mut(dst, len).copy_from_slice(&data);
        }
        fn fill(&mut self, at: u64, len: u64, byte: u8) {
            if len != 0 {
                self.at_mut(at, len).fill(byte);
            }
        }
    }

    /// A small deterministic generator for the tests' operation sequences.
    pub struct Lcg(pub u32);

    impl Lcg {
        pub fn next(&mut self) -> u32 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            self.0 >> 8
        }
        pub fn below(&mut self, n: u32) -> u32 {
            self.next() % n
        }
    }

    #[test]
    fn lists_link_and_unlink_in_both_widths() {
        fn run<P: Word>() {
            use super::list;
            let mut m = Fake::<P>::default();
            let head = m.alloc(2 * P::BYTES);
            let (a, b, c) = (m.alloc(2 * P::BYTES), m.alloc(2 * P::BYTES), m.alloc(2 * P::BYTES));
            list::init(&mut m, head);
            assert!(list::is_empty(&m, head));
            list::push_back(&mut m, head, a);
            list::push_back(&mut m, head, c);
            list::insert_after(&mut m, a, b);
            assert_eq!(
                [list::next(&m, head), list::next(&m, a), list::next(&m, b), list::next(&m, c)],
                [a, b, c, head]
            );
            list::remove(&mut m, b);
            assert_eq!((list::next(&m, a), list::prev(&m, c)), (c, a));
            list::remove(&mut m, a);
            list::remove(&mut m, c);
            assert!(list::is_empty(&m, head));
        }
        run::<u32>();
        run::<u64>();
    }
}
