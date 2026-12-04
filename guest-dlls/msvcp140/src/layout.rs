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
//! held before step 7 unit E8.

use core::mem::offset_of;

use crt::abi::{MbState, StdExceptionData};
use guest_common::field;
use guest_common::ptr::GuestPtr;

/// `ios_base` (`xiosbase`).
#[repr(C)]
pub struct IosBase {
    pub vfptr: u64,
    pub stdstr: u64,
    pub mystate: i32,
    pub except: i32,
    pub fmtfl: i32,
    /// The hole before `_Prec`.
    pub _pad0: u32,
    pub prec: i64,
    pub wide: i64,
    pub arr: u64,
    pub calls: u64,
    pub ploc: u64,
}

nt_types::assert_layout!(IosBase, size = 0x48, no_padding, {
    vfptr: 0,
    stdstr: 0x08,
    mystate: 0x10,
    except: 0x14,
    fmtfl: 0x18,
    _pad0: 0x1C,
    prec: 0x20,
    wide: 0x28,
    arr: 0x30,
    calls: 0x38,
    ploc: 0x40,
});

/// `basic_ios<char>` (`ios`): `ios_base`, then these.
#[repr(C)]
pub struct BasicIos {
    pub base: IosBase,
    pub mystrbuf: u64,
    pub tiestr: u64,
    pub fillch: u8,
    /// The tail to the class's size.
    pub _pad0: [u8; 7],
}

nt_types::assert_layout!(BasicIos, size = 0x60, no_padding, {
    base: 0,
    mystrbuf: 0x48,
    tiestr: 0x50,
    fillch: 0x58,
    _pad0: 0x59,
});

/// `ios_base::_Iosarray` (`xiosbase`): a node of the `iword`/`pword` list.
/// Only `_Next` is read here; `_Lo` and `_Vp` are the header's.
#[repr(C)]
pub struct Iosarray {
    pub next: u64,
    pub index: i32,
    pub lo: i32,
    pub vp: u64,
}

nt_types::assert_layout!(Iosarray, size = 0x18, no_padding, { next: 0, index: 8, lo: 0xC, vp: 0x10 });

/// `ios_base::_Fnarray` (`xiosbase`): a node of the callback list.
#[repr(C)]
pub struct Fnarray {
    pub next: u64,
    pub index: i32,
    /// The hole before `_Pfn`.
    pub _pad0: u32,
    pub pfn: u64,
}

nt_types::assert_layout!(Fnarray, size = 0x18, no_padding, { next: 0, index: 8, _pad0: 0xC, pfn: 0x10 });

/// `basic_streambuf<char>` (`streambuf`). The `_IG*`/`_IP*` members point
/// at the get and put pointers and counts, which a derived class may move.
#[repr(C)]
pub struct Streambuf {
    pub vfptr: u64,
    pub gfirst: u64,
    pub pfirst: u64,
    /// `char **`.
    pub igfirst: u64,
    pub ipfirst: u64,
    pub gnext: u64,
    pub pnext: u64,
    pub ignext: u64,
    pub ipnext: u64,
    pub gcount: i32,
    pub pcount: i32,
    /// `int *`.
    pub igcount: u64,
    pub ipcount: u64,
    pub plocale: u64,
}

nt_types::assert_layout!(Streambuf, size = 0x68, no_padding, {
    vfptr: 0,
    gfirst: 0x08,
    pfirst: 0x10,
    igfirst: 0x18,
    ipfirst: 0x20,
    gnext: 0x28,
    pnext: 0x30,
    ignext: 0x38,
    ipnext: 0x40,
    gcount: 0x48,
    pcount: 0x4C,
    igcount: 0x50,
    ipcount: 0x58,
    plocale: 0x60,
});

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

