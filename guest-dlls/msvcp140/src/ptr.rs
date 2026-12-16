//! msvcp140's tables in `global_asm!` (D169): the virtual function tables
//! and virtual base tables of the objects we create, and the ThrowInfo
//! graphs of the exceptions we throw through vcruntime140's
//! `_CxxThrowException` (D165: RVAs relative to this image). Layouts are
//! in `docs/abi.md`; the functions the tables name are in the other
//! modules.
//!
//! A vftable is preceded by a zero quadword where Microsoft's compiler
//! puts the RTTI complete object locator (D169: none yet).

#[cfg(windows)]
use crate::{except, ios, istream, locale, ostream, streambuf, timeput, wcodecvt, wstream};

use guest_common::ptr::Pod;

// SAFETY: `#[repr(C)]`: an `i32`, a `u32` and a `u64`, 16 bytes with no
// padding (layout.rs asserts it); every bit pattern of each field is a
// value.
unsafe impl Pod for crate::layout::ErrorCode {}

// SAFETY: `#[repr(C)]`: two `u64`s, 16 bytes with no padding (layout.rs
// asserts it); every bit pattern of each field is a value.
unsafe impl Pod for crate::layout::ExceptionPtr {}

#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .section .rdata,"dr"
    .p2align 3

    // basic_streambuf<char> (`streambuf`): the 15 slots of docs/abi.md.
    .quad 0
    .globl minwine_msvcp_vt_streambuf
minwine_msvcp_vt_streambuf:
    .quad {sb_del}, {sb_nop}, {sb_nop}, {sb_eof1}, {sb_eof1}, {sb_showmanyc}, {sb_eof0}, {sb_uflow}
    .quad {sb_xsgetn}, {sb_xsputn}, {sb_seekoff}, {sb_seekpos}, {sb_setbuf}, {sb_sync}, {sb_imbue}

    // The standard streams' basic_filebuf<char>.
    .quad 0
    .globl minwine_msvcp_vt_filebuf
minwine_msvcp_vt_filebuf:
    .quad {fb_del}, {fb_lock}, {fb_unlock}, {fb_overflow}, {fb_pbackfail}, {sb_showmanyc}, {fb_underflow}, {fb_uflow}
    .quad {fb_xsgetn}, {fb_xsputn}, {fb_seekoff}, {fb_seekpos}, {fb_setbuf}, {fb_sync}, {fb_imbue}

    // basic_ios<char> and the streams, as seen from their ios_base.
    .quad 0
    .globl minwine_msvcp_vt_ios
minwine_msvcp_vt_ios:
    .quad {ios_del}
    .quad 0
    .globl minwine_msvcp_vt_ostream
minwine_msvcp_vt_ostream:
    .quad {os_del}
    .quad 0
    .globl minwine_msvcp_vt_istream
minwine_msvcp_vt_istream:
    .quad {is_del}
    .quad 0
    .globl minwine_msvcp_vt_iostream
minwine_msvcp_vt_iostream:
    .quad {ios2_del}

    // Virtual base tables: (offset of the vbptr in its class, 0), then the
    // offset of basic_ios from the vbptr.
    .p2align 2
    .globl minwine_msvcp_vb_ostream
minwine_msvcp_vb_ostream:
    .long 0, 0x10
    .globl minwine_msvcp_vb_istream
minwine_msvcp_vb_istream:
    .long 0, 0x18
    .globl minwine_msvcp_vb_iostream_is
minwine_msvcp_vb_iostream_is:
    .long 0, 0x20
    .globl minwine_msvcp_vb_iostream_os
minwine_msvcp_vb_iostream_os:
    .long 0, 0x10

    // locale::_Locimp and codecvt<char, char, _Mbstatet>.
    .p2align 3
    .quad 0
    .globl minwine_msvcp_vt_locimp
minwine_msvcp_vt_locimp:
    .quad {locimp_del}, {facet_incref}, {facet_decref}
    .quad 0
    .globl minwine_msvcp_vt_codecvt
minwine_msvcp_vt_codecvt:
    .quad {cvt_del}, {facet_incref}, {facet_decref}, {cvt_true}, {cvt_one}, {cvt_one}
    .quad {cvt_in}, {cvt_out}, {cvt_unshift}, {cvt_length}

    // D881: locale::facet, ctype<char> (the do_* overloads in Microsoft's
    // reversed order, layout.rs's CtypeSlot) and time_put<char>.
    .quad 0
    .globl minwine_msvcp_vt_facet
