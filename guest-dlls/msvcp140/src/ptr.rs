//! msvcp140's tables in `global_asm!` (D169): the virtual function tables
//! and virtual base tables of the objects we create, and the ThrowInfo
//! graphs of the exceptions we throw through vcruntime140's
//! `_CxxThrowException` (D165: RVAs relative to this image; on x86 the
//! tables hold addresses, D1150). Layouts are in `docs/abi.md`; the
//! functions the tables name are in the other modules, and on x86 their
//! `__thiscall` entries in `crate::x86` (D1175).
//!
//! A vftable is preceded by a zero pointer where Microsoft's compiler
//! puts the RTTI complete object locator (D169: none yet).

#[cfg(all(windows, target_arch = "x86"))]
use crate::x86::{except, ios, istream, locale, ostream, streambuf, timeput, wcodecvt, wstream};
#[cfg(all(windows, not(target_arch = "x86")))]
use crate::{except, ios, istream, locale, ostream, streambuf, timeput, wcodecvt, wstream};

#[cfg(windows)]
use core::mem::offset_of;

use core::marker::PhantomData;

use crt::abi::ThrowInfo;
#[cfg(target_arch = "x86")]
use guest_common::ptr::Arg32;
pub use guest_common::ptr::GuestPtr;
use guest_common::ptr::{GuestFn, Pod, Signature};
use nt_types::{Ptr, wide};

use crate::layout::{
    CategoryVtbl, Codecvt, CodecvtVtbl, CodecvtW, ConditionVariable, CtypeVtbl, ErrorCode, ExceptionPtr, ExceptionVtbl,
    FacetVtbl, Flag, Fpos, IosVtbl, Obj, OstreambufIter, SrwLock, StreambufVtbl, TimePutVtbl, VbTable,
};
#[cfg(windows)]
use crate::layout::{Exception, Iostream, Istream, Ostream, RegexError, SystemError};

// SAFETY: a `#[repr(transparent)]` `GuestPtr`.
unsafe impl<T> Pod for Obj<T> {}

// SAFETY: a `#[repr(transparent)]` `u8`.
unsafe impl Pod for Flag {}

// SAFETY: a `#[repr(transparent)]` `Ptr`.
unsafe impl Pod for SrwLock {}

// SAFETY: a `#[repr(transparent)]` `Ptr`.
unsafe impl Pod for ConditionVariable {}

// SAFETY: `#[repr(C)]`: an `i32`, a hole of bytes (x64) and a pointer, with
// no padding (layout.rs asserts it); every bit pattern of each field is a
// value.
unsafe impl Pod for ErrorCode {}

// SAFETY: `#[repr(C)]`: two pointers with no padding (layout.rs asserts it);
// every bit pattern of each field is a value.
unsafe impl Pod for ExceptionPtr {}

#[cfg(target_arch = "x86")]
impl<T> Arg32 for Obj<T> {}

// The words of the tables: a pointer in a vftable or a TypeDescriptor, and
// an address in an exception record, which is an RVA on x64.
#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(".macro mw_ptr v:vararg", ".quad \\v", ".endm", ".macro mw_img v:vararg", ".rva \\v", ".endm");
#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(".macro mw_ptr v:vararg", ".long \\v", ".endm", ".macro mw_img v:vararg", ".long \\v", ".endm");

#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .section .rdata,"dr"
    .p2align 3

    // basic_streambuf<char> (`streambuf`): the 15 slots of docs/abi.md.
    mw_ptr 0
    .globl minwine_msvcp_vt_streambuf
minwine_msvcp_vt_streambuf:
    mw_ptr {sb_del}, {sb_nop}, {sb_nop}, {sb_eof1}, {sb_eof1}, {sb_showmanyc}, {sb_eof0}, {sb_uflow}
    mw_ptr {sb_xsgetn}, {sb_xsputn}, {sb_seekoff}, {sb_seekpos}, {sb_setbuf}, {sb_sync}, {sb_imbue}

    // The standard streams' basic_filebuf<char>.
    mw_ptr 0
    .globl minwine_msvcp_vt_filebuf
minwine_msvcp_vt_filebuf:
    mw_ptr {fb_del}, {fb_lock}, {fb_unlock}, {fb_overflow}, {fb_pbackfail}, {sb_showmanyc}, {fb_underflow}, {fb_uflow}
    mw_ptr {fb_xsgetn}, {fb_xsputn}, {fb_seekoff}, {fb_seekpos}, {fb_setbuf}, {fb_sync}, {fb_imbue}

    // basic_ios<char> and the streams, as seen from their ios_base.
    mw_ptr 0
    .globl minwine_msvcp_vt_ios
minwine_msvcp_vt_ios:
    mw_ptr {ios_del}
    mw_ptr 0
    .globl minwine_msvcp_vt_ostream
minwine_msvcp_vt_ostream:
    mw_ptr {os_del}
    mw_ptr 0
    .globl minwine_msvcp_vt_istream
minwine_msvcp_vt_istream:
    mw_ptr {is_del}
    mw_ptr 0
    .globl minwine_msvcp_vt_iostream
minwine_msvcp_vt_iostream:
    mw_ptr {ios2_del}

    // Virtual base tables: (offset of the vbptr in its class, 0), then the
    // offset of basic_ios from the vbptr.
    .p2align 2
    .globl minwine_msvcp_vb_ostream
minwine_msvcp_vb_ostream:
    .long 0, {vb_os}
    .globl minwine_msvcp_vb_istream
minwine_msvcp_vb_istream:
    .long 0, {vb_is}
    .globl minwine_msvcp_vb_iostream_is