/// `basic_filebuf<char>` (`__msvc_filebuf.hpp`): `basic_streambuf`, then
/// these.
#[repr(C)]
pub struct Filebuf {
    pub sb: Streambuf,
    pub pcvt: u64,
    pub mychar: u8,
    /// `bool _Wrotesome`.
    pub wrotesome: u8,
    /// The hole before `_State`.
    pub _pad0: [u8; 2],
    pub state: MbState,
    /// `bool _Closef`.
    pub closef: u8,
    /// The hole before `_Myfile`.
    pub _pad1: [u8; 3],
    pub myfile: u64,
    pub set_eback: u64,
    pub set_egptr: u64,
}

nt_types::assert_layout!(Filebuf, size = 0x98, no_padding, {
    sb: 0,
    pcvt: 0x68,
    mychar: 0x70,
    wrotesome: 0x71,
    _pad0: 0x72,
    state: 0x74,
    closef: 0x7C,
    _pad1: 0x7D,
    myfile: 0x80,
    set_eback: 0x88,
    set_egptr: 0x90,
});

// The streams (`vtordisp(2)`): Rust has no virtual bases, so each is laid
// out by hand: the class's own part (its vbptr first), the vtordisp in the
// 4 bytes before the virtual base, then `basic_ios` where the class's own
// layout puts it. A derived class (a program's inlined `ofstream`) places
// the virtual base elsewhere, so code finds it through the vbptr
// ([`vbase`]) and its vtordisp through [`vtordisp`].

/// `basic_ostream<char>`'s own part: its vbptr.
#[repr(C)]
pub struct OstreamPart {
    pub vbptr: u64,
}

nt_types::assert_layout!(OstreamPart, size = 8, no_padding, { vbptr: 0 });

/// `basic_istream<char>`'s own part: its vbptr and `_Chcount`.
#[repr(C)]
pub struct IstreamPart {
    pub vbptr: u64,
    pub chcount: i64,
}

nt_types::assert_layout!(IstreamPart, size = 0x10, no_padding, { vbptr: 0, chcount: 8 });

/// `basic_ostream<char>` (`__msvc_ostream.hpp`).
#[repr(C)]
pub struct Ostream {
    pub part: OstreamPart,
    /// The hole before the vtordisp.
    pub _pad0: u32,
    pub vtordisp: i32,
    pub ios: BasicIos,
}

nt_types::assert_layout!(Ostream, size = 0x70, no_padding, { part: 0, _pad0: 8, vtordisp: 0xC, ios: 0x10 });

/// `basic_istream<char>` (`istream`).
#[repr(C)]
pub struct Istream {
    pub part: IstreamPart,
    /// The hole before the vtordisp.
    pub _pad0: u32,
    pub vtordisp: i32,
    pub ios: BasicIos,
}

nt_types::assert_layout!(Istream, size = 0x78, no_padding, { part: 0, _pad0: 0x10, vtordisp: 0x14, ios: 0x18 });

/// `basic_iostream<char>` (`istream`): the `basic_istream` part, the
/// `basic_ostream` part, then the shared virtual base.
#[repr(C)]
pub struct Iostream {
    pub is: IstreamPart,
    pub os: OstreamPart,
    /// The hole before the vtordisp.
    pub _pad0: u32,
    pub vtordisp: i32,
    pub ios: BasicIos,
}

nt_types::assert_layout!(Iostream, size = 0x80, no_padding, {
    is: 0,
    os: 0x10,
    _pad0: 0x18,
    vtordisp: 0x1C,
    ios: 0x20,
});

/// The vtordisp's distance before the virtual base, in every stream class.
const VTORDISP_BEFORE_VBASE: u64 = 4;
const _: () = {
    assert!(offset_of!(Ostream, ios) - offset_of!(Ostream, vtordisp) == VTORDISP_BEFORE_VBASE as usize);
    assert!(offset_of!(Istream, ios) - offset_of!(Istream, vtordisp) == VTORDISP_BEFORE_VBASE as usize);
    assert!(offset_of!(Iostream, ios) - offset_of!(Iostream, vtordisp) == VTORDISP_BEFORE_VBASE as usize);
};