minwine_msvcp_vt_facet:
    .quad {facet_del}, {facet_incref}, {facet_decref}
    .quad 0
    .globl minwine_msvcp_vt_ctype
minwine_msvcp_vt_ctype:
    .quad {facet_del}, {facet_incref}, {facet_decref}, {ct_tolower_range}, {ct_tolower}
    .quad {ct_toupper_range}, {ct_toupper}, {ct_widen_range}, {ct_widen}, {ct_narrow_range}, {ct_narrow}
    .quad 0
    .globl minwine_msvcp_vt_time_put
minwine_msvcp_vt_time_put:
    .quad {facet_del}, {facet_incref}, {facet_decref}, {tp_do_put}

    // The exceptions: (deleting destructor, what).
    .quad 0
    .globl minwine_msvcp_vt_exception
minwine_msvcp_vt_exception:
    .quad {exc_del}, {exc_what}
    .quad 0
    .globl minwine_msvcp_vt_bad_alloc
minwine_msvcp_vt_bad_alloc:
    .quad {exc_del}, {exc_what}
    .quad 0
    .globl minwine_msvcp_vt_logic_error
minwine_msvcp_vt_logic_error:
    .quad {exc_del}, {exc_what}
    .quad 0
    .globl minwine_msvcp_vt_length_error
minwine_msvcp_vt_length_error:
    .quad {exc_del}, {exc_what}
    .quad 0
    .globl minwine_msvcp_vt_out_of_range
minwine_msvcp_vt_out_of_range:
    .quad {exc_del}, {exc_what}
    .quad 0
    .globl minwine_msvcp_vt_invalid_argument
minwine_msvcp_vt_invalid_argument:
    .quad {exc_del}, {exc_what}
    .quad 0
    .globl minwine_msvcp_vt_bad_function_call
minwine_msvcp_vt_bad_function_call:
    .quad {exc_del}, {bfc_what}
    .quad 0
    .globl minwine_msvcp_vt_runtime_error
minwine_msvcp_vt_runtime_error:
    .quad {exc_del}, {exc_what}
    .quad 0
    .globl minwine_msvcp_vt__system_error
minwine_msvcp_vt__system_error:
    .quad {exc_del}, {exc_what}
    .quad 0
    .globl minwine_msvcp_vt_system_error
minwine_msvcp_vt_system_error:
    .quad {exc_del}, {exc_what}
    .quad 0
    .globl minwine_msvcp_vt_failure
minwine_msvcp_vt_failure:
    .quad {exc_del}, {exc_what}

    // error_category: destructor, name, message, default_error_condition,
    // then the two `equivalent` overloads in Microsoft's (reversed) order.
    .quad 0
    .globl minwine_msvcp_vt_generic_category
minwine_msvcp_vt_generic_category:
    .quad {cat_del}, {generic_name}, {generic_message}, {cat_condition}, {cat_equiv_code}, {cat_equiv_cond}
    .quad 0
    .globl minwine_msvcp_vt_iostream_category
minwine_msvcp_vt_iostream_category:
    .quad {cat_del}, {iostream_name}, {iostream_message}, {cat_condition}, {cat_equiv_code}, {cat_equiv_cond}

    // D906: the wide streams (basic_streambuf, basic_ios and basic_ostream
    // of wchar_t, the same slots as char's), ios_base, _Facet_base (its
    // _Incref and _Decref pure) and codecvt<wchar_t, char, _Mbstatet>.
    .p2align 3
    .quad 0
    .globl minwine_msvcp_vt_wstreambuf
minwine_msvcp_vt_wstreambuf:
    .quad {wsb_del}, {w_lock}, {w_unlock}, {wsb_weof1}, {wsb_weof1}, {w_showmanyc}, {wsb_weof0}, {w_uflow}
    .quad {w_xsgetn}, {w_xsputn}, {sb_seekoff}, {sb_seekpos}, {w_setbuf}, {w_sync}, {w_imbue}
    .quad 0
    .globl minwine_msvcp_vt_wios
minwine_msvcp_vt_wios:
    .quad {wios_del}
    .quad 0
    .globl minwine_msvcp_vt_wostream