minwine_msvcp_vb_iostream_is:
    .long 0, {vb_ios_is}
    .globl minwine_msvcp_vb_iostream_os
minwine_msvcp_vb_iostream_os:
    .long 0, {vb_ios_os}

    // locale::_Locimp and codecvt<char, char, _Mbstatet>.
    .p2align 3
    mw_ptr 0
    .globl minwine_msvcp_vt_locimp
minwine_msvcp_vt_locimp:
    mw_ptr {locimp_del}, {facet_incref}, {facet_decref}
    mw_ptr 0
    .globl minwine_msvcp_vt_codecvt
minwine_msvcp_vt_codecvt:
    mw_ptr {cvt_del}, {facet_incref}, {facet_decref}, {cvt_true}, {cvt_one}, {cvt_one}
    mw_ptr {cvt_in}, {cvt_out}, {cvt_unshift}, {cvt_length}

    // D881: locale::facet, ctype<char> (the do_* overloads in Microsoft's
    // reversed order, layout.rs's CtypeSlot) and time_put<char>.
    mw_ptr 0
    .globl minwine_msvcp_vt_facet
minwine_msvcp_vt_facet:
    mw_ptr {facet_del}, {facet_incref}, {facet_decref}
    mw_ptr 0
    .globl minwine_msvcp_vt_ctype
minwine_msvcp_vt_ctype:
    mw_ptr {facet_del}, {facet_incref}, {facet_decref}, {ct_tolower_range}, {ct_tolower}
    mw_ptr {ct_toupper_range}, {ct_toupper}, {ct_widen_range}, {ct_widen}, {ct_narrow_range}, {ct_narrow}
    mw_ptr 0
    .globl minwine_msvcp_vt_time_put
minwine_msvcp_vt_time_put:
    mw_ptr {facet_del}, {facet_incref}, {facet_decref}, {tp_do_put}

    // The exceptions: (deleting destructor, what).
    mw_ptr 0
    .globl minwine_msvcp_vt_exception
minwine_msvcp_vt_exception:
    mw_ptr {exc_del}, {exc_what}
    mw_ptr 0
    .globl minwine_msvcp_vt_bad_alloc
minwine_msvcp_vt_bad_alloc:
    mw_ptr {exc_del}, {exc_what}
    mw_ptr 0
    .globl minwine_msvcp_vt_logic_error
minwine_msvcp_vt_logic_error:
    mw_ptr {exc_del}, {exc_what}
    mw_ptr 0
    .globl minwine_msvcp_vt_length_error
minwine_msvcp_vt_length_error:
    mw_ptr {exc_del}, {exc_what}
    mw_ptr 0
    .globl minwine_msvcp_vt_out_of_range
minwine_msvcp_vt_out_of_range:
    mw_ptr {exc_del}, {exc_what}
    mw_ptr 0
    .globl minwine_msvcp_vt_invalid_argument
minwine_msvcp_vt_invalid_argument:
    mw_ptr {exc_del}, {exc_what}
    mw_ptr 0
    .globl minwine_msvcp_vt_bad_function_call
minwine_msvcp_vt_bad_function_call:
    mw_ptr {exc_del}, {bfc_what}
    mw_ptr 0
    .globl minwine_msvcp_vt_runtime_error
minwine_msvcp_vt_runtime_error:
    mw_ptr {exc_del}, {exc_what}
    mw_ptr 0
    .globl minwine_msvcp_vt__system_error
minwine_msvcp_vt__system_error:
    mw_ptr {exc_del}, {exc_what}
    mw_ptr 0
    .globl minwine_msvcp_vt_system_error
minwine_msvcp_vt_system_error:
    mw_ptr {exc_del}, {exc_what}
    mw_ptr 0
    .globl minwine_msvcp_vt_failure
minwine_msvcp_vt_failure:
    mw_ptr {exc_del}, {exc_what}

    // error_category: destructor, name, message, default_error_condition,
    // then the two `equivalent` overloads in Microsoft's (reversed) order.
    mw_ptr 0
    .globl minwine_msvcp_vt_generic_category
minwine_msvcp_vt_generic_category:
    mw_ptr {cat_del}, {generic_name}, {generic_message}, {cat_condition}, {cat_equiv_code}, {cat_equiv_cond}
    mw_ptr 0
    .globl minwine_msvcp_vt_iostream_category
minwine_msvcp_vt_iostream_category:
    mw_ptr {cat_del}, {iostream_name}, {iostream_message}, {cat_condition}, {cat_equiv_code}, {cat_equiv_cond}

    // D906: the wide streams (basic_streambuf, basic_ios and basic_ostream
    // of wchar_t, the same slots as char's), ios_base, _Facet_base (its
    // _Incref and _Decref pure) and codecvt<wchar_t, char, _Mbstatet>.
    .p2align 3
    mw_ptr 0
    .globl minwine_msvcp_vt_wstreambuf
minwine_msvcp_vt_wstreambuf:
    mw_ptr {wsb_del}, {w_lock}, {w_unlock}, {wsb_weof1}, {wsb_weof1}, {w_showmanyc}, {wsb_weof0}, {w_uflow}
    mw_ptr {w_xsgetn}, {w_xsputn}, {sb_seekoff}, {sb_seekpos}, {w_setbuf}, {w_sync}, {w_imbue}
    mw_ptr 0
    .globl minwine_msvcp_vt_wios
minwine_msvcp_vt_wios:
    mw_ptr {wios_del}
    mw_ptr 0
    .globl minwine_msvcp_vt_wostream
