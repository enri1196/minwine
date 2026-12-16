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

use core::sync::atomic::{AtomicU64, Ordering};

use crt::cxxeh::throw::{Thrown, adjust, property};
use crt::cxxeh::{CXX_CODE, CXX_PARAMETERS, MAGIC_FIRST, Mem};
use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of, call1, call2, call3, copy, fetch_add_u64, fill, read_u64};
use nt_types::NtStatus;
use nt_types::abi::ExceptionRecord;

use crate::layout::ExceptionPtr;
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
const OBJECT: u64 = 0xB0;
const _: () = assert!(RECORD + size_of::<ExceptionRecord>() as u64 <= OBJECT);

/// The immortal `bad_alloc` block: the same layout, its object a
/// `bad_alloc` (`exception`'s 0x18 bytes).
static BAD_ALLOC: [AtomicU64; (OBJECT as usize + 0x18) / 8] =
    [const { AtomicU64::new(0) }; (OBJECT as usize + 0x18) / 8];

fn ep(p: u64) -> GuestPtr<ExceptionPtr> {
    GuestPtr::new(p)
}

fn record_of(block: u64) -> GuestPtr<ExceptionRecord> {
    GuestPtr::new(block + RECORD)
}

/// Is `r` a C++ exception record (`_PER_IS_MSVC_EH`)?
fn is_cxx(r: &ExceptionRecord) -> bool {
    r.exception_code == CXX_CODE && r.number_parameters == CXX_PARAMETERS && r.exception_information[0] == MAGIC_FIRST
}

/// The object and ThrowInfo of the C++ record `r`, checked; a table that
/// does not check ends the process (`STATUS_INTERNAL_ERROR`), as a throw
/// of it would.
fn thrown(r: &ExceptionRecord, object: u64) -> Thrown {
    let [_, _, info, base, ..] = r.exception_information;
    Thrown::read(&Guest, object, info, base).unwrap_or_else(|_| guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR))
}

/// The size of the object the first catchable type describes.
fn object_size(r: &ExceptionRecord, object: u64) -> u64 {
    let t = thrown(r, object);
    let ct = t.catchable(&Guest, 0).unwrap_or_else(|_| guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR));
    u64::from(ct.size)
}

/// Copy the thrown object at `src` to `dst` as its first catchable type
/// says (`_CopyExceptionObject`): its bytes for a simple type or one
/// without a copy constructor, else the copy constructor (with 1 for a
/// type with a virtual base).
fn copy_object(r: &ExceptionRecord, dst: u64, src: u64) {
    let t = thrown(r, src);
    let ct = t.catchable(&Guest, 0).unwrap_or_else(|_| guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR));
    let from = adjust(&Guest, src, ct.pmd).unwrap_or_else(|_| guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR));
    if ct.properties & property::SIMPLE != 0 || ct.copy == 0 {
        copy(dst, from, u64::from(ct.size));
    } else if ct.properties & property::VIRTUAL_BASE != 0 {
        call3(ct.copy, dst, from, 1);
    } else {
        call2(ct.copy, dst, from);
    }
}

/// The immortal `bad_alloc` block, built on first use.
fn bad_alloc_block() -> u64 {
    let b = BAD_ALLOC.as_ptr() as u64;
    if BAD_ALLOC[OBJECT as usize / 8].load(Ordering::Acquire) == 0 {
        let obj = b + OBJECT;
        GuestPtr::<u64>::new(obj + 8).write(except::bad_allocation_text());
        GuestPtr::<u64>::new(obj + 16).write(0);
        let mut base = 0u64;
        imports::RtlPcToFileHeader(ptr::ti_bad_alloc(), addr_of(&mut base));
        let mut info = [0u64; ExceptionRecord::MAXIMUM_PARAMETERS];
        info[..4].copy_from_slice(&[MAGIC_FIRST, obj, ptr::ti_bad_alloc(), base]);
        record_of(b).write(ExceptionRecord {
            exception_code: CXX_CODE,
            exception_flags: ExceptionRecord::NONCONTINUABLE,
            number_parameters: CXX_PARAMETERS,
            exception_information: info,
            ..Default::default()
        });
        BAD_ALLOC[OBJECT as usize / 8].store(ptr::vt_bad_alloc(), Ordering::Release);
    }
    b
}

/// Store `(record, block)` in `dst` after releasing what `dst` held.
fn replace(dst: u64, block: u64) {
    release(dst);
    ep(dst).write(ExceptionPtr { ptr: block + RECORD, rep: block });
}

fn is_immortal(block: u64) -> bool {
    block == BAD_ALLOC.as_ptr() as u64
}

fn incref(block: u64) {
    if block != 0 && !is_immortal(block) {
        fetch_add_u64(block, 1);
    }
}

