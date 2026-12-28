//! The stream that `SHOpenRegStream` gives when there is no key (run C39). It is one
//! object for all, without memory and never freed: its counts are always the same,
//! and every method answers `E_NOTIMPL`.

use com::hr;
use guest_common::com::{Guid, ISequentialStream, ISequentialStreamVtbl, IStream, IStreamVtbl, IUnknown, Identified};
use nt_types::abi::StatStg;

use crate::ptr::{Arg64, GuestPtr, VTable};

type This = GuestPtr<IStream>;
type Base = GuestPtr<ISequentialStream>;

static METHODS: VTable<14> = VTable([
    query_interface as *const (),
    add_ref as *const (),
    release as *const (),
    ISequentialStreamVtbl::read_bytes(transfer),
    ISequentialStreamVtbl::write_bytes(transfer),
    IStreamVtbl::seek(seek),
    IStreamVtbl::set_size(set_size),
    IStreamVtbl::copy_to(copy_to),
    IStreamVtbl::commit(commit),
    IStreamVtbl::revert(revert),
    IStreamVtbl::lock_region(region),
    IStreamVtbl::unlock_region(region),
    IStreamVtbl::stat(stat),
    IStreamVtbl::clone(clone),
]);

/// An object is the address of its methods.
static STREAM: VTable<1> = VTable([&raw const METHODS as *const ()]);

pub fn stream() -> GuestPtr<IStream> {
    GuestPtr::new(nt_types::wide(STREAM.addr())) // raw-address: a static's
}

fn answer<T: crate::ptr::Pod + Default>(out: GuestPtr<T>) {
    if !out.is_null() {
        out.write(T::default());
    }
}

/// An `IStream` or an `IUnknown`, and not an `ISequentialStream`.
extern "system" fn query_interface(this: This, iid: GuestPtr<Guid>, out: GuestPtr<This>) -> u32 {
    let known = [IUnknown::IID, IStream::IID].contains(&iid.read());
    out.write(if known { this } else { GuestPtr::null() });
    if known { hr::S_OK } else { hr::E_NOINTERFACE }
}

extern "system" fn add_ref(_this: This) -> u32 {
    2
}

extern "system" fn release(_this: This) -> u32 {
    1
}

extern "system" fn transfer(_this: Base, _data: GuestPtr<u8>, _len: u32, count: GuestPtr<u32>) -> u32 {
    answer(count);
    hr::E_NOTIMPL
}

extern "system" fn seek(_this: This, _distance: Arg64, _origin: u32, position: GuestPtr<u64>) -> u32 {
    answer(position);
    hr::E_NOTIMPL
}

extern "system" fn set_size(_this: This, _size: Arg64) -> u32 {
    hr::E_NOTIMPL
}

extern "system" fn copy_to(_this: This, _to: This, _len: Arg64, read: GuestPtr<u64>, put: GuestPtr<u64>) -> u32 {
    answer(read);
    answer(put);
    hr::E_NOTIMPL
}

extern "system" fn commit(_this: This, _flags: u32) -> u32 {
    hr::E_NOTIMPL
}

extern "system" fn revert(_this: This) -> u32 {
    hr::E_NOTIMPL
}

extern "system" fn region(_this: This, _at: Arg64, _len: Arg64, _kind: u32) -> u32 {
    hr::E_NOTIMPL
}

/// The structure stays as it is.
extern "system" fn stat(_this: This, _out: GuestPtr<StatStg>, _flag: u32) -> u32 {
    hr::E_NOTIMPL
}

extern "system" fn clone(_this: This, out: GuestPtr<This>) -> u32 {
    out.write(GuestPtr::null());
    hr::E_NOTIMPL
}