minwine_msvcp_vt_wostream:
    .quad {wos_del}
    .quad 0
    .globl minwine_msvcp_vt_ios_base
minwine_msvcp_vt_ios_base:
    .quad {ios_base_del}
    .quad 0
    .globl minwine_msvcp_vt_facet_base
minwine_msvcp_vt_facet_base:
    .quad {facet_del}, {pure_virtual}, {pure_virtual}
    .quad 0
    .globl minwine_msvcp_vt_codecvt_w
minwine_msvcp_vt_codecvt_w:
    .quad {cvt_del}, {facet_incref}, {facet_decref}, {wc_noconv}, {wc_max_length}, {wc_encoding}
    .quad {wc_in}, {wc_out}, {wc_unshift}, {wc_length}
    .quad 0
    .globl minwine_msvcp_vt_bad_exception
minwine_msvcp_vt_bad_exception:
    .quad {exc_del}, {exc_what}
    .quad 0
    .globl minwine_msvcp_vt_future_error
minwine_msvcp_vt_future_error:
    .quad {exc_del}, {exc_what}
    .quad 0
    .globl minwine_msvcp_vt_regex_error
minwine_msvcp_vt_regex_error:
    .quad {exc_del}, {exc_what}
    .quad 0
    .globl minwine_msvcp_vt_system_category
minwine_msvcp_vt_system_category:
    .quad {cat_del}, {system_name}, {system_message}, {system_condition}, {cat_equiv_code}, {cat_equiv_cond}

    // D911: overflow_error.
    .quad 0
    .globl minwine_msvcp_vt_overflow_error
minwine_msvcp_vt_overflow_error:
    .quad {exc_del}, {exc_what}

    // The type_info vftable our TypeDescriptors name: never called.
    .quad 0
minwine_msvcp_vt_type_info:
    .quad {type_info_del}

    // ThrowInfo (attributes, pmfnUnwind, pForwardCompat, pCatchableTypeArray).
    .p2align 2
    .globl minwine_msvcp_ti_bad_alloc
minwine_msvcp_ti_bad_alloc:
    .long 0
    .rva {exc_dtor}
    .long 0
    .rva minwine_msvcp_cta_bad_alloc
    .globl minwine_msvcp_ti_length_error
minwine_msvcp_ti_length_error:
    .long 0
    .rva {exc_dtor}
    .long 0
    .rva minwine_msvcp_cta_length_error
    .globl minwine_msvcp_ti_out_of_range
minwine_msvcp_ti_out_of_range:
    .long 0
    .rva {exc_dtor}
    .long 0
    .rva minwine_msvcp_cta_out_of_range
    .globl minwine_msvcp_ti_bad_function_call
minwine_msvcp_ti_bad_function_call:
    .long 0
    .rva {exc_dtor}
    .long 0
    .rva minwine_msvcp_cta_bad_function_call
    .globl minwine_msvcp_ti_system_error
minwine_msvcp_ti_system_error:
    .long 0
    .rva {exc_dtor}
    .long 0
    .rva minwine_msvcp_cta_system_error
    .globl minwine_msvcp_ti_failure
minwine_msvcp_ti_failure:
    .long 0
    .rva {exc_dtor}
    .long 0
    .rva minwine_msvcp_cta_failure
    .globl minwine_msvcp_ti_invalid_argument
minwine_msvcp_ti_invalid_argument:
    .long 0
    .rva {exc_dtor}
    .long 0
    .rva minwine_msvcp_cta_invalid_argument
    .globl minwine_msvcp_ti_runtime_error
minwine_msvcp_ti_runtime_error:
    .long 0
    .rva {exc_dtor}
    .long 0
    .rva minwine_msvcp_cta_runtime_error
    .globl minwine_msvcp_ti_bad_exception
minwine_msvcp_ti_bad_exception:
    .long 0
    .rva {exc_dtor}
    .long 0
    .rva minwine_msvcp_cta_bad_exception
    .globl minwine_msvcp_ti_future_error
minwine_msvcp_ti_future_error:
    .long 0
    .rva {exc_dtor}
    .long 0
    .rva minwine_msvcp_cta_future_error
    .globl minwine_msvcp_ti_regex_error
minwine_msvcp_ti_regex_error:
    .long 0
    .rva {exc_dtor}
    .long 0
    .rva minwine_msvcp_cta_regex_error
    .globl minwine_msvcp_ti_overflow_error
