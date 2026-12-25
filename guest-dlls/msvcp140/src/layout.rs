//! Object layouts at the msvcp140 ABI (D166, D169; the field tables and
//! their header citations are in `docs/abi.md`), and small accessors over
//! guest memory.
//!
//! These are the classes of Microsoft's STL compiled into every C++
//! program: the program's own `std::string`, `std::mutex`, streams and
//! exceptions live in its memory, and our static `cin`/`cout`/`cerr` are
//! built in place. They are reached only through `GuestPtr` projections,
//! never a Rust reference (D688 rule 1). Each struct's literal offsets are
//! `docs/abi.md`'s table, and were checked against the constants this file
//! held before step 7 unit E8. The second offset of a field is the x86
//! one (D1176), which clang's `-fdump-record-layouts` for
//! `i686-pc-windows-msvc` gives for the same declarations.

use core::mem::offset_of;

use crt::abi::{MbState, StdExceptionData};
use guest_common::field;
use guest_common::ptr::{GuestPtr, read_ptr};
use nt_types::{Ptr, narrow, pick, wide};

/// A pointer-sized slot of guest memory as the 64-bit address or count the
/// code computes with: 8 bytes on x64, 4 on x86.
pub trait Slot {
    fn get(self) -> u64;
    fn put(self, v: u64);
}

impl Slot for GuestPtr<Ptr> {
    fn get(self) -> u64 {
        wide(self.read())
    }

    fn put(self, v: u64) {
        self.write(narrow(v));
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x48, x86 = 0x38, no_padding)]
    /// `ios_base` (`xiosbase`).
    #[repr(C)]
    pub struct IosBase {
        pub vfptr: Ptr = 0 | 0,
        /// The hole after the vfptr on x86, where the class is 8-aligned.
        pub _pad_vfptr: [u8; pick(0, 4)] = 8 | 4,
        pub stdstr: Ptr = 0x08 | 8,
        pub mystate: i32 = 0x10 | 0xC,
        pub except: i32 = 0x14 | 0x10,
        pub fmtfl: i32 = 0x18 | 0x14,
        /// The hole before `_Prec`.
        pub _pad0: [u8; pick(4, 0)] = 0x1C | 0x18,
        pub prec: i64 = 0x20 | 0x18,
        pub wide: i64 = 0x28 | 0x20,
        pub arr: Ptr = 0x30 | 0x28,
        pub calls: Ptr = 0x38 | 0x2C,
        pub ploc: Ptr = 0x40 | 0x30,
        /// The tail to the class's size on x86.
        pub _pad_tail: [u8; pick(0, 4)] = 0x48 | 0x34,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x60, x86 = 0x48, no_padding)]
    /// `basic_ios<char>` (`ios`): `ios_base`, then these.
    #[repr(C)]
    pub struct BasicIos {
        pub base: IosBase = 0 | 0,
        pub mystrbuf: Ptr = 0x48 | 0x38,
        pub tiestr: Ptr = 0x50 | 0x3C,
        pub fillch: u8 = 0x58 | 0x40,
        /// The tail to the class's size.
        pub _pad0: [u8; 7] = 0x59 | 0x41,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x18, x86 = 0x10, no_padding)]
    /// `ios_base::_Iosarray` (`xiosbase`): a node of the `iword`/`pword` list.
    /// Only `_Next` is read here; `_Lo` and `_Vp` are the header's.
    #[repr(C)]
    pub struct Iosarray {
        pub next: Ptr = 0 | 0,
        pub index: i32 = 8 | 4,
        pub lo: i32 = 0xC | 8,
        pub vp: Ptr = 0x10 | 0xC,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x18, x86 = 0xC, no_padding)]
    /// `ios_base::_Fnarray` (`xiosbase`): a node of the callback list.
    #[repr(C)]
    pub struct Fnarray {
        pub next: Ptr = 0 | 0,
        pub index: i32 = 8 | 4,
        /// The hole before `_Pfn`.
        pub _pad0: [u8; pick(4, 0)] = 0xC | 8,
        pub pfn: Ptr = 0x10 | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x68, x86 = 0x38, no_padding)]
    /// `basic_streambuf<char>` (`streambuf`). The `_IG*`/`_IP*` members point
    /// at the get and put pointers and counts, which a derived class may move.
    #[repr(C)]
    pub struct Streambuf {
        pub vfptr: Ptr = 0 | 0,
        pub gfirst: Ptr = 0x08 | 4,
        pub pfirst: Ptr = 0x10 | 8,
        /// `char **`.
        pub igfirst: Ptr = 0x18 | 0xC,
        pub ipfirst: Ptr = 0x20 | 0x10,
        pub gnext: Ptr = 0x28 | 0x14,
        pub pnext: Ptr = 0x30 | 0x18,
        pub ignext: Ptr = 0x38 | 0x1C,
        pub ipnext: Ptr = 0x40 | 0x20,
        pub gcount: i32 = 0x48 | 0x24,
        pub pcount: i32 = 0x4C | 0x28,
        /// `int *`.
        pub igcount: Ptr = 0x50 | 0x2C,
        pub ipcount: Ptr = 0x58 | 0x30,
        pub plocale: Ptr = 0x60 | 0x34,
    }
}