/// A virtual base table (`docs/abi.md`): the vbptr's offset in its class
/// (0), then the virtual base's offset from the vbptr.
#[repr(C)]
pub struct VbTable {
    pub vbptr_offset: i32,
    pub vbase_offset: i32,
}

nt_types::assert_layout!(VbTable, size = 8, no_padding, { vbptr_offset: 0, vbase_offset: 4 });

/// `fpos<_Mbstatet>` (`iosfwd`).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Fpos {
    pub myoff: i64,
    pub fpos: i64,
    pub state: MbState,
}

nt_types::assert_layout!(Fpos, size = 0x18, no_padding, { myoff: 0, fpos: 8, state: 0x10 });

/// `locale` (`xlocale`): two empty bases ("TRANSITION, ABI"), then `_Ptr`.
#[repr(C)]
pub struct Locale {
    /// The empty bases' bytes; written zero.
    pub bases: u64,
    pub ptr: u64,
}

nt_types::assert_layout!(Locale, size = 0x10, no_padding, { bases: 0, ptr: 8 });

/// `locale::facet` (`xlocale`, `xfacet`).
#[repr(C)]
pub struct Facet {
    pub vfptr: u64,
    pub myrefs: u32,
    /// The tail to the class's size.
    pub _pad0: u32,
}

nt_types::assert_layout!(Facet, size = 0x10, no_padding, { vfptr: 0, myrefs: 8, _pad0: 0xC });

/// `_Yarn<char>` (`xlocinfo`): the pointer, then the empty string's NUL.
#[repr(C)]
pub struct Yarn {
    pub myptr: u64,
    pub nul: u8,
    /// The tail to the class's size.
    pub _pad0: [u8; 7],
}

nt_types::assert_layout!(Yarn, size = 0x10, no_padding, { myptr: 0, nul: 8, _pad0: 9 });

/// `locale::_Locimp` (`xlocale`): `facet`, then these.
#[repr(C)]
pub struct Locimp {
    pub facet: Facet,
    pub facetvec: u64,
    pub facetcount: u64,
    pub catmask: i32,
    /// `bool _Xparent`.
    pub xparent: u8,
    /// The hole before `_Name`.
    pub _pad0: [u8; 3],
    pub name: Yarn,
}

nt_types::assert_layout!(Locimp, size = 0x38, no_padding, {
    facet: 0,
    facetvec: 0x10,
    facetcount: 0x18,
    catmask: 0x20,
    xparent: 0x24,
    _pad0: 0x25,
    name: 0x28,
});
const _: () = assert!(offset_of!(Locimp, name) + offset_of!(Yarn, nul) == 0x30);

/// `_Lockit` (`yvals.h`).
#[repr(C)]
pub struct Lockit {
    pub locktype: i32,
}

nt_types::assert_layout!(Lockit, size = 4, no_padding, { locktype: 0 });

/// `std::exception` (`vcruntime_exception.h`, D165): the vfptr, then
/// `__std_exception_data`, which vcruntime140's `__std_exception_copy` and
/// `__std_exception_destroy` take.
#[repr(C)]
pub struct Exception {
    pub vfptr: u64,
    pub data: StdExceptionData,
}

nt_types::assert_layout!(Exception, size = 0x18, no_padding, { vfptr: 0, data: 8 });
const _: () = assert!(offset_of!(Exception, data) + offset_of!(StdExceptionData, what) == 8);

/// `error_code` and `error_condition` (`system_error`): `{int _Myval;
/// const error_category *_Mycat}`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ErrorCode {
    pub myval: i32,
    /// The hole before `_Mycat`.
    pub _pad0: u32,
    pub mycat: u64,
}

nt_types::assert_layout!(ErrorCode, size = 0x10, no_padding, { myval: 0, _pad0: 4, mycat: 8 });