minwine_msvcp_ti_overflow_error:
    .long 0
    .rva {exc_dtor}
    .long 0
    .rva minwine_msvcp_cta_overflow_error

    // CatchableTypeArrays, most derived first.
minwine_msvcp_cta_bad_alloc:
    .long 2
    .rva minwine_msvcp_ct_bad_alloc, minwine_msvcp_ct_exception
minwine_msvcp_cta_length_error:
    .long 3
    .rva minwine_msvcp_ct_length_error, minwine_msvcp_ct_logic_error, minwine_msvcp_ct_exception
minwine_msvcp_cta_out_of_range:
    .long 3
    .rva minwine_msvcp_ct_out_of_range, minwine_msvcp_ct_logic_error, minwine_msvcp_ct_exception
minwine_msvcp_cta_bad_function_call:
    .long 2
    .rva minwine_msvcp_ct_bad_function_call, minwine_msvcp_ct_exception
minwine_msvcp_cta_system_error:
    .long 4
    .rva minwine_msvcp_ct_system_error, minwine_msvcp_ct__system_error, minwine_msvcp_ct_runtime_error
    .rva minwine_msvcp_ct_exception
minwine_msvcp_cta_failure:
    .long 5
    .rva minwine_msvcp_ct_failure, minwine_msvcp_ct_system_error, minwine_msvcp_ct__system_error
    .rva minwine_msvcp_ct_runtime_error, minwine_msvcp_ct_exception
minwine_msvcp_cta_invalid_argument:
    .long 3
    .rva minwine_msvcp_ct_invalid_argument, minwine_msvcp_ct_logic_error, minwine_msvcp_ct_exception
minwine_msvcp_cta_runtime_error:
    .long 2
    .rva minwine_msvcp_ct_runtime_error, minwine_msvcp_ct_exception
minwine_msvcp_cta_bad_exception:
    .long 2
    .rva minwine_msvcp_ct_bad_exception, minwine_msvcp_ct_exception
minwine_msvcp_cta_future_error:
    .long 3
    .rva minwine_msvcp_ct_future_error, minwine_msvcp_ct_logic_error, minwine_msvcp_ct_exception
minwine_msvcp_cta_regex_error:
    .long 3
    .rva minwine_msvcp_ct_regex_error, minwine_msvcp_ct_runtime_error, minwine_msvcp_ct_exception
minwine_msvcp_cta_overflow_error:
    .long 3
    .rva minwine_msvcp_ct_overflow_error, minwine_msvcp_ct_runtime_error, minwine_msvcp_ct_exception

    // CatchableType (properties, pType, PMD (mdisp, pdisp, vdisp),
    // sizeOrOffset, copyFunction); bad_alloc is marked 0x10, as MSVC does.
minwine_msvcp_ct_exception:
    .long 0
    .rva minwine_msvcp_td_exception
    .long 0, -1, 0, 0x18
    .rva {copy_exception}
minwine_msvcp_ct_bad_alloc:
    .long 0x10
    .rva minwine_msvcp_td_bad_alloc
    .long 0, -1, 0, 0x18
    .rva {copy_bad_alloc}
minwine_msvcp_ct_logic_error:
    .long 0
    .rva minwine_msvcp_td_logic_error
    .long 0, -1, 0, 0x18
    .rva {copy_logic_error}
minwine_msvcp_ct_length_error:
    .long 0
    .rva minwine_msvcp_td_length_error
    .long 0, -1, 0, 0x18
    .rva {copy_length_error}
minwine_msvcp_ct_out_of_range:
    .long 0
    .rva minwine_msvcp_td_out_of_range
    .long 0, -1, 0, 0x18
    .rva {copy_out_of_range}
minwine_msvcp_ct_invalid_argument:
    .long 0
    .rva minwine_msvcp_td_invalid_argument
    .long 0, -1, 0, 0x18
    .rva {copy_invalid_argument}
minwine_msvcp_ct_bad_function_call:
    .long 0
    .rva minwine_msvcp_td_bad_function_call
    .long 0, -1, 0, 0x18
    .rva {copy_bad_function_call}
minwine_msvcp_ct_runtime_error:
    .long 0
    .rva minwine_msvcp_td_runtime_error
    .long 0, -1, 0, 0x18
    .rva {copy_runtime_error}