/// A vftable's slots, as `docs/abi.md` numbers them: a slot is an index
/// into the table of function pointers, read with [`vfn`].
macro_rules! slots {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $n:literal,)* }) => {
        $(#[$m])*
        #[derive(Clone, Copy)]
        pub enum $name {
            $($(#[$vm])* $v = $n,)*
        }

        impl From<$name> for usize {
            fn from(s: $name) -> usize {
                s as usize
            }
        }
    };
}

slots! {
    /// `basic_streambuf<char>`'s vftable (glslang's own `basic_filebuf` and
    /// `basic_stringbuf` tables agree).
    StreambufSlot {
        Del = 0,
        Lock = 1,
        Unlock = 2,
        Overflow = 3,
        Pbackfail = 4,
        Showmanyc = 5,
        Underflow = 6,
        Uflow = 7,
        Xsgetn = 8,
        Xsputn = 9,
        Seekoff = 10,
        Seekpos = 11,
        Setbuf = 12,
        Sync = 13,
        Imbue = 14,
    }
}

slots! {
    /// A facet's vftable (`_Facet_base`), then `codecvt_base`'s and
    /// `codecvt`'s.
    FacetSlot {
        Del = 0,
        Incref = 1,
        Decref = 2,
        AlwaysNoconv = 3,
        MaxLength = 4,
        Encoding = 5,
        In = 6,
        Out = 7,
        Unshift = 8,
        Length = 9,
    }
}

slots! {
    /// `error_category`'s vftable: the two `equivalent` overloads in
    /// Microsoft's (reversed) order.
    CategorySlot {
        Del = 0,
        Name = 1,
        Message = 2,
        DefaultErrorCondition = 3,
        EquivalentCode = 4,
        EquivalentCondition = 5,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x98, x86 = 0x58, no_padding)]
    /// `basic_filebuf<char>` (`__msvc_filebuf.hpp`): `basic_streambuf`, then
    /// these.
    #[repr(C)]
    pub struct Filebuf {
        pub sb: Streambuf = 0 | 0,
        pub pcvt: Ptr = 0x68 | 0x38,
        pub mychar: u8 = 0x70 | 0x3C,
        /// `bool _Wrotesome`.
        pub wrotesome: u8 = 0x71 | 0x3D,
        /// The hole before `_State`.
        pub _pad0: [u8; 2] = 0x72 | 0x3E,
        pub state: MbState = 0x74 | 0x40,
        /// `bool _Closef`.
        pub closef: u8 = 0x7C | 0x48,
        /// The hole before `_Myfile`.
        pub _pad1: [u8; 3] = 0x7D | 0x49,
        pub myfile: Ptr = 0x80 | 0x4C,
        pub set_eback: Ptr = 0x88 | 0x50,
        pub set_egptr: Ptr = 0x90 | 0x54,
    }
}

// The streams (`vtordisp(2)`): Rust has no virtual bases, so each is laid
// out by hand: the class's own part (its vbptr first), the vtordisp in the
// 4 bytes before the virtual base, then `basic_ios` where the class's own
// layout puts it. A derived class (a program's inlined `ofstream`) places
// the virtual base elsewhere, so code finds it through the vbptr
// ([`vbase`]) and its vtordisp through [`vtordisp`].

nt_types::abi_struct! {
    #[layout(size = 8, x86 = 4, no_padding)]
    /// `basic_ostream<char>`'s own part: its vbptr.
    #[repr(C)]
    pub struct OstreamPart {
        pub vbptr: Ptr = 0 | 0,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 0x10, no_padding)]
    /// `basic_istream<char>`'s own part: its vbptr and `_Chcount`.
    #[repr(C)]
    pub struct IstreamPart {
        pub vbptr: Ptr = 0 | 0,
        /// The hole before `_Chcount` on x86.
        pub _pad0: [u8; pick(0, 4)] = 8 | 4,
        pub chcount: i64 = 8 | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x70, x86 = 0x50, no_padding)]
    /// `basic_ostream<char>` (`__msvc_ostream.hpp`).
    #[repr(C)]
    pub struct Ostream {
        pub part: OstreamPart = 0 | 0,
        /// The hole before the vtordisp.
        pub _pad0: [u8; pick(4, 0)] = 8 | 4,
        pub vtordisp: i32 = 0xC | 4,
        pub ios: BasicIos = 0x10 | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x78, x86 = 0x60, no_padding)]
    /// `basic_istream<char>` (`istream`).
    #[repr(C)]
    pub struct Istream {
        pub part: IstreamPart = 0 | 0,
        /// The hole before the vtordisp.
        pub _pad0: u32 = 0x10 | 0x10,
        pub vtordisp: i32 = 0x14 | 0x14,
        pub ios: BasicIos = 0x18 | 0x18,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x80, x86 = 0x68, no_padding)]
    /// `basic_iostream<char>` (`istream`): the `basic_istream` part, the
    /// `basic_ostream` part, then the shared virtual base.
    #[repr(C)]
    pub struct Iostream {
        pub is: IstreamPart = 0 | 0,
        pub os: OstreamPart = 0x10 | 0x10,
        /// The hole before the vtordisp.
        pub _pad0: [u8; pick(4, 8)] = 0x18 | 0x14,
        pub vtordisp: i32 = 0x1C | 0x1C,
        pub ios: BasicIos = 0x20 | 0x20,
    }
}

