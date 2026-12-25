//! `exception_ptr` (D906): the `__ExceptionPtr*` functions the header's
//! `exception_ptr` members call, and `_Rethrow_future_exception`.
//!
//! The object is the STL's `shared_ptr<const EXCEPTION_RECORD>` layout,
//! two pointers: the record, and the control block. minwine's control
//! block is its own (programs only reach it through these functions): a
//! reference count, then the copied record, then the copied C++ object.
//! The behaviour follows the STL's `excptptr.cpp` (read for behaviour,
//! not copied): a C++ exception's object is copied with its first
//! catchable type's copy constructor (or its bytes when the type is
//! simple or has none) and destroyed with the ThrowInfo's destructor when
//! the last reference goes; `rethrow_exception` copies the object again
//! into its own frame and raises the copied record; a null pointer throws
//! `bad_exception`; a failed allocation gives the one immortal
//! `bad_alloc` pointer. Not observed on Windows.

#[cfg(not(target_arch = "x86"))]
use crt::cxxeh::CXX_PARAMETERS;
use crt::cxxeh::throw::{CatchableType, property};
#[cfg(not(target_arch = "x86"))]
use crt::cxxeh::throw::{Thrown, adjust};
#[cfg(target_arch = "x86")]
use crt::cxxeh::x86::{CXX_PARAMETERS, Thrown32 as Thrown, adjust};
use crt::cxxeh::{CXX_CODE, MAGIC_FIRST, Mem};
use guest_common::field;
use guest_common::ptr::{
    GuestPtr, PTR_BYTES, addr_of, copy, fetch_add_ptr, fill, load_ptr, read_ptr, store_ptr_release, write_ptr,
};
use nt_types::abi::ExceptionRecord;
use nt_types::{NtStatus, narrow, pick, wide};

use core::sync::atomic::AtomicU64;

use crate::layout::{Exception, ExceptionPtr, Slot};
use crate::{except, imports, ptr};

/// The program's memory, read under the guest-pointer contract (D14).
struct Guest;

impl Mem for Guest {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        copy(buf.as_mut_ptr() as u64, addr, buf.len() as u64);
        true
    }
}

/// The control block: the count at 0, the record at `RECORD`, the object
/// at `OBJECT`.
const RECORD: u64 = 0x10;
const OBJECT: u64 = pick(0xB0, 0x60) as u64;
const _: () = assert!(RECORD + size_of::<ExceptionRecord>() as u64 <= OBJECT);

/// The immortal `bad_alloc` block: the same layout, its object a
/// `bad_alloc` (an `exception`).
static BAD_ALLOC: [AtomicU64; (OBJECT as usize + size_of::<Exception>()).div_ceil(8)] =
    [const { AtomicU64::new(0) }; (OBJECT as usize + size_of::<Exception>()).div_ceil(8)];

fn ep(p: u64) -> GuestPtr<ExceptionPtr> {
    GuestPtr::new(p)
}

fn record_of(block: u64) -> GuestPtr<ExceptionRecord> {
    GuestPtr::new(block + RECORD)
}

/// Is `r` a C++ exception record (`_PER_IS_MSVC_EH`)?
fn is_cxx(r: &ExceptionRecord) -> bool {
    r.exception_code == CXX_CODE
        && r.number_parameters == CXX_PARAMETERS
        && wide(r.exception_information[0]) == MAGIC_FIRST
}

/// The object and ThrowInfo of the C++ record `r`, checked; a table that
/// does not check ends the process (`STATUS_INTERNAL_ERROR`), as a throw
/// of it would.
fn thrown(r: &ExceptionRecord, object: u64) -> Thrown {
    let [_, _, info, base, ..] = r.exception_information;
    #[cfg(not(target_arch = "x86"))]
    let t = Thrown::read(&Guest, object, info, base);
    // The x86 tables hold addresses: the fourth parameter is not used.
    #[cfg(target_arch = "x86")]
    let t = {
        let _ = base;
        Thrown::read(&Guest, narrow(object), info)
    };
    t.unwrap_or_else(bad)
}

