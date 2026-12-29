//! The class object of `CWMADecMediaObject`.

use guest_common::com::{Guid, IClassFactory, IUnknown};
use guest_common::object::{Answer, OK, check, create};
use guest_common::{class, implement};
use mfcore::hr;

use crate::GuestPtr;
use crate::decoder;
use crate::imports::ProcessHeap;

struct Factory;

class! { Factory in ProcessHeap { IClassFactory } }

implement! {
    IClassFactory for Factory {
        fn create_instance(_s, outer: GuestPtr<IUnknown>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) {
            if out.is_null() || iid.is_null() {
                return Err(hr::E_POINTER);
            }
            out.write(GuestPtr::null());
            if !outer.is_null() {
                return Err(hr::CLASS_E_NOAGGREGATION);
            }
            check(decoder::new()?.ptr().query_interface(iid, out))
        }
        fn lock_server(_s: Uncounted, _lock: u32) {
            OK
        }
    }
}

/// A class object's interface `iid`.
pub fn factory(iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> Answer {
    check(create(Factory)?.as_ptr::<IClassFactory>().query_interface(iid, out))
}