/// The vtordisp's distance before the virtual base, in every stream class.
const VTORDISP_BEFORE_VBASE: u64 = 4;
const _: () = {
    assert!(offset_of!(Ostream, ios) - offset_of!(Ostream, vtordisp) == VTORDISP_BEFORE_VBASE as usize);
    assert!(offset_of!(Istream, ios) - offset_of!(Istream, vtordisp) == VTORDISP_BEFORE_VBASE as usize);
    assert!(offset_of!(Iostream, ios) - offset_of!(Iostream, vtordisp) == VTORDISP_BEFORE_VBASE as usize);
};

nt_types::abi_struct! {
    #[layout(size = 8, no_padding)]
    /// A virtual base table (`docs/abi.md`): the vbptr's offset in its class
    /// (0), then the virtual base's offset from the vbptr.
    #[repr(C)]
    pub struct VbTable {
        pub vbptr_offset: i32 = 0,
        pub vbase_offset: i32 = 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x18, no_padding)]
    /// `fpos<_Mbstatet>` (`iosfwd`).
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Fpos {
        pub myoff: i64 = 0,
        pub fpos: i64 = 8,
        pub state: MbState = 0x10,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `locale` (`xlocale`): two empty bases ("TRANSITION, ABI"), then `_Ptr`.
    #[repr(C)]
    pub struct Locale {
        /// The empty bases' bytes; written zero.
        pub bases: Ptr = 0 | 0,
        pub ptr: Ptr = 8 | 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `locale::facet` (`xlocale`, `xfacet`).
    #[repr(C)]
    pub struct Facet {
        pub vfptr: Ptr = 0 | 0,
        pub myrefs: u32 = 8 | 4,
        /// The tail to the class's size.
        pub _pad0: [u8; pick(4, 0)] = 0xC | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `_Yarn<char>` (`xlocinfo`): the pointer, then the empty string's NUL.
    #[repr(C)]
    pub struct Yarn {
        pub myptr: Ptr = 0 | 0,
        pub nul: u8 = 8 | 4,
        /// The tail to the class's size.
        pub _pad0: [u8; pick(7, 3)] = 9 | 5,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x38, x86 = 0x20, no_padding)]
    /// `locale::_Locimp` (`xlocale`): `facet`, then these.
    #[repr(C)]
    pub struct Locimp {
        pub facet: Facet = 0 | 0,
        pub facetvec: Ptr = 0x10 | 8,
        pub facetcount: Ptr = 0x18 | 0xC,
        pub catmask: i32 = 0x20 | 0x10,
        /// `bool _Xparent`.
        pub xparent: u8 = 0x24 | 0x14,
        /// The hole before `_Name`.
        pub _pad0: [u8; 3] = 0x25 | 0x15,
        pub name: Yarn = 0x28 | 0x18,
    }
}
const _: () = assert!(offset_of!(Locimp, name) + offset_of!(Yarn, nul) == pick(0x30, 0x1C));

nt_types::abi_struct! {
    #[layout(size = 4, no_padding)]
    /// `_Lockit` (`yvals.h`).
    #[repr(C)]
    pub struct Lockit {
        pub locktype: i32 = 0,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x18, x86 = 0xC, no_padding)]
    /// `std::exception` (`vcruntime_exception.h`, D165): the vfptr, then
    /// `__std_exception_data`, which vcruntime140's `__std_exception_copy` and
    /// `__std_exception_destroy` take.
    #[repr(C)]
    pub struct Exception {
        pub vfptr: Ptr = 0 | 0,
        pub data: StdExceptionData = 8 | 4,
    }
}
const _: () = assert!(offset_of!(Exception, data) + offset_of!(StdExceptionData, what) == pick(8, 4));

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `error_code` and `error_condition` (`system_error`): `{int _Myval;
    /// const error_category *_Mycat}`.
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct ErrorCode {
        pub myval: i32 = 0 | 0,
        /// The hole before `_Mycat`.
        pub _pad0: [u8; pick(4, 0)] = 4 | 4,
        pub mycat: Ptr = 8 | 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x28, x86 = 0x14, no_padding)]
    /// `system_error` and `ios_base::failure` (`system_error`, `xiosbase`):
    /// `exception`, then `_System_error::_Mycode`.
    #[repr(C)]
    pub struct SystemError {
        pub exception: Exception = 0 | 0,
        pub code: ErrorCode = 0x18 | 0xC,
    }
}
const _: () = assert!(offset_of!(SystemError, code) + offset_of!(ErrorCode, mycat) == pick(0x20, 0x10));

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `error_category` (`system_error`).
    #[repr(C)]
    pub struct ErrorCategory {
        pub vfptr: Ptr = 0 | 0,
        /// Generic 3, iostream 5.
        pub addr: Ptr = 8 | 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x20, x86 = 0x18, no_padding)]
    /// `std::string` (`xstring`'s `_String_val`): the 16-byte buffer or the
    /// pointer (`_Bx`), the size and the capacity.
    #[repr(C)]
    pub struct StdString {
        pub bx: [u8; 16] = 0 | 0,
        pub mysize: Ptr = 0x10 | 0x10,
        pub myres: Ptr = 0x18 | 0x14,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 0x10, no_padding)]
    /// `_Smanip<streamsize>` (`iomanip`).
    #[repr(C)]
    pub struct Smanip {
        pub pfun: Ptr = 0 | 0,
        /// The hole before `_Manarg` on x86.
        pub _pad0: [u8; pick(0, 4)] = 8 | 4,
        pub manarg: i64 = 8 | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `_Smanip<int>` (`iomanip`).
    #[repr(C)]
    pub struct SmanipInt {
        pub pfun: Ptr = 0 | 0,
        pub manarg: i32 = 8 | 4,
        /// The tail to the class's size.
        pub _pad0: [u8; pick(4, 0)] = 0xC | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `_Thrd_t` (`__msvc_threads_core.hpp`).
    #[repr(C)]
    pub struct Thrd {
        pub hnd: Ptr = 0 | 0,
        pub id: u32 = 8 | 4,
        /// The tail to the struct's size.
        pub _pad0: [u8; pick(4, 0)] = 0xC | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 64, x86 = 0x24, no_padding)]
    /// `_Stl_critical_section` in its `_Cs_storage` (`__msvc_threads_core.hpp`):
    /// 64 bytes, of which only the SRW lock is used.
    #[repr(C)]
    pub struct CsStorage {
        /// "TRANSITION, ABI: was the vptr".
        pub unused: Ptr = 0 | 0,
        pub srw_lock: Ptr = 8 | 4,
        /// The rest of `_Cs_storage`.
        pub _rest: [Ptr; pick(6, 7)] = 0x10 | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x50, x86 = 0x30, no_padding)]
    /// `_Mtx_internal_imp_t` (`__msvc_threads_core.hpp`).
    #[repr(C)]
    pub struct Mtx {
        pub type_: i32 = 0 | 0,
        /// The hole before the storage.
        pub _pad0: [u8; pick(4, 0)] = 4 | 4,
        pub cs: CsStorage = 8 | 4,
        /// -1 when free.
        pub thread_id: i32 = 0x48 | 0x28,
        pub count: i32 = 0x4C | 0x2C,
    }
}
const _: () = assert!(offset_of!(Mtx, cs) + offset_of!(CsStorage, srw_lock) == pick(0x10, 8));