minwine_msvcp_vt_wostream:
    mw_ptr {wos_del}
    mw_ptr 0
    .globl minwine_msvcp_vt_ios_base
minwine_msvcp_vt_ios_base:
    mw_ptr {ios_base_del}
    mw_ptr 0
    .globl minwine_msvcp_vt_facet_base
minwine_msvcp_vt_facet_base:
    mw_ptr {facet_del}, {pure_virtual}, {pure_virtual}
    mw_ptr 0
    .globl minwine_msvcp_vt_codecvt_w
minwine_msvcp_vt_codecvt_w:
    mw_ptr {cvt_del}, {facet_incref}, {facet_decref}, {wc_noconv}, {wc_max_length}, {wc_encoding}
    mw_ptr {wc_in}, {wc_out}, {wc_unshift}, {wc_length}
    mw_ptr 0
    .globl minwine_msvcp_vt_bad_exception
minwine_msvcp_vt_bad_exception:
    mw_ptr {exc_del}, {exc_what}
    mw_ptr 0
    .globl minwine_msvcp_vt_future_error
minwine_msvcp_vt_future_error:
    mw_ptr {exc_del}, {exc_what}
    mw_ptr 0
    .globl minwine_msvcp_vt_regex_error
minwine_msvcp_vt_regex_error:
    mw_ptr {exc_del}, {exc_what}
    mw_ptr 0
    .globl minwine_msvcp_vt_system_category
minwine_msvcp_vt_system_category:
    mw_ptr {cat_del}, {system_name}, {system_message}, {system_condition}, {cat_equiv_code}, {cat_equiv_cond}

    // D911: overflow_error.
    mw_ptr 0
    .globl minwine_msvcp_vt_overflow_error
minwine_msvcp_vt_overflow_error:
    mw_ptr {exc_del}, {exc_what}

    // The type_info vftable our TypeDescriptors name: never called.
    mw_ptr 0
minwine_msvcp_vt_type_info:
    mw_ptr {type_info_del}

    // ThrowInfo (attributes, pmfnUnwind, pForwardCompat, pCatchableTypeArray).
    .p2align 2
    .globl minwine_msvcp_ti_bad_alloc
minwine_msvcp_ti_bad_alloc:
    .long 0
    mw_img {exc_dtor}
    .long 0
    mw_img minwine_msvcp_cta_bad_alloc
    .globl minwine_msvcp_ti_length_error
minwine_msvcp_ti_length_error:
    .long 0
    mw_img {exc_dtor}
    .long 0
    mw_img minwine_msvcp_cta_length_error
    .globl minwine_msvcp_ti_out_of_range
minwine_msvcp_ti_out_of_range:
    .long 0
    mw_img {exc_dtor}
    .long 0
    mw_img minwine_msvcp_cta_out_of_range
    .globl minwine_msvcp_ti_bad_function_call
minwine_msvcp_ti_bad_function_call:
    .long 0
    mw_img {exc_dtor}
    .long 0
    mw_img minwine_msvcp_cta_bad_function_call
    .globl minwine_msvcp_ti_system_error
minwine_msvcp_ti_system_error:
    .long 0
    mw_img {exc_dtor}
    .long 0
    mw_img minwine_msvcp_cta_system_error
    .globl minwine_msvcp_ti_failure
minwine_msvcp_ti_failure:
    .long 0
    mw_img {exc_dtor}
    .long 0
    mw_img minwine_msvcp_cta_failure
    .globl minwine_msvcp_ti_invalid_argument
minwine_msvcp_ti_invalid_argument:
    .long 0
    mw_img {exc_dtor}
    .long 0
    mw_img minwine_msvcp_cta_invalid_argument
    .globl minwine_msvcp_ti_runtime_error
minwine_msvcp_ti_runtime_error:
    .long 0
    mw_img {exc_dtor}
    .long 0
    mw_img minwine_msvcp_cta_runtime_error
    .globl minwine_msvcp_ti_bad_exception
minwine_msvcp_ti_bad_exception:
    .long 0
    mw_img {exc_dtor}
    .long 0
    mw_img minwine_msvcp_cta_bad_exception
    .globl minwine_msvcp_ti_future_error
minwine_msvcp_ti_future_error:
    .long 0
    mw_img {exc_dtor}
    .long 0
    mw_img minwine_msvcp_cta_future_error
    .globl minwine_msvcp_ti_regex_error
minwine_msvcp_ti_regex_error:
    .long 0
    mw_img {exc_dtor}
    .long 0
    mw_img minwine_msvcp_cta_regex_error
    .globl minwine_msvcp_ti_overflow_error
minwine_msvcp_ti_overflow_error:
    .long 0
    mw_img {exc_dtor}
    .long 0
    mw_img minwine_msvcp_cta_overflow_error

    // CatchableTypeArrays, most derived first.
minwine_msvcp_cta_bad_alloc:
    .long 2
    mw_img minwine_msvcp_ct_bad_alloc, minwine_msvcp_ct_exception
minwine_msvcp_cta_length_error:
    .long 3
    mw_img minwine_msvcp_ct_length_error, minwine_msvcp_ct_logic_error, minwine_msvcp_ct_exception
minwine_msvcp_cta_out_of_range:
    .long 3
    mw_img minwine_msvcp_ct_out_of_range, minwine_msvcp_ct_logic_error, minwine_msvcp_ct_exception
minwine_msvcp_cta_bad_function_call:
    .long 2
    mw_img minwine_msvcp_ct_bad_function_call, minwine_msvcp_ct_exception