/// `system_error` and `ios_base::failure` (`system_error`, `xiosbase`):
/// `exception`, then `_System_error::_Mycode`.
#[repr(C)]
pub struct SystemError {
    pub exception: Exception,
    pub code: ErrorCode,
}

nt_types::assert_layout!(SystemError, size = 0x28, no_padding, { exception: 0, code: 0x18 });
const _: () = assert!(offset_of!(SystemError, code) + offset_of!(ErrorCode, mycat) == 0x20);

/// `error_category` (`system_error`).
#[repr(C)]
pub struct ErrorCategory {
    pub vfptr: u64,
    /// Generic 3, iostream 5.
    pub addr: u64,
}

nt_types::assert_layout!(ErrorCategory, size = 0x10, no_padding, { vfptr: 0, addr: 8 });

/// `std::string` (`xstring`'s `_String_val`): the 16-byte buffer or the
/// pointer (`_Bx`), the size and the capacity.
#[repr(C)]
pub struct StdString {
    pub bx: [u8; 16],
    pub mysize: u64,
    pub myres: u64,
}

nt_types::assert_layout!(StdString, size = 0x20, no_padding, { bx: 0, mysize: 0x10, myres: 0x18 });

/// `_Smanip<streamsize>` (`iomanip`).
#[repr(C)]
pub struct Smanip {
    pub pfun: u64,
    pub manarg: i64,
}

nt_types::assert_layout!(Smanip, size = 0x10, no_padding, { pfun: 0, manarg: 8 });

/// `_Thrd_t` (`__msvc_threads_core.hpp`).
#[repr(C)]
pub struct Thrd {
    pub hnd: u64,
    pub id: u32,
    /// The tail to the struct's size.
    pub _pad0: u32,
}

nt_types::assert_layout!(Thrd, size = 0x10, no_padding, { hnd: 0, id: 8, _pad0: 0xC });

/// `_Stl_critical_section` in its `_Cs_storage` (`__msvc_threads_core.hpp`):
/// 64 bytes, of which only the SRW lock is used.
#[repr(C)]
pub struct CsStorage {
    /// "TRANSITION, ABI: was the vptr".
    pub unused: u64,
    pub srw_lock: u64,
    /// The rest of `_Cs_storage`.
    pub _rest: [u64; 6],
}

nt_types::assert_layout!(CsStorage, size = 64, no_padding, { unused: 0, srw_lock: 8, _rest: 0x10 });

/// `_Mtx_internal_imp_t` (`__msvc_threads_core.hpp`).
#[repr(C)]
pub struct Mtx {
    pub type_: i32,
    /// The hole before the storage.
    pub _pad0: u32,
    pub cs: CsStorage,
    /// -1 when free.
    pub thread_id: i32,
    pub count: i32,
}

nt_types::assert_layout!(Mtx, size = 0x50, no_padding, { type_: 0, _pad0: 4, cs: 8, thread_id: 0x48, count: 0x4C });
const _: () = assert!(offset_of!(Mtx, cs) + offset_of!(CsStorage, srw_lock) == 0x10);

/// Virtual function `slot` of the object at `this` (its vfptr is at 0).
pub fn vfn(this: u64, slot: impl Into<usize>) -> u64 {
    let vftable = GuestPtr::<u64>::new(GuestPtr::<u64>::new(this).read());
    vftable.add(slot.into()).read()
}

/// The virtual base of a stream object at `this` (its vbptr is at 0).
pub fn vbase(this: u64) -> u64 {
    let vbtable = GuestPtr::<VbTable>::new(GuestPtr::<u64>::new(this).read());
    this.wrapping_add(field!(vbtable, VbTable.vbase_offset).read() as i64 as u64)
}

/// The vtordisp of the virtual base at `vb`: the 4 bytes before it, in
/// every stream class (asserted above).
pub fn vtordisp(vb: u64) -> GuestPtr<i32> {
    GuestPtr::new(vb.wrapping_sub(VTORDISP_BEFORE_VBASE))
}