nt_types::abi_struct! {
    #[layout(size = 0x48, x86 = 0x28, no_padding)]
    /// `_Cnd_internal_imp_t` (`__msvc_threads_core.hpp`): the
    /// `_Stl_condition_variable` in its 72-byte storage, of which only the
    /// condition variable is used.
    #[repr(C)]
    pub struct Cnd {
        /// "TRANSITION, ABI: was the vptr".
        pub unused: Ptr = 0 | 0,
        pub cv: Ptr = 8 | 4,
        /// The rest of the storage.
        pub _rest: [Ptr; pick(7, 8)] = 0x10 | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, no_padding)]
    /// `_timespec64` (`xtimec.h`): seconds and nanoseconds since 1970 UTC.
    #[repr(C)]
    pub struct Timespec64 {
        pub tv_sec: i64 = 0,
        pub tv_nsec: i32 = 8,
        /// The tail to the struct's size.
        pub _pad0: u32 = 0xC,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `_Yarn<wchar_t>` (`xlocinfo`, D796): the pointer, then the empty
    /// string's NUL.
    #[repr(C)]
    pub struct WYarn {
        pub myptr: Ptr = 0 | 0,
        pub nul: u16 = 8 | 4,
        /// The tail to the class's size.
        pub _pad0: [u16; pick(3, 1)] = 0xA | 6,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x68, x86 = 0x34, no_padding)]
    /// `_Locinfo` (`xlocinfo`, D796): the `_Lockit`, then the six yarns.
    /// Built by the program's inlined constructor; we read and capture
    /// into `_W_Days` and `_W_Months` only.
    #[repr(C)]
    pub struct Locinfo {
        pub lock: Lockit = 0 | 0,
        /// The hole before `_Days`.
        pub _pad0: [u8; pick(4, 0)] = 4 | 4,
        pub days: Yarn = 0x8 | 4,
        pub months: Yarn = 0x18 | 0xC,
        pub w_days: WYarn = 0x28 | 0x14,
        pub w_months: WYarn = 0x38 | 0x1C,
        pub oldlocname: Yarn = 0x48 | 0x24,
        pub newlocname: Yarn = 0x58 | 0x2C,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x2C, no_padding)]
    /// `_Cvtvec` (`xlocinfo.h`, D796): what `_Mbrtowc` and its relatives
    /// need of the locale's `LC_CTYPE`.
    #[repr(C)]
    pub struct Cvtvec {
        pub page: u32 = 0,
        pub mbcurmax: u32 = 4,
        pub isclocale: i32 = 8,
        /// 256 bits, bit `c & 7` of byte `c >> 3` for a lead byte `c`.
        pub isleadbyte: [u8; 32] = 0xC,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x20, x86 = 0x10, no_padding)]
    /// `_Ctypevec` (`xlocinfo.h`, D881): what `ctype<char>` keeps of the
    /// locale's `LC_CTYPE`. A program's inlined `ctype<char>::is` reads
    /// `_Table` (offset 0x18 in the facet, checked against the accessor
    /// `ctype<char>::table` of Microsoft's msvcp140 14.51.36247.0).
    #[repr(C)]
    pub struct Ctypevec {
        pub page: u32 = 0 | 0,
        /// The hole before `_Table`.
        pub _pad0: [u8; pick(4, 0)] = 4 | 4,
        /// `const short *`: the class of each byte, indexed 0 to 255.
        pub table: Ptr = 8 | 4,
        /// Nonzero when the facet owns `_Table`.
        pub delfl: i32 = 0x10 | 8,
        /// The hole before `_LocaleName`.
        pub _pad1: [u8; pick(4, 0)] = 0x14 | 0xC,
        pub localename: Ptr = 0x18 | 0xC,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x30, x86 = 0x18, no_padding)]
    /// `ctype<char>` (`xlocale`, D881): `facet`, then `_Ctype`.
    #[repr(C)]
    pub struct Ctype {
        pub facet: Facet = 0 | 0,
        pub ctype: Ctypevec = 0x10 | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `ostreambuf_iterator<char>` (`iterator`, D881): `_Failed`, then
    /// `_Strbuf`. Passed by reference to a copy and returned through the
    /// hidden pointer (16 bytes, Win64).
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct OstreambufIter {
        pub failed: u8 = 0 | 0,
        /// The hole before `_Strbuf`.
        pub _pad0: [u8; pick(7, 3)] = 1 | 1,
        pub strbuf: Ptr = 8 | 4,
    }
}