minwine_msvcp_ct__system_error:
    .long 0
    .rva minwine_msvcp_td__system_error
    .long 0, -1, 0, 0x28
    .rva {copy_system_error_base}
minwine_msvcp_ct_system_error:
    .long 0
    .rva minwine_msvcp_td_system_error
    .long 0, -1, 0, 0x28
    .rva {copy_system_error}
minwine_msvcp_ct_failure:
    .long 0
    .rva minwine_msvcp_td_failure
    .long 0, -1, 0, 0x28
    .rva {copy_failure}
minwine_msvcp_ct_bad_exception:
    .long 0
    .rva minwine_msvcp_td_bad_exception
    .long 0, -1, 0, 0x18
    .rva {copy_bad_exception}
minwine_msvcp_ct_future_error:
    .long 0
    .rva minwine_msvcp_td_future_error
    .long 0, -1, 0, 0x28
    .rva {copy_future_error}
minwine_msvcp_ct_regex_error:
    .long 0
    .rva minwine_msvcp_td_regex_error
    .long 0, -1, 0, 0x20
    .rva {copy_regex_error}
minwine_msvcp_ct_overflow_error:
    .long 0
    .rva minwine_msvcp_td_overflow_error
    .long 0, -1, 0, 0x18
    .rva {copy_overflow_error}

    // TypeDescriptors (pVFTable, spare, name).
    .data
    .p2align 3
minwine_msvcp_td_exception:
    .quad minwine_msvcp_vt_type_info, 0
    .asciz ".?AVexception@std@@"
    .p2align 3
minwine_msvcp_td_bad_alloc:
    .quad minwine_msvcp_vt_type_info, 0
    .asciz ".?AVbad_alloc@std@@"
    .p2align 3
minwine_msvcp_td_logic_error:
    .quad minwine_msvcp_vt_type_info, 0
    .asciz ".?AVlogic_error@std@@"
    .p2align 3
minwine_msvcp_td_length_error:
    .quad minwine_msvcp_vt_type_info, 0
    .asciz ".?AVlength_error@std@@"
    .p2align 3
minwine_msvcp_td_out_of_range:
    .quad minwine_msvcp_vt_type_info, 0
    .asciz ".?AVout_of_range@std@@"
    .p2align 3
minwine_msvcp_td_invalid_argument:
    .quad minwine_msvcp_vt_type_info, 0
    .asciz ".?AVinvalid_argument@std@@"
    .p2align 3
minwine_msvcp_td_bad_function_call:
    .quad minwine_msvcp_vt_type_info, 0
    .asciz ".?AVbad_function_call@std@@"
    .p2align 3
minwine_msvcp_td_runtime_error:
    .quad minwine_msvcp_vt_type_info, 0
    .asciz ".?AVruntime_error@std@@"
    .p2align 3
minwine_msvcp_td__system_error:
    .quad minwine_msvcp_vt_type_info, 0
    .asciz ".?AV_System_error@std@@"
    .p2align 3
minwine_msvcp_td_system_error:
    .quad minwine_msvcp_vt_type_info, 0
    .asciz ".?AVsystem_error@std@@"
    .p2align 3
minwine_msvcp_td_failure:
    .quad minwine_msvcp_vt_type_info, 0
    .asciz ".?AVfailure@ios_base@std@@"
    .p2align 3
minwine_msvcp_td_bad_exception:
    .quad minwine_msvcp_vt_type_info, 0
    .asciz ".?AVbad_exception@std@@"
    .p2align 3
minwine_msvcp_td_future_error:
    .quad minwine_msvcp_vt_type_info, 0
    .asciz ".?AVfuture_error@std@@"
    .p2align 3
minwine_msvcp_td_regex_error:
    .quad minwine_msvcp_vt_type_info, 0
    .asciz ".?AVregex_error@std@@"
    .p2align 3
minwine_msvcp_td_overflow_error:
    .quad minwine_msvcp_vt_type_info, 0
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
    ($($name:ident = $sym:ident;)*) => {
        #[cfg(windows)]
        unsafe extern "C" {
            $( static $sym: u8; )*
        }
        $(
            /// The address of the table of the same name.
            pub fn $name() -> u64 {
                #[cfg(windows)]
                {
                    &raw const $sym as u64
                }
                #[cfg(not(windows))]
                {
                    0
                }
            }
        )*
    };
}