minwine_msvcp_cta_system_error:
    .long 4
    mw_img minwine_msvcp_ct_system_error, minwine_msvcp_ct__system_error, minwine_msvcp_ct_runtime_error
    mw_img minwine_msvcp_ct_exception
minwine_msvcp_cta_failure:
    .long 5
    mw_img minwine_msvcp_ct_failure, minwine_msvcp_ct_system_error, minwine_msvcp_ct__system_error
    mw_img minwine_msvcp_ct_runtime_error, minwine_msvcp_ct_exception
minwine_msvcp_cta_invalid_argument:
    .long 3
    mw_img minwine_msvcp_ct_invalid_argument, minwine_msvcp_ct_logic_error, minwine_msvcp_ct_exception
minwine_msvcp_cta_runtime_error:
    .long 2
    mw_img minwine_msvcp_ct_runtime_error, minwine_msvcp_ct_exception
minwine_msvcp_cta_bad_exception:
    .long 2
    mw_img minwine_msvcp_ct_bad_exception, minwine_msvcp_ct_exception
minwine_msvcp_cta_future_error:
    .long 3
    mw_img minwine_msvcp_ct_future_error, minwine_msvcp_ct_logic_error, minwine_msvcp_ct_exception
minwine_msvcp_cta_regex_error:
    .long 3
    mw_img minwine_msvcp_ct_regex_error, minwine_msvcp_ct_runtime_error, minwine_msvcp_ct_exception
minwine_msvcp_cta_overflow_error:
    .long 3
    mw_img minwine_msvcp_ct_overflow_error, minwine_msvcp_ct_runtime_error, minwine_msvcp_ct_exception

    // CatchableType (properties, pType, PMD (mdisp, pdisp, vdisp),
    // sizeOrOffset, copyFunction); bad_alloc is marked 0x10, as MSVC does.
minwine_msvcp_ct_exception:
    .long 0
    mw_img minwine_msvcp_td_exception
    .long 0, -1, 0, {sz_exception}
    mw_img {copy_exception}
minwine_msvcp_ct_bad_alloc:
    .long 0x10
    mw_img minwine_msvcp_td_bad_alloc
    .long 0, -1, 0, {sz_exception}
    mw_img {copy_bad_alloc}
minwine_msvcp_ct_logic_error:
    .long 0
    mw_img minwine_msvcp_td_logic_error
    .long 0, -1, 0, {sz_exception}
    mw_img {copy_logic_error}
minwine_msvcp_ct_length_error:
    .long 0
    mw_img minwine_msvcp_td_length_error
    .long 0, -1, 0, {sz_exception}
    mw_img {copy_length_error}
minwine_msvcp_ct_out_of_range:
    .long 0
    mw_img minwine_msvcp_td_out_of_range
    .long 0, -1, 0, {sz_exception}
    mw_img {copy_out_of_range}
minwine_msvcp_ct_invalid_argument:
    .long 0
    mw_img minwine_msvcp_td_invalid_argument
    .long 0, -1, 0, {sz_exception}
    mw_img {copy_invalid_argument}
minwine_msvcp_ct_bad_function_call:
    .long 0
    mw_img minwine_msvcp_td_bad_function_call
    .long 0, -1, 0, {sz_exception}
    mw_img {copy_bad_function_call}
minwine_msvcp_ct_runtime_error:
    .long 0
    mw_img minwine_msvcp_td_runtime_error
    .long 0, -1, 0, {sz_exception}
    mw_img {copy_runtime_error}
minwine_msvcp_ct__system_error:
    .long 0
    mw_img minwine_msvcp_td__system_error
    .long 0, -1, 0, {sz_system}
    mw_img {copy_system_error_base}
minwine_msvcp_ct_system_error:
    .long 0
    mw_img minwine_msvcp_td_system_error
    .long 0, -1, 0, {sz_system}
    mw_img {copy_system_error}
minwine_msvcp_ct_failure:
    .long 0
    mw_img minwine_msvcp_td_failure
    .long 0, -1, 0, {sz_system}
    mw_img {copy_failure}
minwine_msvcp_ct_bad_exception:
    .long 0
    mw_img minwine_msvcp_td_bad_exception
    .long 0, -1, 0, {sz_exception}
    mw_img {copy_bad_exception}
minwine_msvcp_ct_future_error:
    .long 0
    mw_img minwine_msvcp_td_future_error
    .long 0, -1, 0, {sz_system}
    mw_img {copy_future_error}
minwine_msvcp_ct_regex_error:
    .long 0
    mw_img minwine_msvcp_td_regex_error
    .long 0, -1, 0, {sz_regex}
    mw_img {copy_regex_error}
minwine_msvcp_ct_overflow_error:
    .long 0
    mw_img minwine_msvcp_td_overflow_error
    .long 0, -1, 0, {sz_exception}
    mw_img {copy_overflow_error}

    // TypeDescriptors (pVFTable, spare, name).
    .data
    .p2align 3
minwine_msvcp_td_exception:
    mw_ptr minwine_msvcp_vt_type_info, 0
    .asciz ".?AVexception@std@@"
    .p2align 3
minwine_msvcp_td_bad_alloc:
    mw_ptr minwine_msvcp_vt_type_info, 0
    .asciz ".?AVbad_alloc@std@@"
    .p2align 3
minwine_msvcp_td_logic_error:
    mw_ptr minwine_msvcp_vt_type_info, 0
    .asciz ".?AVlogic_error@std@@"
    .p2align 3
minwine_msvcp_td_length_error:
    mw_ptr minwine_msvcp_vt_type_info, 0
    .asciz ".?AVlength_error@std@@"
    .p2align 3
