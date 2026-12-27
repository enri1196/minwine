//! `exception_ptr` (D906): the `__ExceptionPtr*` functions the header's
//! `exception_ptr` members call, and `_Rethrow_future_exception`.
//!
//! The object is the STL's `shared_ptr<const EXCEPTION_RECORD>` layout,
//! two pointers: the record, and the control block. minwine's control
//! block is its own (programs only reach it through these functions): an
//! [`ExceptionBlock`], then the copied C++ object.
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
use guest_common::ptr::fetch_add_ptr;
use nt_types::abi::ExceptionRecord;
use nt_types::{NtStatus, narrow, wide};

use core::ffi::c_void;

use crt::abi::{StdExceptionData, ThrowInfo};

use crate::layout::{Exception, ExceptionBlock, ExceptionPtr, Obj};
use crate::ptr::{GuestPtr, Method, StaticObj, copy};
use crate::{alloc, except, imports, ptr};

/// The C++ object that was thrown, or a copy of it: only its ThrowInfo says
/// what it is.
type Object = GuestPtr<c_void>;

/// The program's memory, read under the guest-pointer contract (D14).
struct Guest;

impl Mem for Guest {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        guest_common::ptr::copy(buf.as_mut_ptr() as u64, addr, buf.len() as u64);
        true
    }
}

/// The immortal `bad_alloc` block, built at attach: a block and its object,
/// a `bad_alloc` (an `exception`).
#[repr(C)]
struct BadAlloc {
    block: ExceptionBlock,
    object: Exception,
}

static BAD_ALLOC: StaticObj<BadAlloc> = StaticObj::new();

/// A control block; null in a null `exception_ptr`.
impl Obj<ExceptionBlock> {
    fn record(self) -> GuestPtr<ExceptionRecord> {
        field!(*self, ExceptionBlock.record)
    }

    /// The copied object, after the block.
    fn object(self) -> Object {
        self.add(1).cast()
    }

    /// Is there nothing to count: no block, or the immortal one?
    fn is_uncounted(self) -> bool {
        self.is_null() || self == bad_alloc_block()
    }

    fn add_ref(self) {
        if !self.is_uncounted() {
            fetch_add_ptr(field!(*self, ExceptionBlock.count).addr(), 1);
        }
    }

    /// Drop a reference: the last one destroys the copied C++ object (the
    /// ThrowInfo's destructor) and frees the block.
    fn release(self) {
        if self.is_uncounted() || fetch_add_ptr(field!(*self, ExceptionBlock.count).addr(), u64::MAX) != 1 {
            return;
        }
        let r = self.record().read();
        if is_cxx(&r) {
            let object = object_of(&r);
            let destructor = wide(thrown(&r, object).destructor);
            if destructor != 0 {
                Method::<c_void, (), ()>::new(destructor).call(Obj::at(object), ());
            }
        }
        alloc::free(*self);
    }
}

/// An `exception_ptr` of the program's.
impl Obj<ExceptionPtr> {
    fn block(self) -> Obj<ExceptionBlock> {
        Obj::at(field!(*self, ExceptionPtr.rep).read())
    }

    /// Point it at `block`, whose reference it takes, after releasing what
    /// it held.
    fn replace(self, block: Obj<ExceptionBlock>) {
        self.block().release();
        self.write(ExceptionPtr { ptr: block.record(), rep: *block });
    }
}

/// Is `r` a C++ exception record (`_PER_IS_MSVC_EH`)?
fn is_cxx(r: &ExceptionRecord) -> bool {
    r.exception_code == CXX_CODE
        && r.number_parameters == CXX_PARAMETERS
        && wide(r.exception_information[0]) == MAGIC_FIRST
}

/// The object that the C++ record `r` names.
fn object_of(r: &ExceptionRecord) -> Object {
    GuestPtr::new(wide(r.exception_information[1]))
}

/// The object and ThrowInfo of the C++ record `r`, checked; a table that
/// does not check ends the process (`STATUS_INTERNAL_ERROR`), as a throw
/// of it would.
fn thrown(r: &ExceptionRecord, object: Object) -> Thrown {
    let [_, _, info, base, ..] = r.exception_information;
    #[cfg(not(target_arch = "x86"))]
    let t = Thrown::read(&Guest, object.addr(), info, base);
    // The x86 tables hold addresses: the fourth parameter is not used.
    #[cfg(target_arch = "x86")]
    let t = {
        let _ = base;
        Thrown::read(&Guest, object.arg(), info)
    };
    t.unwrap_or_else(bad)
}