tables! {
    vt_streambuf = minwine_msvcp_vt_streambuf;
    vt_filebuf = minwine_msvcp_vt_filebuf;
    vt_ios = minwine_msvcp_vt_ios;
    vt_ostream = minwine_msvcp_vt_ostream;
    vt_istream = minwine_msvcp_vt_istream;
    vt_iostream = minwine_msvcp_vt_iostream;
    vb_ostream = minwine_msvcp_vb_ostream;
    vb_istream = minwine_msvcp_vb_istream;
    vb_iostream_is = minwine_msvcp_vb_iostream_is;
    vb_iostream_os = minwine_msvcp_vb_iostream_os;
    vt_locimp = minwine_msvcp_vt_locimp;
    vt_codecvt = minwine_msvcp_vt_codecvt;
    vt_facet = minwine_msvcp_vt_facet;
    vt_ctype = minwine_msvcp_vt_ctype;
    vt_time_put = minwine_msvcp_vt_time_put;
    vt_invalid_argument = minwine_msvcp_vt_invalid_argument;
    ti_invalid_argument = minwine_msvcp_ti_invalid_argument;
    ti_runtime_error = minwine_msvcp_ti_runtime_error;
    vt_exception = minwine_msvcp_vt_exception;
    vt_bad_alloc = minwine_msvcp_vt_bad_alloc;
    vt_logic_error = minwine_msvcp_vt_logic_error;
    vt_length_error = minwine_msvcp_vt_length_error;
    vt_out_of_range = minwine_msvcp_vt_out_of_range;
    vt_bad_function_call = minwine_msvcp_vt_bad_function_call;
    vt_runtime_error = minwine_msvcp_vt_runtime_error;
    vt_system_error_base = minwine_msvcp_vt__system_error;
    vt_system_error = minwine_msvcp_vt_system_error;
    vt_failure = minwine_msvcp_vt_failure;
    vt_generic_category = minwine_msvcp_vt_generic_category;
    vt_iostream_category = minwine_msvcp_vt_iostream_category;
    ti_bad_alloc = minwine_msvcp_ti_bad_alloc;
    ti_length_error = minwine_msvcp_ti_length_error;
    ti_out_of_range = minwine_msvcp_ti_out_of_range;
    ti_bad_function_call = minwine_msvcp_ti_bad_function_call;
    ti_system_error = minwine_msvcp_ti_system_error;
    ti_failure = minwine_msvcp_ti_failure;
    vt_wstreambuf = minwine_msvcp_vt_wstreambuf;
    vt_wios = minwine_msvcp_vt_wios;
    vt_wostream = minwine_msvcp_vt_wostream;
    vt_codecvt_w = minwine_msvcp_vt_codecvt_w;
    vt_bad_exception = minwine_msvcp_vt_bad_exception;
    vt_future_error = minwine_msvcp_vt_future_error;
    vt_regex_error = minwine_msvcp_vt_regex_error;
    vt_system_category = minwine_msvcp_vt_system_category;
    ti_bad_exception = minwine_msvcp_ti_bad_exception;
    ti_future_error = minwine_msvcp_ti_future_error;
    ti_regex_error = minwine_msvcp_ti_regex_error;
    vt_overflow_error = minwine_msvcp_vt_overflow_error;
    ti_overflow_error = minwine_msvcp_ti_overflow_error;
}

/// MXCSR, for the rounding of decimal conversions (D169).
pub fn mxcsr() -> u32 {
    let mut v = 0u32;
    // SAFETY: `stmxcsr` stores the 32-bit MXCSR into `v`, a local.
    unsafe { core::arch::asm!("stmxcsr [{}]", in(reg) &mut v, options(nostack, preserves_flags)) };
    v
}

/// `codecvt::do_in` and `do_out`: `int (codecvt::*)(state_type &, const
/// From *, const From *, const From *&, To *, To *, To *&) const`, eight
/// integer arguments (Win64: four in registers, four on the stack).
pub type DoConvert = extern "system" fn(u64, u64, u64, u64, u64, u64, u64, u64) -> u64;

/// `time_put::do_put(ostreambuf_iterator, ios_base &, char, const tm *, char,
/// char) const` (D881): `this`, the hidden result pointer, the iterator by
/// reference, then five more; eight integer arguments, as [`DoConvert`].
pub type DoPut = DoConvert;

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