minwine_msvcp_td_out_of_range:
    mw_ptr minwine_msvcp_vt_type_info, 0
    .asciz ".?AVout_of_range@std@@"
    .p2align 3
minwine_msvcp_td_invalid_argument:
    mw_ptr minwine_msvcp_vt_type_info, 0
    .asciz ".?AVinvalid_argument@std@@"
    .p2align 3
minwine_msvcp_td_bad_function_call:
    mw_ptr minwine_msvcp_vt_type_info, 0
    .asciz ".?AVbad_function_call@std@@"
    .p2align 3
minwine_msvcp_td_runtime_error:
    mw_ptr minwine_msvcp_vt_type_info, 0
    .asciz ".?AVruntime_error@std@@"
    .p2align 3
minwine_msvcp_td__system_error:
    mw_ptr minwine_msvcp_vt_type_info, 0
    .asciz ".?AV_System_error@std@@"
    .p2align 3
minwine_msvcp_td_system_error:
    mw_ptr minwine_msvcp_vt_type_info, 0
    .asciz ".?AVsystem_error@std@@"
    .p2align 3
minwine_msvcp_td_failure:
    mw_ptr minwine_msvcp_vt_type_info, 0
    .asciz ".?AVfailure@ios_base@std@@"
    .p2align 3
minwine_msvcp_td_bad_exception:
    mw_ptr minwine_msvcp_vt_type_info, 0
    .asciz ".?AVbad_exception@std@@"
    .p2align 3
minwine_msvcp_td_future_error:
    mw_ptr minwine_msvcp_vt_type_info, 0
    .asciz ".?AVfuture_error@std@@"
    .p2align 3
minwine_msvcp_td_regex_error:
    mw_ptr minwine_msvcp_vt_type_info, 0
    .asciz ".?AVregex_error@std@@"
    .p2align 3
minwine_msvcp_td_overflow_error:
    mw_ptr minwine_msvcp_vt_type_info, 0
    .asciz ".?AVoverflow_error@std@@"
    .text

    // D906: the vftables programs name as data (`??_7...6B@`), exported
    // under their decorated names as aliases of the tables above.
    .section .drectve,"yni"
    .ascii " -export:??_7?$basic_ios@DU?$char_traits@D@std@@@std@@6B@=minwine_msvcp_vt_ios,DATA"
    .ascii " -export:??_7?$basic_iostream@DU?$char_traits@D@std@@@std@@6B@=minwine_msvcp_vt_iostream,DATA"
    .ascii " -export:??_7?$basic_istream@DU?$char_traits@D@std@@@std@@6B@=minwine_msvcp_vt_istream,DATA"
    .ascii " -export:??_7?$basic_ostream@DU?$char_traits@D@std@@@std@@6B@=minwine_msvcp_vt_ostream,DATA"
    .ascii " -export:??_7?$basic_streambuf@DU?$char_traits@D@std@@@std@@6B@=minwine_msvcp_vt_streambuf,DATA"
    .ascii " -export:??_7?$ctype@D@std@@6B@=minwine_msvcp_vt_ctype,DATA"
    .ascii " -export:??_7_Facet_base@std@@6B@=minwine_msvcp_vt_facet_base,DATA"
    .ascii " -export:??_7ios_base@std@@6B@=minwine_msvcp_vt_ios_base,DATA"
    .text
