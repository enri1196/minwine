//! The `std::exception` message helpers `__std_exception_copy` and
//! `__std_exception_destroy`: one core for vcruntime140's exports and
//! ucrtbase's (D894), each DLL passing its allocator.

use crt::abi::StdExceptionData;

use crate::field;
use crate::ptr::{GuestPtr, copy as copy_bytes, strlen};

/// `__std_exception_data *` (`vcruntime_exception.h`). Its two fields are
/// separate stores; the hole after `_DoFree` is never written (D688 rule
/// 10).
fn data_at(addr: u64) -> GuestPtr<StdExceptionData> {
    GuestPtr::new(addr)
}

/// Store `{what, do_free}` at `to`, `_What` first.
fn store(to: u64, what: u64, do_free: u8) {
    field!(data_at(to), StdExceptionData.what).write(nt_types::narrow(what));
    field!(data_at(to), StdExceptionData.do_free).write(do_free);
}

/// `void __std_exception_copy(const __std_exception_data *from,
/// __std_exception_data *to)`: an owned message is copied into a block
/// `alloc` gives; a borrowed one is shared. If the copy cannot be
/// allocated, `to` gets no message (D168, open).
pub fn copy(from: u64, to: u64, alloc: impl FnOnce(u64) -> u64) {
    let what = field!(data_at(from), StdExceptionData.what).read();
    if field!(data_at(from), StdExceptionData.do_free).read() == 0 || what == 0 {
        store(to, nt_types::wide(what), 0);
        return;
    }
    let n = strlen(nt_types::wide(what)) as u64 + 1;
    let p = alloc(n);
    if p == 0 {
        store(to, 0, 0);
        return;
    }
    copy_bytes(p, nt_types::wide(what), n);
    store(to, p, 1);
}

/// `void __std_exception_destroy(__std_exception_data *data)`: an owned
/// message goes to `free`, then `{NULL, false}`.
pub fn destroy(data: u64, free: impl FnOnce(u64)) {
    if field!(data_at(data), StdExceptionData.do_free).read() != 0 {
        free(nt_types::wide(field!(data_at(data), StdExceptionData.what).read()));
    }
    store(data, 0, 0);
}
