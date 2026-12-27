//! What the parts of ole32 that D1482 has not come to yet call the others
//! with: numbers. It goes away with the last of them.

pub mod base {
    use guest_common::object::{Answer, Com, Item, OK};
    use nt_types::Ptr;

    pub use crate::base::{HEAP, Vector, append, copied, last_error, now, push, to_bytes, to_units, zeroed};
    use crate::ptr::{GuestPtr, GuestSlice};

    pub fn text(p: u64) -> Result<Vector<u16>, u32> {
        crate::base::text(GuestPtr::new(p))
    }
    pub fn with_nul(s: &[u16]) -> Result<Vector<u16>, u32> {
        let mut v = copied(s)?;
        push(&mut v, 0)?;
        Ok(v)
    }
    pub fn array<T>(p: u64, n: usize) -> GuestSlice<T> {
        GuestSlice::new(GuestPtr::new(p), n)
    }
    pub fn task_text(s: &[u16]) -> Result<u64, u32> {
        Ok(crate::base::task_text(s)?.into_raw())
    }
    pub fn enumerate<T: Item>(v: Vector<T>) -> Result<Com, u32> {
        crate::base::enumerate(v).map(Com::from)
    }
    pub fn give(r: Result<Com, u32>, out: u64) -> Answer {
        r?.give(out);
        OK
    }
    pub fn is_ours(p: u64, vt: Ptr) -> bool {
        GuestPtr::<Ptr>::new(p).read() == vt
    }
}

/// A counted value without an interface of its own, and what it does at its
/// end.
#[macro_export]
macro_rules! counted {
    ($t:ty) => {
        $crate::counted!($t, |_e| {});
    };
    ($t:ty, |$e:ident| $end:block) => {
        impl guest_common::object::Class for $t {
            type Heads = [nt_types::Ptr; 1];
            type Heap = $crate::imports::ProcessHeap;
            fn heads() -> [nt_types::Ptr; 1] {
                [guest_common::object::inner_vtable::<Self>()]
            }
            fn find(&self, _iid: &[u8; 16]) -> Option<usize> {
                None
            }
            fn end(&self) {
                let $e = self;
                $end
            }
        }
    };
}

pub mod stamps {
    use guest_common::object::Com;

    use crate::base::{Vector, Wide};
    use crate::ptr::GuestPtr;
    pub use crate::stamps::{READ, format_name, format_of};

    pub fn read_all(stream: u64, buf: &mut [u8]) -> Result<(), u32> {
        crate::stamps::read_all(GuestPtr::new(stream), buf)
    }
    pub fn read_rest(stream: u64) -> Result<Vector<u8>, u32> {
        crate::stamps::read_rest(GuestPtr::new(stream))
    }
    pub fn open_stream(storage: u64, name: &str, mode: u32) -> Result<Com, u32> {
        crate::stamps::open_stream(GuestPtr::new(storage), &Wide::from_str(name)?, mode).map(Com::from)
    }
    pub fn open_named(storage: u64, name: &mut [u16; 32], mode: u32) -> Result<Com, u32> {
        crate::stamps::open_stream(GuestPtr::new(storage), &Wide::of(name)?, mode).map(Com::from)
    }
    pub fn put_stream(storage: u64, name: &str, data: &[u8]) -> Result<(), u32> {
        crate::stamps::put_stream(GuestPtr::new(storage), &Wide::from_str(name)?, data)
    }
    pub fn put_named(storage: u64, name: &mut [u16; 32], data: &[u8]) -> Result<(), u32> {
        crate::stamps::put_stream(GuestPtr::new(storage), &Wide::of(name)?, data)
    }
    pub fn class_of_storage(storage: u64) -> Result<[u8; 16], u32> {
        crate::stamps::class_of_storage(GuestPtr::new(storage))
    }
    pub fn class_in_stream(stream: u64) -> Result<[u8; 16], u32> {
        crate::stamps::class_in_stream(GuestPtr::new(stream))
    }
    pub fn write_user_type(storage: u64, cf: u32, user: &[u16]) -> Result<(), u32> {
        crate::stamps::write_user_type(GuestPtr::new(storage), cf, user)
    }
}

pub mod storage {
    use guest_common::object::{Answer, Com};

    use crate::ptr::GuestPtr;

    pub fn write_all(to: u64, data: &[u8]) -> Result<u64, u32> {
        crate::storage::write_all(GuestPtr::new(to), data)
    }
    pub fn open_storage(name: &[u16], mode: u32) -> Result<Com, u32> {
        crate::storage::open_storage(name, mode).map(Com::from)
    }
    pub fn open_storage_as_told(name: &[u16], mode: u32) -> Result<Com, u32> {
        crate::storage::open_storage_as_told(name, mode).map(Com::from)
    }
    pub fn is_storage(b: &mut dyn ole_core::Bytes) -> Answer {
        crate::storage::is_storage(b)
    }
}