"#,
    vb_os = const offset_of!(Ostream<u8>, ios),
    vb_is = const offset_of!(Istream<u8>, ios),
    vb_ios_is = const offset_of!(Iostream<u8>, ios),
    vb_ios_os = const offset_of!(Iostream<u8>, ios) - offset_of!(Iostream<u8>, os),
    sz_exception = const size_of::<Exception>(),
    sz_system = const size_of::<SystemError>(),
    sz_regex = const size_of::<RegexError>(),
    sb_del = sym streambuf::sb_del,
    sb_nop = sym streambuf::_Lock,
    sb_eof1 = sym streambuf::sb_eof1,
    sb_showmanyc = sym streambuf::showmanyc,
    sb_eof0 = sym streambuf::sb_eof0,
    sb_uflow = sym streambuf::uflow,
    sb_xsgetn = sym streambuf::xsgetn,
    sb_xsputn = sym streambuf::xsputn,
    sb_seekoff = sym streambuf::sb_seekoff,
    sb_seekpos = sym streambuf::sb_seekpos,
    sb_setbuf = sym streambuf::setbuf,
    sb_sync = sym streambuf::sync,
    sb_imbue = sym streambuf::imbue,
    fb_del = sym streambuf::fb_del,
    fb_lock = sym streambuf::fb_lock,
    fb_unlock = sym streambuf::fb_unlock,
    fb_overflow = sym streambuf::fb_overflow,
    fb_pbackfail = sym streambuf::fb_pbackfail,
    fb_underflow = sym streambuf::fb_underflow,
    fb_uflow = sym streambuf::fb_uflow,
    fb_xsgetn = sym streambuf::fb_xsgetn,
    fb_xsputn = sym streambuf::fb_xsputn,
    fb_seekoff = sym streambuf::fb_seekoff,
    fb_seekpos = sym streambuf::fb_seekpos,
    fb_setbuf = sym streambuf::fb_setbuf,
    fb_sync = sym streambuf::fb_sync,
    fb_imbue = sym streambuf::fb_imbue,
    ios_del = sym ios::ios_del,
    os_del = sym ostream::os_del,
    is_del = sym istream::is_del,
    ios2_del = sym istream::ios2_del,
    locimp_del = sym locale::locimp_del,
    facet_incref = sym locale::facet_incref,
    facet_decref = sym locale::facet_decref,
    cvt_del = sym locale::cvt_del,
    cvt_true = sym locale::cvt_true,
    cvt_one = sym locale::cvt_one,
    cvt_in = sym locale::cvt_in,
    cvt_out = sym locale::cvt_out,
    cvt_unshift = sym locale::cvt_unshift,
    cvt_length = sym locale::cvt_length,
    facet_del = sym locale::facet_del,
    ct_tolower_range = sym locale::ct_tolower_range,
    ct_tolower = sym locale::ct_tolower,
    ct_toupper_range = sym locale::ct_toupper_range,
    ct_toupper = sym locale::ct_toupper,
    ct_widen_range = sym locale::ct_widen_range,
    ct_widen = sym locale::ct_widen,
    ct_narrow_range = sym locale::ct_narrow_range,
    ct_narrow = sym locale::ct_narrow,
    tp_do_put = sym timeput::tp_do_put,
    copy_invalid_argument = sym except::copy_invalid_argument,
    exc_del = sym except::exc_del,
    exc_what = sym except::exc_what,
    bfc_what = sym except::bfc_what,
    exc_dtor = sym except::exc_dtor,
    cat_del = sym except::cat_del,
    generic_name = sym except::generic_name,
    iostream_name = sym except::iostream_name,
    generic_message = sym except::generic_message,
    iostream_message = sym except::iostream_message,
    cat_condition = sym except::cat_condition,
    cat_equiv_code = sym except::cat_equiv_code,
    cat_equiv_cond = sym except::cat_equiv_cond,
    type_info_del = sym except::type_info_del,
    copy_exception = sym except::copy_exception,
    copy_bad_alloc = sym except::copy_bad_alloc,
    copy_logic_error = sym except::copy_logic_error,
    copy_length_error = sym except::copy_length_error,
    copy_out_of_range = sym except::copy_out_of_range,
    copy_bad_function_call = sym except::copy_bad_function_call,
    copy_runtime_error = sym except::copy_runtime_error,
    copy_system_error_base = sym except::copy_system_error_base,
    copy_system_error = sym except::copy_system_error,
    copy_failure = sym except::copy_failure,
    wsb_del = sym wstream::wsb_del,
    w_lock = sym wstream::w_lock,
    w_unlock = sym wstream::w_unlock,
    wsb_weof1 = sym wstream::wsb_weof1,
    wsb_weof0 = sym wstream::wsb_weof0,
    w_showmanyc = sym wstream::w_showmanyc,
    w_uflow = sym wstream::w_uflow,
    w_xsgetn = sym wstream::w_xsgetn,
    w_xsputn = sym wstream::w_xsputn,
    w_setbuf = sym wstream::w_setbuf,
    w_sync = sym wstream::w_sync,
    w_imbue = sym wstream::w_imbue,
    wios_del = sym wstream::wios_del,
    wos_del = sym wstream::wos_del,
    ios_base_del = sym ios::ios_base_del,
    pure_virtual = sym locale::pure_virtual,
    wc_noconv = sym wcodecvt::wc_noconv,
    wc_max_length = sym wcodecvt::wc_max_length,
    wc_encoding = sym wcodecvt::wc_encoding,
    wc_in = sym wcodecvt::wc_in,
    wc_out = sym wcodecvt::wc_out,
    wc_unshift = sym wcodecvt::wc_unshift,
    wc_length = sym wcodecvt::wc_length,
    system_name = sym except::system_name,
    system_message = sym except::system_message,
    system_condition = sym except::system_condition,
    copy_bad_exception = sym except::copy_bad_exception,
    copy_future_error = sym except::copy_future_error,
    copy_regex_error = sym except::copy_regex_error,
    copy_overflow_error = sym except::copy_overflow_error,
);

macro_rules! tables {
    ($($name:ident: $table:ty = $sym:ident;)*) => {
        // The names above as x86 writes a C object's.
        #[cfg(all(windows, target_arch = "x86"))]
        core::arch::global_asm!($(
            concat!(".globl _", stringify!($sym)),
            concat!(".set _", stringify!($sym), ", ", stringify!($sym)),
        )*);
        #[cfg(windows)]
        unsafe extern "C" {
            $( static $sym: u8; )*
        }
        $(
            /// The address of the table of the same name.
            pub fn $name() -> GuestPtr<$table> {
                #[cfg(windows)]
                {
                    GuestPtr::new(&raw const $sym as u64)
                }
                #[cfg(not(windows))]
                {
                    GuestPtr::null()
                }
            }
        )*
    };
}

// The two that only the exports above name.
#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    ".globl _minwine_msvcp_vt_facet_base",
    ".set _minwine_msvcp_vt_facet_base, minwine_msvcp_vt_facet_base",
    ".globl _minwine_msvcp_vt_ios_base",
    ".set _minwine_msvcp_vt_ios_base, minwine_msvcp_vt_ios_base",
);