/// Drop `p`'s reference: the last one destroys the copied C++ object
/// (the ThrowInfo's destructor) and frees the block.
fn release(p: u64) {
    let block = field!(ep(p), ExceptionPtr.rep).read();
    if block == 0 || is_immortal(block) {
        return;
    }
    if fetch_add_u64(block, u64::MAX) == 1 {
        let r = record_of(block).read();
        if is_cxx(&r) {
            let t = thrown(&r, r.exception_information[1]);
            if t.destructor != 0 {
                call1(t.destructor, r.exception_information[1]);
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
    let block = imports::malloc(OBJECT + size);
    if block == 0 {
        return bad_alloc_block();
    }
    fill(block, OBJECT, 0);
    GuestPtr::<u64>::new(block).write(1);
    if cxx {
        copy_object(&r, block + OBJECT, object);
        r.exception_information[1] = block + OBJECT;
    }
    r.exception_record = 0;
    record_of(block).write(r);
    block
}

/// `void __ExceptionPtrCreate(void *)`: a null `exception_ptr`.
#[unsafe(export_name = "?__ExceptionPtrCreate@@YAXPEAX@Z")]
pub extern "C" fn create(p: u64) {
    ep(p).write(ExceptionPtr { ptr: 0, rep: 0 });
}

/// `void __ExceptionPtrDestroy(void *)`.
#[unsafe(export_name = "?__ExceptionPtrDestroy@@YAXPEAX@Z")]
pub extern "C" fn destroy(p: u64) {
    release(p);
}

/// `void __ExceptionPtrCopy(void *, const void *)`: copy construction.
#[unsafe(export_name = "?__ExceptionPtrCopy@@YAXPEAXPEBX@Z")]
pub extern "C" fn copy_ptr(dst: u64, src: u64) {
    let v = ep(src).read();
    incref(v.rep);
    ep(dst).write(v);
}

/// `void __ExceptionPtrAssign(void *, const void *)`.
#[unsafe(export_name = "?__ExceptionPtrAssign@@YAXPEAXPEBX@Z")]
pub extern "C" fn assign(dst: u64, src: u64) {
    let v = ep(src).read();
    incref(v.rep);
    release(dst);
    ep(dst).write(v);
}

/// `bool __ExceptionPtrToBool(const void *)`.
#[unsafe(export_name = "?__ExceptionPtrToBool@@YA_NPEBX@Z")]
pub extern "C" fn to_bool(p: u64) -> u8 {
    u8::from(field!(ep(p), ExceptionPtr.ptr).read() != 0)
}

/// `void __ExceptionPtrCurrentException(void *)`: the exception being
/// handled on this thread, copied; `p` is left as it is when there is
/// none.
#[unsafe(export_name = "?__ExceptionPtrCurrentException@@YAXPEAX@Z")]
pub extern "C" fn current_exception(p: u64) {
    let rec = read_u64(imports::__current_exception());
    if rec == 0 {
        return;
    }
    let r = GuestPtr::<ExceptionRecord>::new(rec).read();
    let object = if is_cxx(&r) { r.exception_information[1] } else { 0 };
    let block = capture(r, object);
    replace(p, block);
}

/// `void __ExceptionPtrCopyException(void *, const void *object, const
/// void *throw_info)` (`make_exception_ptr`): the record a `throw` of
/// `object` would raise, with a copy of the object.
#[unsafe(export_name = "?__ExceptionPtrCopyException@@YAXPEAXPEBX1@Z")]
pub extern "C" fn copy_exception(p: u64, object: u64, info: u64) {
    let mut base = 0u64;
    imports::RtlPcToFileHeader(info, addr_of(&mut base));
    let mut params = [0u64; ExceptionRecord::MAXIMUM_PARAMETERS];
    params[..4].copy_from_slice(&[MAGIC_FIRST, object, info, base]);
    let r = ExceptionRecord {
        exception_code: CXX_CODE,
        exception_flags: ExceptionRecord::NONCONTINUABLE,
        number_parameters: CXX_PARAMETERS,
        exception_information: params,
        ..Default::default()
    };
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
    let mut r = GuestPtr::<ExceptionRecord>::new(v.ptr).read();
    let mut local = [0u128; LOCAL / 16];
    if is_cxx(&r) {
        let src = r.exception_information[1];
        let size = object_size(&r, src);
        let dst = if size as usize <= LOCAL {
            addr_of(&mut local)
        } else {
            let h = imports::malloc(size);
            if h == 0 {
                except::bad_alloc();
            }
            h
        };
        copy_object(&r, dst, src);
        r.exception_information[1] = dst;
    }
    if own {
        release(p);
    }
    r.exception_record = 0;
    imports::RtlRaiseException(addr_of(&mut r));
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `[[noreturn]] void __ExceptionPtrRethrow(const void *)`.
#[unsafe(export_name = "?__ExceptionPtrRethrow@@YAXPEBX@Z")]
pub extern "C" fn rethrow_export(p: u64) -> ! {
    rethrow(p, false)
}

/// `[[noreturn]] void _Rethrow_future_exception(exception_ptr)`: the
/// argument is passed by address to a copy this function owns (the
/// Microsoft x64 ABI's by-value class argument), so its reference is
/// dropped before the raise.
#[unsafe(export_name = "?_Rethrow_future_exception@std@@YAXVexception_ptr@1@@Z")]
pub extern "C" fn rethrow_future_exception(p: u64) -> ! {
    rethrow(p, true)
}