/// A table that does not check.
fn bad<T>(_: crt::cxxeh::Error) -> T {
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// The first catchable type of `r`'s object at `object`.
fn first_type(r: &ExceptionRecord, object: Object) -> CatchableType {
    thrown(r, object).catchable(&Guest, 0).unwrap_or_else(bad)
}

/// The parameters of a C++ exception: the magic number, the object, its
/// ThrowInfo and, on x64, the ThrowInfo's image.
fn cxx_record(object: Object, info: GuestPtr<ThrowInfo>) -> ExceptionRecord {
    let mut params = [0; ExceptionRecord::MAXIMUM_PARAMETERS];
    params[..3].copy_from_slice(&[narrow(MAGIC_FIRST), object.arg(), info.arg()]);
    #[cfg(not(target_arch = "x86"))]
    imports::RtlPcToFileHeader(info.addr(), GuestPtr::of(&mut params[3]));
    ExceptionRecord {
        exception_code: CXX_CODE,
        exception_flags: ExceptionRecord::NONCONTINUABLE,
        number_parameters: CXX_PARAMETERS,
        exception_information: params,
        ..Default::default()
    }
}

/// The size of the object the first catchable type describes.
fn object_size(r: &ExceptionRecord, object: Object) -> usize {
    first_type(r, object).size as usize
}

/// Copy the thrown object at `src` to `dst` as its first catchable type
/// says (`_CopyExceptionObject`): its bytes for a simple type or one
/// without a copy constructor, else the copy constructor (with 1 for a
/// type with a virtual base).
fn copy_object(r: &ExceptionRecord, dst: Object, src: Object) {
    let ct = first_type(r, src);
    #[cfg(not(target_arch = "x86"))]
    let from = adjust(&Guest, src.addr(), ct.pmd).unwrap_or_else(bad);
    #[cfg(target_arch = "x86")]
    let from = wide(adjust(&Guest, src.arg(), ct.pmd).unwrap_or_else(bad));
    let (from, this) = (Object::new(from), Obj::at(dst));
    if ct.properties & property::SIMPLE != 0 || ct.copy == 0 {
        copy::<u8>(dst.cast(), from.cast(), ct.size as usize);
    } else if ct.properties & property::VIRTUAL_BASE != 0 {
        Method::<c_void, (Object, i32), Object>::new(ct.copy).call(this, (from, 1));
    } else {
        Method::<c_void, (Object,), Object>::new(ct.copy).call(this, (from,));
    }
}

/// Build the immortal `bad_alloc` block (process attach).
pub fn attach() {
    let bad_alloc = *BAD_ALLOC.obj();
    let object = field!(bad_alloc, BadAlloc.object);
    let text = except::bad_allocation_text().arg();
    field!(object, Exception.data).write(StdExceptionData { what: text, do_free: 0, _pad0: [0; _] });
    field!(object, Exception.vfptr).write(ptr::vt_bad_alloc());
    bad_alloc_block().record().write(cxx_record(object.cast(), ptr::ti_bad_alloc()));
}

/// The immortal `bad_alloc` block.
fn bad_alloc_block() -> Obj<ExceptionBlock> {
    Obj::at(field!(*BAD_ALLOC.obj(), BadAlloc.block))
}

/// A new block holding a copy of record `r` and, for a C++ record, of its
/// object at `object`; the immortal `bad_alloc` one if there is no memory.
fn capture(mut r: ExceptionRecord, object: Object) -> Obj<ExceptionBlock> {
    let cxx = is_cxx(&r);
    let size = if cxx { object_size(&r, object) } else { 0 };
    let Some(bytes) = alloc::block::<u8>(size_of::<ExceptionBlock>() + size) else { return bad_alloc_block() };
    let block = Obj::<ExceptionBlock>::at(bytes.cast());
    guest_common::ptr::fill(block.addr(), size_of::<ExceptionBlock>() as u64, 0);
    field!(*block, ExceptionBlock.count).write(1);
    if cxx {
        copy_object(&r, block.object(), object);
        r.exception_information[1] = block.object().arg();
    }
    r.exception_record = 0;
    block.record().write(r);
    block
}

/// `void __ExceptionPtrCreate(void *)`: a null `exception_ptr`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?__ExceptionPtrCreate@@YAXPEAX@Z"))]
pub extern "C" fn create(p: Obj<ExceptionPtr>) {
    p.write(ExceptionPtr { ptr: GuestPtr::null(), rep: GuestPtr::null() });
}

/// `void __ExceptionPtrDestroy(void *)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?__ExceptionPtrDestroy@@YAXPEAX@Z"))]
pub extern "C" fn destroy(p: Obj<ExceptionPtr>) {
    p.block().release();
}

/// `void __ExceptionPtrCopy(void *, const void *)`: copy construction.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?__ExceptionPtrCopy@@YAXPEAXPEBX@Z"))]
pub extern "C" fn copy_ptr(dst: Obj<ExceptionPtr>, src: Obj<ExceptionPtr>) {
    let v = src.read();
    Obj::at(v.rep).add_ref();
    dst.write(v);
}

/// `void __ExceptionPtrAssign(void *, const void *)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?__ExceptionPtrAssign@@YAXPEAXPEBX@Z"))]
pub extern "C" fn assign(dst: Obj<ExceptionPtr>, src: Obj<ExceptionPtr>) {
    let v = src.read();
    Obj::at(v.rep).add_ref();
    dst.block().release();
    dst.write(v);
}

/// `bool __ExceptionPtrToBool(const void *)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?__ExceptionPtrToBool@@YA_NPEBX@Z"))]
pub extern "C" fn to_bool(p: Obj<ExceptionPtr>) -> bool {
    !field!(*p, ExceptionPtr.ptr).read().is_null()
}

/// `void __ExceptionPtrCurrentException(void *)`: the exception being
/// handled on this thread, copied; `p` is left as it is when there is
/// none.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?__ExceptionPtrCurrentException@@YAXPEAX@Z"))]
pub extern "C" fn current_exception(p: Obj<ExceptionPtr>) {
    let rec = imports::__current_exception().read();
    if rec.is_null() {
        return;
    }
    let r = rec.read();
    let object = if is_cxx(&r) { object_of(&r) } else { GuestPtr::null() };
    let block = capture(r, object);
    p.replace(block);
}

/// `void __ExceptionPtrCopyException(void *, const void *object, const
/// void *throw_info)` (`make_exception_ptr`): the record a `throw` of
/// `object` would raise, with a copy of the object.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?__ExceptionPtrCopyException@@YAXPEAXPEBX1@Z"))]
pub extern "C" fn copy_exception(p: Obj<ExceptionPtr>, object: Object, info: GuestPtr<ThrowInfo>) {
    let block = capture(cxx_record(object, info), object);
    p.replace(block);
}

/// The most bytes of a rethrown object copied into the rethrowing frame;
/// a larger one goes to the heap and is not freed once handled.
const LOCAL: usize = 1024;

/// Raise `p`'s exception again, its C++ object copied into this frame
/// (the handler destroys it), after dropping `p`'s reference when `own`.
fn rethrow(p: Obj<ExceptionPtr>, own: bool) -> ! {
    let v = p.read();
    if v.ptr.is_null() {
        if own {
            p.block().release();
        }
        except::bad_exception();
    }
    let mut r = v.ptr.read();
    let mut local = [0u128; LOCAL / 16];
    if is_cxx(&r) {
        let src = object_of(&r);
        let size = object_size(&r, src);
        let dst = if size <= LOCAL {
            GuestPtr::of(&mut local).cast()
        } else {
            alloc::block::<u8>(size).unwrap_or_else(|| except::bad_alloc()).cast()
        };
        copy_object(&r, dst, src);
        r.exception_information[1] = dst.arg();
    }
    if own {
        p.block().release();
    }
    r.exception_record = 0;
    imports::RtlRaiseException(GuestPtr::of(&mut r));
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `[[noreturn]] void __ExceptionPtrRethrow(const void *)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?__ExceptionPtrRethrow@@YAXPEBX@Z"))]
pub extern "C" fn rethrow_export(p: Obj<ExceptionPtr>) -> ! {
    rethrow(p, false)
}

/// `[[noreturn]] void _Rethrow_future_exception(exception_ptr)`: the
/// argument is passed by address to a copy this function owns (the
/// Microsoft x64 ABI's by-value class argument; on x86, the argument itself), so its reference is
/// dropped before the raise.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Rethrow_future_exception@std@@YAXVexception_ptr@1@@Z"))]
pub extern "C" fn rethrow_future_exception(p: Obj<ExceptionPtr>) -> ! {
    rethrow(p, true)
}
