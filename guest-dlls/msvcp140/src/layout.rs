//! Object layouts at the msvcp140 ABI (D166, D169; the field tables and
//! their header citations are in `docs/abi.md`), and small accessors over
//! guest memory.

use guest_common::ptr::{read_u32, read_u64};

/// `ios_base` (`xiosbase`).
pub mod ios_base {
    pub const STDSTR: u64 = 0x08;
    pub const MYSTATE: u64 = 0x10;
    pub const EXCEPT: u64 = 0x14;
    pub const FMTFL: u64 = 0x18;
    pub const PREC: u64 = 0x20;
    pub const WIDE: u64 = 0x28;
    pub const ARR: u64 = 0x30;
    pub const CALLS: u64 = 0x38;
    pub const PLOC: u64 = 0x40;
}

/// `basic_ios<char>` (`ios`): `ios_base`, then these.
pub mod basic_ios {
    pub const MYSTRBUF: u64 = 0x48;
    pub const TIESTR: u64 = 0x50;
    pub const FILLCH: u64 = 0x58;
    pub const SIZE: u64 = 0x60;
}

/// `ios_base::_Iosarray` and `_Fnarray`: `{next, index, ...}`.
pub mod iosarray {
    pub const NEXT: u64 = 0;
    pub const INDEX: u64 = 8;
    /// `_Fnarray::_Pfn`.
    pub const PFN: u64 = 0x10;
}

/// `basic_streambuf<char>` (`streambuf`).
pub mod streambuf {
    pub const GFIRST: u64 = 0x08;
    pub const PFIRST: u64 = 0x10;
    pub const IGFIRST: u64 = 0x18;
    pub const IPFIRST: u64 = 0x20;
    pub const GNEXT: u64 = 0x28;
    pub const PNEXT: u64 = 0x30;
    pub const IGNEXT: u64 = 0x38;
    pub const IPNEXT: u64 = 0x40;
    pub const GCOUNT: u64 = 0x48;
    pub const PCOUNT: u64 = 0x4C;
    pub const IGCOUNT: u64 = 0x50;
    pub const IPCOUNT: u64 = 0x58;
    pub const PLOCALE: u64 = 0x60;
    pub const SIZE: u64 = 0x68;

    /// Virtual function slots.
    pub const LOCK: u64 = 1;
    pub const UNLOCK: u64 = 2;
    pub const OVERFLOW: u64 = 3;
    pub const PBACKFAIL: u64 = 4;
    pub const SHOWMANYC: u64 = 5;
    pub const UNDERFLOW: u64 = 6;
    pub const UFLOW: u64 = 7;
    pub const XSGETN: u64 = 8;
    pub const XSPUTN: u64 = 9;
    pub const SEEKOFF: u64 = 10;
    pub const SEEKPOS: u64 = 11;
    pub const SYNC: u64 = 13;
    pub const IMBUE: u64 = 14;
}

/// `basic_filebuf<char>` (`__msvc_filebuf.hpp`): `basic_streambuf`, then these.
pub mod filebuf {
    pub const PCVT: u64 = 0x68;
    pub const MYCHAR: u64 = 0x70;
    pub const STATE: u64 = 0x74;
    pub const MYFILE: u64 = 0x80;
    pub const SET_EBACK: u64 = 0x88;
    pub const SET_EGPTR: u64 = 0x90;
    pub const SIZE: u64 = 0x98;
}

/// The streams: a vbptr at 0, the vtordisp at `VBASE - 4`, and `basic_ios`
/// where the class's own layout puts it.
pub mod stream {
    pub const OSTREAM_VBASE: u64 = 0x10;
    pub const ISTREAM_CHCOUNT: u64 = 0x08;
    pub const ISTREAM_VBASE: u64 = 0x18;
    /// The `basic_ostream` subobject of a `basic_iostream`.
    pub const IOSTREAM_OSTREAM: u64 = 0x10;
    pub const IOSTREAM_VBASE: u64 = 0x20;
    pub const OSTREAM_SIZE: usize = 0x70;
    pub const ISTREAM_SIZE: usize = 0x78;
}

/// `fpos<_Mbstatet>` (`iosfwd`).
pub mod fpos {
    pub const MYOFF: u64 = 0;
    pub const FPOS: u64 = 8;
    pub const STATE: u64 = 0x10;
    pub const SIZE: usize = 0x18;
}

/// `locale` (`xlocale`): two empty bases, then `_Ptr`.
pub mod locale {
    pub const PTR: u64 = 8;
    pub const SIZE: u64 = 16;
}

/// `locale::facet` and `locale::_Locimp` (`xlocale`).
pub mod facet {
    pub const REFS: u64 = 8;
    pub const SIZE: u64 = 16;
    pub const FACETVEC: u64 = 0x10;
    pub const FACETCOUNT: u64 = 0x18;
    pub const CATMASK: u64 = 0x20;
    pub const XPARENT: u64 = 0x24;
    pub const NAME: u64 = 0x28;
    pub const NAME_NUL: u64 = 0x30;
    pub const LOCIMP_SIZE: usize = 0x38;
}

/// `std::exception` (`vcruntime_exception.h`), `system_error` (`system_error`).
pub mod exception {
    pub const DATA: u64 = 8;
    pub const WHAT: u64 = 8;
    pub const SIZE: usize = 0x18;
    /// `_System_error::_Mycode`: `{int _Myval; const error_category *_Mycat}`.
    pub const CODE: u64 = 0x18;
    pub const CODE_CAT: u64 = 0x20;
    pub const SYSTEM_SIZE: usize = 0x28;
    /// `error_category::_Addr`.
    pub const CATEGORY_ADDR: u64 = 8;
}

/// `std::string` (`xstring`'s `_String_val`): the buffer or pointer, the
/// size and the capacity.
pub mod string {
    pub const SIZE: u64 = 0x10;
    pub const RES: u64 = 0x18;
}

/// `_Mtx_internal_imp_t` (`__msvc_threads_core.hpp`).
pub mod mtx {
    pub const TYPE: u64 = 0;
    pub const SRW: u64 = 0x10;
    pub const THREAD_ID: u64 = 0x48;
    pub const COUNT: u64 = 0x4C;
}

pub fn read_i32(a: u64) -> i32 {
    read_u32(a) as i32
}

/// Virtual function `slot` of the object at `this`.
pub fn vfn(this: u64, slot: u64) -> u64 {
    read_u64(read_u64(this) + 8 * slot)
}

/// The virtual base of a stream object at `this` (its vbptr is at 0).
pub fn vbase(this: u64) -> u64 {
    this.wrapping_add(read_i32(read_u64(this) + 4) as i64 as u64)
}