slots! {
    /// `ctype<char>`'s vftable (D881): a facet's three slots, then each
    /// pair of `do_*` overloads in Microsoft's (reversed) order, as the
    /// exported `??_7?$ctype@D@std@@6B@` of Microsoft's msvcp140
    /// 14.51.36247.0 orders them.
    CtypeSlot {
        Del = 0,
        Incref = 1,
        Decref = 2,
        TolowerRange = 3,
        Tolower = 4,
        ToupperRange = 5,
        Toupper = 6,
        WidenRange = 7,
        Widen = 8,
        NarrowRange = 9,
        Narrow = 10,
    }
}

slots! {
    /// `time_put<char>`'s vftable (D881): a facet's three slots, then
    /// `do_put`, as Microsoft's `??_7` of the class orders them.
    TimePutSlot {
        Del = 0,
        Incref = 1,
        Decref = 2,
        DoPut = 3,
    }
}

/// Virtual function `slot` of the object at `this` (its vfptr is at 0).
pub fn vfn(this: u64, slot: impl Into<usize>) -> u64 {
    GuestPtr::<Ptr>::new(read_ptr(this)).add(slot.into()).get()
}

/// The virtual base of a stream object at `this` (its vbptr is at 0).
pub fn vbase(this: u64) -> u64 {
    let vbtable = GuestPtr::<VbTable>::new(read_ptr(this));
    this.wrapping_add(field!(vbtable, VbTable.vbase_offset).read() as i64 as u64)
}

