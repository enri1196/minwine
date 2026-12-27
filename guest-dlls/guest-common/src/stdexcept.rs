//! The `std::exception` message helpers `__std_exception_copy` and
//! `__std_exception_destroy`: one core for vcruntime140's exports and
//! ucrtbase's (D894), and for msvcrt's class `exception` (D1230), each DLL
//! passing its allocator.

use crt::abi::StdExceptionData;

use crate::field;
use crate::ptr::{self, GuestPtr};

/// Store `{what, do_free}` at `to` (`__std_exception_data`,
/// `vcruntime_exception.h`), `_What` first, in separate stores; the hole after
/// `_DoFree` is never written (D688 rule 10).
fn store(to: GuestPtr<StdExceptionData>, what: GuestPtr<u8>, do_free: bool) {
    field!(to, StdExceptionData.what).write(what.arg());
    field!(to, StdExceptionData.do_free).write(do_free.into());
}

/// The message at `data`, and whether it is the object's own.
fn load(data: GuestPtr<StdExceptionData>) -> (GuestPtr<u8>, bool) {
    let what = GuestPtr::new(nt_types::wide(field!(data, StdExceptionData.what).read()));
    (what, field!(data, StdExceptionData.do_free).read() != 0)
}

/// `void __std_exception_copy(const __std_exception_data *from,
/// __std_exception_data *to)`: an owned message is copied into a block
/// `alloc` gives; a borrowed one is shared. If the copy cannot be
/// allocated, `to` gets no message (D168, open).
pub fn copy(
    from: GuestPtr<StdExceptionData>,
    to: GuestPtr<StdExceptionData>,
    alloc: impl FnOnce(usize) -> GuestPtr<u8>,
) {
    let (what, owned) = load(from);
    if !owned || what.is_null() {
        return store(to, what, false);
    }
    let size = ptr::strlen(what.addr()) + 1;
    let own = alloc(size);
    if !own.is_null() {
        ptr::copy(own.addr(), what.addr(), size as u64);
    }
    store(to, own, !own.is_null());
}

/// `void __std_exception_destroy(__std_exception_data *data)`: an owned
/// message goes to `free`, then `{NULL, false}`.
pub fn destroy(data: GuestPtr<StdExceptionData>, free: impl FnOnce(GuestPtr<u8>)) {
    let (what, owned) = load(data);
    if owned {
        free(what);
    }
    store(data, GuestPtr::null(), false);
}