/// A table that does not check.
fn bad<T>(_: crt::cxxeh::Error) -> T {
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// The first catchable type of `r`'s object at `object`.
fn first_type(r: &ExceptionRecord, object: u64) -> CatchableType {
    thrown(r, object).catchable(&Guest, 0).unwrap_or_else(bad)
}

/// The parameters of a C++ exception: the magic number, the object, its
/// ThrowInfo and, on x64, the ThrowInfo's image.
fn cxx_record(object: u64, info: u64) -> ExceptionRecord {
    let mut params = [0; ExceptionRecord::MAXIMUM_PARAMETERS];
    params[..3].copy_from_slice(&[narrow(MAGIC_FIRST), narrow(object), narrow(info)]);
    #[cfg(not(target_arch = "x86"))]
    imports::RtlPcToFileHeader(info, addr_of(&mut params[3]));
    ExceptionRecord {
        exception_code: CXX_CODE,
        exception_flags: ExceptionRecord::NONCONTINUABLE,
        number_parameters: CXX_PARAMETERS,
        exception_information: params,
        ..Default::default()
    }
}

/// The size of the object the first catchable type describes.
fn object_size(r: &ExceptionRecord, object: u64) -> u64 {
    u64::from(first_type(r, object).size)
}

/// Copy the thrown object at `src` to `dst` as its first catchable type
/// says (`_CopyExceptionObject`): its bytes for a simple type or one
/// without a copy constructor, else the copy constructor (with 1 for a
/// type with a virtual base).
fn copy_object(r: &ExceptionRecord, dst: u64, src: u64) {
    let ct = first_type(r, src);
    #[cfg(not(target_arch = "x86"))]
    let from = adjust(&Guest, src, ct.pmd).unwrap_or_else(bad);
    #[cfg(target_arch = "x86")]
    let from = wide(adjust(&Guest, narrow(src), ct.pmd).unwrap_or_else(bad));
    if ct.properties & property::SIMPLE != 0 || ct.copy == 0 {
        copy(dst, from, u64::from(ct.size));
    } else if ct.properties & property::VIRTUAL_BASE != 0 {
        ptr::member_at_int(ct.copy, dst, narrow(from), 1);
    } else {
        ptr::member_at(ct.copy, dst, narrow(from));
    }
}

/// The immortal `bad_alloc` block, built on first use.
fn bad_alloc_block() -> u64 {
    let b = BAD_ALLOC.as_ptr() as u64;
    let obj = b + OBJECT;
    if load_ptr(obj) == 0 {
        write_ptr(obj + PTR_BYTES, except::bad_allocation_text());
        write_ptr(obj + 2 * PTR_BYTES, 0);
        record_of(b).write(cxx_record(obj, ptr::ti_bad_alloc()));
        store_ptr_release(obj, ptr::vt_bad_alloc());
    }
    b
}

/// Store `(record, block)` in `dst` after releasing what `dst` held.
fn replace(dst: u64, block: u64) {
    release(dst);
    ep(dst).write(ExceptionPtr { ptr: narrow(block + RECORD), rep: narrow(block) });
}

fn is_immortal(block: u64) -> bool {
    block == BAD_ALLOC.as_ptr() as u64
}

fn incref(block: u64) {
    if block != 0 && !is_immortal(block) {
        fetch_add_ptr(block, 1);
    }
}

/// Drop `p`'s reference: the last one destroys the copied C++ object
/// (the ThrowInfo's destructor) and frees the block.
fn release(p: u64) {
    let block = field!(ep(p), ExceptionPtr.rep).get();
    if block == 0 || is_immortal(block) {
        return;
    }
    if fetch_add_ptr(block, u64::MAX) == 1 {
        let r = record_of(block).read();
        if is_cxx(&r) {
            let object = wide(r.exception_information[1]);
            let destructor = wide(thrown(&r, object).destructor);
            if destructor != 0 {
                ptr::member(destructor, object);
            }
        }
        imports::free(block);
    }
}

/// A new block holding a copy of record `r` and, for a C++ record, of its
/// object at `object`; the immortal `bad_alloc` one if there is no memory.
fn capture(mut r: ExceptionRecord, object: u64) -> u64 {
    let cxx = is_cxx(&r);
    let size = if cxx { object_size(&r, object) } else { 0 };
    let block = wide(imports::malloc(OBJECT + size));
    if block == 0 {
        return bad_alloc_block();
    }
    fill(block, OBJECT, 0);
    write_ptr(block, 1);
    if cxx {
        copy_object(&r, block + OBJECT, object);
        r.exception_information[1] = narrow(block + OBJECT);
    }
    r.exception_record = 0;
    record_of(block).write(r);
    block
}

/// `void __ExceptionPtrCreate(void *)`: a null `exception_ptr`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?__ExceptionPtrCreate@@YAXPEAX@Z"))]
pub extern "C" fn create(p: u64) {
    ep(p).write(ExceptionPtr { ptr: 0, rep: 0 });
}

/// `void __ExceptionPtrDestroy(void *)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?__ExceptionPtrDestroy@@YAXPEAX@Z"))]
pub extern "C" fn destroy(p: u64) {
    release(p);
}

/// `void __ExceptionPtrCopy(void *, const void *)`: copy construction.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?__ExceptionPtrCopy@@YAXPEAXPEBX@Z"))]
pub extern "C" fn copy_ptr(dst: u64, src: u64) {
    let v = ep(src).read();
    incref(wide(v.rep));
    ep(dst).write(v);
}

/// `void __ExceptionPtrAssign(void *, const void *)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?__ExceptionPtrAssign@@YAXPEAXPEBX@Z"))]
pub extern "C" fn assign(dst: u64, src: u64) {
    let v = ep(src).read();
    incref(wide(v.rep));
    release(dst);
    ep(dst).write(v);
}

/// `bool __ExceptionPtrToBool(const void *)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?__ExceptionPtrToBool@@YA_NPEBX@Z"))]
pub extern "C" fn to_bool(p: u64) -> u8 {
    u8::from(field!(ep(p), ExceptionPtr.ptr).read() != 0)
}

/// `void __ExceptionPtrCurrentException(void *)`: the exception being
/// handled on this thread, copied; `p` is left as it is when there is
/// none.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?__ExceptionPtrCurrentException@@YAXPEAX@Z"))]
pub extern "C" fn current_exception(p: u64) {
    let rec = read_ptr(wide(imports::__current_exception()));
    if rec == 0 {
        return;
    }
    let r = GuestPtr::<ExceptionRecord>::new(rec).read();
    let object = if is_cxx(&r) { wide(r.exception_information[1]) } else { 0 };
    let block = capture(r, object);
    replace(p, block);
}

/// `void __ExceptionPtrCopyException(void *, const void *object, const
/// void *throw_info)` (`make_exception_ptr`): the record a `throw` of
/// `object` would raise, with a copy of the object.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?__ExceptionPtrCopyException@@YAXPEAXPEBX1@Z"))]
pub extern "C" fn copy_exception(p: u64, object: u64, info: u64) {
    let r = cxx_record(object, info);
    let block = capture(r, object);
    replace(p, block);
}

/// The most bytes of a rethrown object copied into the rethrowing frame;
/// a larger one goes to the heap and is not freed once handled.
const LOCAL: usize = 1024;

/// Raise `p`'s exception again, its C++ object copied into this frame
/// (the handler destroys it), after dropping `p`'s reference when `own`.
fn rethrow(p: u64, own: bool) -> ! {
    let v = ep(p).read();
    if v.ptr == 0 {
        if own {
            release(p);
        }
        except::bad_exception();
    }
    let mut r = GuestPtr::<ExceptionRecord>::new(wide(v.ptr)).read();
    let mut local = [0u128; LOCAL / 16];
    if is_cxx(&r) {
        let src = wide(r.exception_information[1]);
        let size = object_size(&r, src);
        let dst = if size as usize <= LOCAL {
            addr_of(&mut local)
        } else {
            let h = wide(imports::malloc(size));
            if h == 0 {
                except::bad_alloc();
            }
            h
        };
        copy_object(&r, dst, src);
        r.exception_information[1] = narrow(dst);
    }
    if own {
        release(p);
    }
    r.exception_record = 0;
    imports::RtlRaiseException(addr_of(&mut r));
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `[[noreturn]] void __ExceptionPtrRethrow(const void *)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?__ExceptionPtrRethrow@@YAXPEBX@Z"))]
pub extern "C" fn rethrow_export(p: u64) -> ! {
    rethrow(p, false)
}

/// `[[noreturn]] void _Rethrow_future_exception(exception_ptr)`: the
/// argument is passed by address to a copy this function owns (the
/// Microsoft x64 ABI's by-value class argument; on x86, the argument itself), so its reference is
/// dropped before the raise.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Rethrow_future_exception@std@@YAXVexception_ptr@1@@Z"))]
pub extern "C" fn rethrow_future_exception(p: u64) -> ! {
    rethrow(p, true)
}