/// The vtordisp of the virtual base at `vb`: the 4 bytes before it, in
/// every stream class (asserted above).
pub fn vtordisp(vb: u64) -> GuestPtr<i32> {
    GuestPtr::new(vb.wrapping_sub(VTORDISP_BEFORE_VBASE))
}

// ------------------------------------------------------------ D906

nt_types::abi_struct! {
    #[layout(size = 0x60, x86 = 0x48, no_padding)]
    /// `basic_ios<wchar_t>` (`wios`, D906): `ios_base`, then these, with a
    /// `wchar_t` fill character.
    #[repr(C)]
    pub struct WBasicIos {
        pub base: IosBase = 0 | 0,
        pub mystrbuf: Ptr = 0x48 | 0x38,
        pub tiestr: Ptr = 0x50 | 0x3C,
        pub fillch: u16 = 0x58 | 0x40,
        /// The tail to the class's size.
        pub _pad0: [u16; 3] = 0x5A | 0x42,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x40, x86 = 0x34, no_padding)]
    /// `codecvt<wchar_t, char, _Mbstatet>` (`xlocale`, D906): `facet`, then
    /// `_Cvt`.
    #[repr(C)]
    pub struct CodecvtW {
        pub facet: Facet = 0 | 0,
        pub cvt: Cvtvec = 0x10 | 8,
        /// The tail to the class's size.
        pub _pad0: [u8; pick(4, 0)] = 0x3C | 0x34,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `_Collvec` (`xlocinfo.h`, D906): the collation code page and the
    /// `LC_COLLATE` locale name (a `_wcsdup` copy, NULL for "C").
    #[repr(C)]
    pub struct Collvec {
        pub page: u32 = 0 | 0,
        /// The hole before `_LocaleName`.
        pub _pad0: [u8; pick(4, 0)] = 4 | 4,
        pub localename: Ptr = 8 | 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `exception_ptr` (`exception`, D906): the layout of
    /// `shared_ptr<const EXCEPTION_RECORD>`: the record, then the block
    /// that owns it.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct ExceptionPtr {
        pub ptr: Ptr = 0 | 0,
        pub rep: Ptr = 8 | 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x18, x86 = 0xC, no_padding)]
    /// `Concurrency::details::_Threadpool_chore` (`ppltaskscheduler.h`,
    /// D911): the thread-pool work object, then the callback (`void
    /// (__cdecl *)(void *)`) and its data. The order is inferred from the
    /// STL's `taskscheduler.cpp` and its constructor's member list.
    #[repr(C)]
    pub struct ThreadpoolChore {
        pub work: Ptr = 0 | 0,
        pub callback: Ptr = 8 | 4,
        pub data: Ptr = 0x10 | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `Concurrency::task_continuation_context` (`ppltasks.h`, D911):
    /// `_ContextCallback`'s one member (the `IContextCallback` pointer or
    /// the deferred-capture marker, a union), then `_M_RunInline`.
    #[repr(C)]
    pub struct ContextCallback {
        pub context: Ptr = 0 | 0,
        pub run_inline: u8 = 8 | 4,
        /// The tail to the class's size.
        pub _pad0: [u8; pick(7, 3)] = 9 | 5,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x40, x86 = 0x28, no_padding)]
    /// `std::function` (`functional`'s `_Func_class`, D911): seven pointers
    /// of local storage, then the `_Func_base *` implementation (null when
    /// empty; the storage's own address when the callable is stored
    /// locally). `_Small_object_num_ptrs` is 8 on x64 (`typeinfo`).
    #[repr(C)]
    pub struct StdFunction {
        pub storage: [Ptr; pick(7, 9)] = 0 | 0,
        pub impl_: Ptr = 0x38 | 0x24,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x20, x86 = 0x10, no_padding)]
    /// `regex_error` (`regex`, D906): `runtime_error`, then `_Err`.
    #[repr(C)]
    pub struct RegexError {
        pub exception: Exception = 0 | 0,
        pub err: i32 = 0x18 | 0xC,
        /// The tail to the class's size.
        pub _pad0: [u8; pick(4, 0)] = 0x1C | 0x10,
    }
}