tables! {
    vt_streambuf: StreambufVtbl<u8> = minwine_msvcp_vt_streambuf;
    vt_filebuf: StreambufVtbl<u8> = minwine_msvcp_vt_filebuf;
    vt_ios: IosVtbl = minwine_msvcp_vt_ios;
    vt_ostream: IosVtbl = minwine_msvcp_vt_ostream;
    vt_istream: IosVtbl = minwine_msvcp_vt_istream;
    vt_iostream: IosVtbl = minwine_msvcp_vt_iostream;
    vb_ostream: VbTable = minwine_msvcp_vb_ostream;
    vb_istream: VbTable = minwine_msvcp_vb_istream;
    vb_iostream_is: VbTable = minwine_msvcp_vb_iostream_is;
    vb_iostream_os: VbTable = minwine_msvcp_vb_iostream_os;
    vt_locimp: FacetVtbl = minwine_msvcp_vt_locimp;
    vt_codecvt: CodecvtVtbl<Codecvt> = minwine_msvcp_vt_codecvt;
    vt_facet: FacetVtbl = minwine_msvcp_vt_facet;
    vt_ctype: CtypeVtbl = minwine_msvcp_vt_ctype;
    vt_time_put: TimePutVtbl = minwine_msvcp_vt_time_put;
    vt_invalid_argument: ExceptionVtbl = minwine_msvcp_vt_invalid_argument;
    ti_invalid_argument: ThrowInfo = minwine_msvcp_ti_invalid_argument;
    ti_runtime_error: ThrowInfo = minwine_msvcp_ti_runtime_error;
    vt_exception: ExceptionVtbl = minwine_msvcp_vt_exception;
    vt_bad_alloc: ExceptionVtbl = minwine_msvcp_vt_bad_alloc;
    vt_logic_error: ExceptionVtbl = minwine_msvcp_vt_logic_error;
    vt_length_error: ExceptionVtbl = minwine_msvcp_vt_length_error;
    vt_out_of_range: ExceptionVtbl = minwine_msvcp_vt_out_of_range;
    vt_bad_function_call: ExceptionVtbl = minwine_msvcp_vt_bad_function_call;
    vt_runtime_error: ExceptionVtbl = minwine_msvcp_vt_runtime_error;
    vt_system_error_base: ExceptionVtbl = minwine_msvcp_vt__system_error;
    vt_system_error: ExceptionVtbl = minwine_msvcp_vt_system_error;
    vt_failure: ExceptionVtbl = minwine_msvcp_vt_failure;
    vt_generic_category: CategoryVtbl = minwine_msvcp_vt_generic_category;
    vt_iostream_category: CategoryVtbl = minwine_msvcp_vt_iostream_category;
    ti_bad_alloc: ThrowInfo = minwine_msvcp_ti_bad_alloc;
    ti_length_error: ThrowInfo = minwine_msvcp_ti_length_error;
    ti_out_of_range: ThrowInfo = minwine_msvcp_ti_out_of_range;
    ti_bad_function_call: ThrowInfo = minwine_msvcp_ti_bad_function_call;
    ti_system_error: ThrowInfo = minwine_msvcp_ti_system_error;
    ti_failure: ThrowInfo = minwine_msvcp_ti_failure;
    vt_wstreambuf: StreambufVtbl<u16> = minwine_msvcp_vt_wstreambuf;
    vt_wios: IosVtbl = minwine_msvcp_vt_wios;
    vt_wostream: IosVtbl = minwine_msvcp_vt_wostream;
    vt_codecvt_w: CodecvtVtbl<CodecvtW> = minwine_msvcp_vt_codecvt_w;
    vt_bad_exception: ExceptionVtbl = minwine_msvcp_vt_bad_exception;
    vt_future_error: ExceptionVtbl = minwine_msvcp_vt_future_error;
    vt_regex_error: ExceptionVtbl = minwine_msvcp_vt_regex_error;
    vt_system_category: CategoryVtbl = minwine_msvcp_vt_system_category;
    ti_bad_exception: ThrowInfo = minwine_msvcp_ti_bad_exception;
    ti_future_error: ThrowInfo = minwine_msvcp_ti_future_error;
    ti_regex_error: ThrowInfo = minwine_msvcp_ti_regex_error;
    vt_overflow_error: ExceptionVtbl = minwine_msvcp_vt_overflow_error;
    ti_overflow_error: ThrowInfo = minwine_msvcp_ti_overflow_error;
}

/// MXCSR, for the rounding of decimal conversions (D169).
pub fn mxcsr() -> u32 {
    let mut v = 0u32;
    // SAFETY: `stmxcsr` stores the 32-bit MXCSR into `v`, a local.
    unsafe { core::arch::asm!("stmxcsr [{}]", in(reg) &mut v, options(nostack, preserves_flags)) };
    v
}

// SAFETY: `#[repr(C)]`: two `i64`s and an `_Mbstatet`, 24 bytes with no
// padding (layout.rs asserts it); every bit pattern of each field is a value.
unsafe impl Pod for Fpos {}

// SAFETY: `#[repr(C)]`: a byte, bytes and a `Ptr`, with no padding (layout.rs
// asserts it); every bit pattern of each field is a value.
unsafe impl Pod for OstreambufIter {}

/// An argument of class `T` that a member of the program takes by value
/// (D1175): on x64 the address of a copy, on x86 the copy itself.
#[repr(transparent)]
pub struct ByValue<T>(#[cfg(not(target_arch = "x86"))] GuestPtr<T>, #[cfg(target_arch = "x86")] T);

impl<T: Pod> ByValue<T> {
    /// The object at `p` as that argument.
    pub fn of(p: GuestPtr<T>) -> ByValue<T> {
        #[cfg(not(target_arch = "x86"))]
        {
            ByValue(p)
        }
        #[cfg(target_arch = "x86")]
        {
            ByValue(p.read())
        }
    }
}

/// The address of a virtual function of class `T`, as a vftable holds it, or
/// of a member that an exception record names: it takes the object, then the
/// arguments `A`, and returns an `R` (D1349). `this` is the first argument on
/// x64 and in ECX on x86 (`__thiscall`).
#[repr(transparent)]
pub struct Method<T, A, R> {
    addr: Ptr,
    _type: PhantomData<fn(Obj<T>, A) -> R>,
}

// SAFETY: a `#[repr(transparent)]` `Ptr` (and a zero-sized marker).
unsafe impl<T, A, R> Pod for Method<T, A, R> {}

impl<T, A, R> Clone for Method<T, A, R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T, A, R> Copy for Method<T, A, R> {}

impl<T, A, R> Method<T, A, R> {
    /// The member at `addr`, which an exception record gives.
    pub const fn new(addr: u64) -> Method<T, A, R> {
        Method { addr: nt_types::narrow(addr), _type: PhantomData }
    }
}

macro_rules! method {
    ($($t:ident $v:ident),*) => {
        impl<T, R, $($t),*> Method<T, ($($t,)*), R> {
            /// Call it on `this`.
            pub fn call(self, this: Obj<T>, ($($v,)*): ($($t,)*)) -> R {
                #[cfg(not(target_arch = "x86"))]
                type Member<T, R, $($t),*> = extern "C" fn(Obj<T> $(, $t)*) -> R;
                #[cfg(target_arch = "x86")]
                type Member<T, R, $($t),*> = extern "thiscall" fn(Obj<T> $(, $t)*) -> R;
                // SAFETY: the object's vftable, or the exception record,
                // gives this function for this declaration; a bad address
                // faults in the guest, under the guest-pointer contract
                // (D14). A function pointer is an address, so the sizes
                // match.
                let f = unsafe { core::mem::transmute::<usize, Member<T, R, $($t),*>>(self.addr as usize) };
                f(this $(, $v)*)
            }
        }
    };
}

method!();
method!(A a);
method!(A a, B b);
method!(A a, B b, C c);
method!(A a, B b, C c, D d);
method!(A a, B b, C c, D d, E e, F f, G g);

/// The address of a free function of signature `F` as an object or an
/// argument holds it: pointer-sized, null for none (D1349).
#[repr(transparent)]
pub struct Function<F> {
    addr: Ptr,
    _type: PhantomData<F>,
}

// SAFETY: a `#[repr(transparent)]` `Ptr` (and a zero-sized marker).
unsafe impl<F: Copy> Pod for Function<F> {}

impl<F> Clone for Function<F> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<F> Copy for Function<F> {}

impl<F> Function<F> {
    pub const fn new(addr: u64) -> Function<F> {
        Function { addr: nt_types::narrow(addr), _type: PhantomData }
    }

    pub const fn addr(self) -> u64 {
        wide(self.addr)
    }
}

impl<F: Copy + core::fmt::Pointer> Function<F> {
    /// One of this DLL's own functions.
    pub fn of(f: F) -> Function<F> {
        const { assert!(size_of::<F>() == size_of::<usize>()) };
        // SAFETY: `F` is a pointer (`fmt::Pointer`) of an address's size, so
        // its value is an address.
        Function::new(unsafe { core::mem::transmute_copy::<F, usize>(&f) } as u64)
    }
}

impl<F: Signature> Function<F> {
    /// Call it; a bad address faults in the guest, as on Windows.
    pub fn call(self, args: F::Args) -> F::Output {
        GuestFn::<F>::new(self.addr()).call(args)
    }
}

impl<F> guest_common::entry32::FromSlot<u32> for Function<F> {
    #[inline(always)]
    fn from_slot(slot: u32) -> Function<F> {
        Function::new(u64::from(slot))
    }
}

impl<F> guest_common::entry32::IntoSlot<u32> for Function<F> {
    #[inline(always)]
    fn into_slot(self) -> u32 {
        self.addr() as u32
    }
}

/// `__fastfail(code)` (D911, `_ReportUnobservedException`): `int 0x29`
/// with the code in ECX, which ends the process.
pub fn fast_fail(code: u32) -> ! {
    #[cfg(windows)]
    // SAFETY: `int 0x29` with the code in ECX is the fast-fail request; it
    // does not return.
    unsafe {
        core::arch::asm!("int 0x29", in("ecx") code, options(noreturn, nomem, nostack))
    }
    #[cfg(not(windows))]
    {
        let _ = code;
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
    }
}

/// A NUL-terminated text of this DLL's own.
pub fn c_str(s: &'static core::ffi::CStr) -> GuestPtr<u8> {
    GuestPtr::new(s.as_ptr() as u64)
}

/// Storage for an object of class `T` that this DLL has for the process's
/// life and hands out by address. It is all zero until it is constructed.
#[repr(transparent)]
pub struct StaticObj<T>(core::cell::UnsafeCell<core::mem::MaybeUninit<T>>);

// SAFETY: no reference to the inside is ever formed: the object is reached
// only through the guest pointer that `obj` gives, whose accesses are the
// guest's own (D14, D688).
unsafe impl<T> Sync for StaticObj<T> {}

impl<T> StaticObj<T> {
    pub const fn new() -> StaticObj<T> {
        StaticObj(core::cell::UnsafeCell::new(core::mem::MaybeUninit::zeroed()))
    }

    pub fn obj(&'static self) -> Obj<T> {
        Obj::new(self.0.get() as u64)
    }
}

/// Copy `n` elements from `src` to `dst`, which do not overlap.
pub fn copy<T>(dst: GuestPtr<T>, src: GuestPtr<T>, n: usize) {
    guest_common::ptr::copy(dst.addr(), src.addr(), (n * size_of::<T>()) as u64);
}

/// `strlen(s)`.
pub fn strlen(s: GuestPtr<u8>) -> usize {
    guest_common::ptr::strlen(s.addr())
}
