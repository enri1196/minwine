//! The C runtime's public structures as `#[repr(C)]` types (D688 rule 5:
//! CRT structures live here, NT and Win32 ones in `nt_types::abi`): what
//! ucrtbase and msvcrt hand to programs or read from them, on x64 and, where
//! a pointer or its alignment makes a difference, on x86 (D1132).
//!
//! Each size and offset is a literal from the CRT header (`corecrt_*.h`,
//! `stdio.h` of the msvcrt SDK), cross-checked against the offsets the DLLs
//! use today (named at each struct). Those DLLs still spell the layouts by
//! hand, except guest-common's `lconv` writer: each copy goes in the commit
//! that types its user (the audit's units E2 to E7), not here.
//!
//! Padding (D688 rule 10): an x64 hole is a named field (`_pad*`), zero,
//! and each struct asserts that its fields add up to its size, so a
//! whole-struct write stores no unspecified bytes.
//!
//! The asserts are this module's own [`assert_layout!`] and the types
//! have no `Plain` codec: the guest DLLs reach them through guest-common's
//! `GuestPtr`, which needs only their `#[repr(C)]` layout. The C++ EH
//! tables, which `cxxeh` reads from images as a format, have this module's
//! [`Decode`] instead. (This crate depends on `nt-types` only for the
//! Windows structures it reads, such as `TIME_ZONE_INFORMATION`, §G 8.)

use nt_types::{Ptr, pick};

pub use crate::calendar::Tm;

/// The size of the field `field` returns, for [`assert_layout!`]'s padding
/// check: the closure is never called, it only names the field's type.
const fn field_size<T, F>(_field: fn(T) -> F) -> usize {
    core::mem::size_of::<F>()
}

/// `assert_layout!(Struct, size = N, { field: offset, ... })`: compile-time
/// asserts of the size and of every field's offset, against literals
/// written from the header, and that the listed fields add up to the size
/// (no implicit padding, no field left out). `size = N | M` and
/// `field: x64 | x86` give the two layouts of a structure that has both.
macro_rules! assert_layout {
    ($s:ty, size = $size:literal $(| $size32:literal)?, { $($f:ident: $off:literal $(| $off32:literal)?),+ $(,)? }) => {
        const _: () = {
            const SIZE: usize = assert_layout!(@pick $size $($size32)?);
            assert!(::core::mem::size_of::<$s>() == SIZE, concat!("the size of ", stringify!($s)));
            $(
                assert!(
                    ::core::mem::offset_of!($s, $f) == assert_layout!(@pick $off $($off32)?),
                    concat!("the offset of ", stringify!($s), ".", stringify!($f)),
                );
            )+
            assert!(
                0 $(+ field_size(|s: $s| s.$f))+ == SIZE,
                concat!(stringify!($s), " has implicit padding, or a field is not listed"),
            );
        };
    };
    (@pick $x64:literal) => { $x64 };
    (@pick $x64:literal $x86:literal) => { pick($x64, $x86) };
}

/// msvcrt's `FILE` (`struct _iobuf`, the msvcrt SDK's `stdio.h`; UCRT's
/// `FILE` is opaque). Checked against msvcrt `stdio.rs`'s former `field`
/// offsets (`PTR` 0, `CNT` 8, `BASE` 16, `FLAG` 24, `FILE` 28, `CHARBUF`
/// 32, `BUFSIZ` 36, `SIZE` 48), which reads and writes `_iob` and its heap
/// streams through this struct now (step 7 unit E6).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Iobuf {
    pub ptr: Ptr,
    pub cnt: i32,
    /// The hole before `_base` on x64; zero.
    pub _pad0: [u32; pick(1, 0)],
    pub base: Ptr,
    pub flag: i32,
    pub file: i32,
    pub charbuf: i32,
    pub bufsiz: i32,
    pub tmpfname: Ptr,
}

assert_layout!(Iobuf, size = 48 | 32, {
    ptr: 0, cnt: 8 | 4, _pad0: 12 | 8, base: 16 | 8, flag: 24 | 12, file: 28 | 16, charbuf: 32 | 20, bufsiz: 36 | 24,
    tmpfname: 40 | 28,
});

/// `struct _stat64` (`sys/stat.h`). Checked against `crate::fileinfo::stat`'s
/// former offsets (0, 6, 8, 16, 24, 32, 40, 48; `LEN` 56) and msvcrt
/// `lowio.rs` `stat`'s copy of them (with `INO` 4), with which ucrtbase
/// `files.rs` and msvcrt `files.rs`/`lowio.rs` filled it before writing
/// this struct (step 7 units E2 and E3); both DLLs zero the 56 bytes first,
/// so the holes are zero.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stat64 {
    pub dev: u32,
    pub ino: u16,
    pub mode: u16,
    pub nlink: i16,
    pub uid: i16,
    pub gid: i16,
    /// The hole before `st_rdev`; zero.
    pub _pad0: u16,
    pub rdev: u32,
    /// The hole before `st_size`; zero.
    pub _pad1: u32,
    pub size: i64,
    pub atime: i64,
    pub mtime: i64,
    pub ctime: i64,
}

assert_layout!(Stat64, size = 56, {
    dev: 0, ino: 4, mode: 6, nlink: 8, uid: 10, gid: 12, _pad0: 14, rdev: 16, _pad1: 20,
    size: 24, atime: 32, mtime: 40, ctime: 48,
});

/// `struct _stat64i32` (`sys/stat.h`): `_stat64` with a 32-bit `st_size`.
/// Checked against ucrtbase `fsops.rs` `_wstat64i32`'s former `S32_SIZE`
/// 20, `S32_ATIME` 24 and `S32_LEN` 48 (the first 20 bytes copied from a
/// `_stat64`), which writes it through this struct now.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stat64i32 {
    pub dev: u32,
    pub ino: u16,
    pub mode: u16,
    pub nlink: i16,
    pub uid: i16,
    pub gid: i16,
    /// The hole before `st_rdev`; zero.
    pub _pad0: u16,
    pub rdev: u32,
    pub size: i32,
    pub atime: i64,
    pub mtime: i64,
    pub ctime: i64,
}

assert_layout!(Stat64i32, size = 48, {
    dev: 0, ino: 4, mode: 6, nlink: 8, uid: 10, gid: 12, _pad0: 14, rdev: 16, size: 20,
    atime: 24, mtime: 32, ctime: 40,
});

/// `struct _finddata64i32_t` (`corecrt_io.h`). Checked against ucrtbase
/// `fsops.rs`'s former `FD_CREATE` 8, `FD_ACCESS` 16, `FD_WRITE` 24,
/// `FD_SIZE` 32, `FD_NAME` 36 and `FD_NAME_LEN` 260. Its `fill` writes each
/// field but neither the hole at 4 nor the name past its NUL, so it writes
/// this struct field by field (rule 10's partial writes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finddata64i32 {
    pub attrib: u32,
    /// The hole before `time_create`.
    pub _pad0: u32,
    pub time_create: i64,
    pub time_access: i64,
    pub time_write: i64,
    /// `_fsize_t`, 32 bits.
    pub size: u32,
    /// `_MAX_PATH` bytes, NUL-terminated.
    pub name: [u8; 260],
}

assert_layout!(Finddata64i32, size = 296, {
    attrib: 0, _pad0: 4, time_create: 8, time_access: 16, time_write: 24, size: 32, name: 36,
});

/// `mbstate_t` (`_Mbstatet`, `corecrt.h`). Checked against ucrtbase
/// `locale.rs` `load_pending`/`store_pending`'s former offsets (`_Wchar` 0,
/// `_Byte` 4, `_State` 6), which use this struct now (step 7 unit E7).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MbState {
    pub wchar: u32,
    pub byte: u16,
    pub state: u16,
}

assert_layout!(MbState, size = 8, { wchar: 0, byte: 4, state: 6 });

/// `fenv_t` (`fenv.h`). Checked against ucrtbase `fp_control.rs`
/// `store_environment` and `fesetenv`'s former two `u32`s at 0 and 4,
/// which use this struct now (step 7 unit E7).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FEnv {
    pub fe_ctl: u32,
    pub fe_stat: u32,
}

assert_layout!(FEnv, size = 8, { fe_ctl: 0, fe_stat: 4 });

/// `_onexit_table_t` (`corecrt_startup.h`). Checked against ucrtbase
/// `startup.rs` `_initialize_onexit_table`, `_register_onexit_function`
/// and `_execute_onexit_table`'s former offsets (0, 8, 16), which use this
/// struct now (step 7 unit E7), as do its `EXE_ATEXIT` and
/// `EXE_QUICK_EXIT` tables' sizes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OnexitTable {
    pub first: Ptr,
    pub last: Ptr,
    pub end: Ptr,
}

assert_layout!(OnexitTable, size = 24 | 12, { first: 0, last: 8 | 4, end: 16 | 8 });

/// `struct __utimbuf64` (`sys/utime.h`). Checked against ucrtbase
/// `files.rs` `_futime64` and msvcrt `files.rs` `_utime64` (0, 8), which
/// read it through this struct now.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Utimbuf64 {
    pub actime: i64,
    pub modtime: i64,
}

assert_layout!(Utimbuf64, size = 16, { actime: 0, modtime: 8 });

/// `struct _stat32i64` (`sys/stat.h`): `_stat64` with 32-bit times. ucrtbase
/// `fsops.rs` `_stat32i64` writes it whole (D892).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stat32i64 {
    pub dev: u32,
    pub ino: u16,
    pub mode: u16,
    pub nlink: i16,
    pub uid: i16,
    pub gid: i16,
    /// The hole before `st_rdev`; zero.
    pub _pad0: u16,
    pub rdev: u32,
    /// The hole before `st_size`; zero.
    pub _pad1: u32,
    pub size: i64,
    pub atime: i32,
    pub mtime: i32,
    pub ctime: i32,
    /// The tail to the 8-byte alignment; zero.
    pub _pad2: u32,
}

assert_layout!(Stat32i64, size = 48, {
    dev: 0, ino: 4, mode: 6, nlink: 8, uid: 10, gid: 12, _pad0: 14, rdev: 16, _pad1: 20,
    size: 24, atime: 32, mtime: 36, ctime: 40, _pad2: 44,
});

/// `struct __timeb64` (`sys/timeb.h`): `time`, `millitm`, `timezone` (minutes
/// west of UTC), `dstflag`. ucrtbase `time.rs` `_ftime64` writes it whole
/// (D892).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timeb64 {
    pub time: i64,
    pub millitm: u16,
    pub timezone: i16,
    pub dstflag: i16,
    /// The tail to the 8-byte alignment; zero.
    pub _pad0: u16,
}

assert_layout!(Timeb64, size = 16, { time: 0, millitm: 8, timezone: 10, dstflag: 12, _pad0: 14 });

// D893: the 32-bit-time and wide layouts of slice 3 group 2, from the CRT
// headers (`sys/stat.h`, `sys/timeb.h`, `sys/utime.h`, `corecrt_io.h`,
// `corecrt_wio.h`, `direct.h`, `time.h`). ucrtbase writes each whole,
// except the `_finddata*` families, which `fsops.rs` writes field by field
// as it writes [`Finddata64i32`].

/// `struct _stat32` (`sys/stat.h`): 32-bit times and a 32-bit `st_size`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stat32 {
    pub dev: u32,
    pub ino: u16,
    pub mode: u16,
    pub nlink: i16,
    pub uid: i16,
    pub gid: i16,
    /// The hole before `st_rdev`; zero.
    pub _pad0: u16,
    pub rdev: u32,
    pub size: i32,
    pub atime: i32,
    pub mtime: i32,
    pub ctime: i32,
}

assert_layout!(Stat32, size = 36, {
    dev: 0, ino: 4, mode: 6, nlink: 8, uid: 10, gid: 12, _pad0: 14, rdev: 16, size: 20,
    atime: 24, mtime: 28, ctime: 32,
});

/// `struct __timeb32` (`sys/timeb.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timeb32 {
    pub time: i32,
    pub millitm: u16,
    pub timezone: i16,
    pub dstflag: i16,
    /// The tail to the 4-byte alignment; zero.
    pub _pad0: u16,
}

assert_layout!(Timeb32, size = 12, { time: 0, millitm: 4, timezone: 6, dstflag: 8, _pad0: 10 });

/// `struct __utimbuf32` (`sys/utime.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Utimbuf32 {
    pub actime: i32,
    pub modtime: i32,
}

assert_layout!(Utimbuf32, size = 8, { actime: 0, modtime: 4 });

/// `struct _timespec64` (`time.h`): `tv_sec`, then a `long` `tv_nsec`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timespec64 {
    pub sec: i64,
    pub nsec: i32,
    /// The tail to the 8-byte alignment; zero.
    pub _pad0: u32,
}

assert_layout!(Timespec64, size = 16, { sec: 0, nsec: 8, _pad0: 12 });

/// `struct _timespec32` (`time.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timespec32 {
    pub sec: i32,
    pub nsec: i32,
}

assert_layout!(Timespec32, size = 8, { sec: 0, nsec: 4 });

/// `struct _diskfree_t` (`direct.h`): four `unsigned`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Diskfree {
    pub total_clusters: u32,
    pub avail_clusters: u32,
    pub sectors_per_cluster: u32,
    pub bytes_per_sector: u32,
}

assert_layout!(Diskfree, size = 16, {
    total_clusters: 0, avail_clusters: 4, sectors_per_cluster: 8, bytes_per_sector: 12,
});

/// `struct _finddata32_t` (`corecrt_io.h`): 32-bit times and size.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finddata32 {
    pub attrib: u32,
    pub time_create: i32,
    pub time_access: i32,
    pub time_write: i32,
    pub size: u32,
    pub name: [u8; 260],
}

assert_layout!(Finddata32, size = 280, {
    attrib: 0, time_create: 4, time_access: 8, time_write: 12, size: 16, name: 20,
});

/// `struct _finddata32i64_t` (`corecrt_io.h`): 32-bit times, 64-bit size.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finddata32i64 {
    pub attrib: u32,
    pub time_create: i32,
    pub time_access: i32,
    pub time_write: i32,
    pub size: i64,
    pub name: [u8; 260],
    /// The tail to the 8-byte alignment; never written.
    pub _pad0: [u8; 4],
}

assert_layout!(Finddata32i64, size = 288, {
    attrib: 0, time_create: 4, time_access: 8, time_write: 12, size: 16, name: 24, _pad0: 284,
});

/// `struct __finddata64_t` (`corecrt_io.h`): 64-bit times and size.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finddata64 {
    pub attrib: u32,
    /// The hole before `time_create`; never written.
    pub _pad0: u32,
    pub time_create: i64,
    pub time_access: i64,
    pub time_write: i64,
    pub size: i64,
    pub name: [u8; 260],
    /// The tail to the 8-byte alignment; never written.
    pub _pad1: [u8; 4],
}

assert_layout!(Finddata64, size = 304, {
    attrib: 0, _pad0: 4, time_create: 8, time_access: 16, time_write: 24, size: 32, name: 40, _pad1: 300,
});

/// `struct _wfinddata32_t` (`corecrt_wio.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wfinddata32 {
    pub attrib: u32,
    pub time_create: i32,
    pub time_access: i32,
    pub time_write: i32,
    pub size: u32,
    pub name: [u16; 260],
}

assert_layout!(Wfinddata32, size = 540, {
    attrib: 0, time_create: 4, time_access: 8, time_write: 12, size: 16, name: 20,
});

/// `struct _wfinddata32i64_t` (`corecrt_wio.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wfinddata32i64 {
    pub attrib: u32,
    pub time_create: i32,
    pub time_access: i32,
    pub time_write: i32,
    pub size: i64,
    pub name: [u16; 260],
}

assert_layout!(Wfinddata32i64, size = 544, {
    attrib: 0, time_create: 4, time_access: 8, time_write: 12, size: 16, name: 24,
});

/// `struct _wfinddata64_t` (`corecrt_wio.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wfinddata64 {
    pub attrib: u32,
    /// The hole before `time_create`; never written.
    pub _pad0: u32,
    pub time_create: i64,
    pub time_access: i64,
    pub time_write: i64,
    pub size: i64,
    pub name: [u16; 260],
}

assert_layout!(Wfinddata64, size = 560, {
    attrib: 0, _pad0: 4, time_create: 8, time_access: 16, time_write: 24, size: 32, name: 40,
});

/// `struct _wfinddata64i32_t` (`corecrt_wio.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wfinddata64i32 {
    pub attrib: u32,
    /// The hole before `time_create`; never written.
    pub _pad0: u32,
    pub time_create: i64,
    pub time_access: i64,
    pub time_write: i64,
    pub size: u32,
    pub name: [u16; 260],
    /// The tail to the 8-byte alignment; never written.
    pub _pad1: [u8; 4],
}

assert_layout!(Wfinddata64i32, size = 560, {
    attrib: 0, _pad0: 4, time_create: 8, time_access: 16, time_write: 24, size: 32, name: 36, _pad1: 556,
});

/// minwine's `_locale_t` block (D892), one process-heap block that
/// `_create_locale` returns and `_free_locale` frees:
/// - `locinfo`, `mbcinfo`: `__crt_locale_pointers` (`corecrt.h`), what a
///   `_locale_t` points to. `locinfo` points at `pctype` below; `mbcinfo` is
///   NULL (no header inline function reads it);
/// - `pctype`, `mb_cur_max`, `lc_codepage`: `__crt_locale_data_public`
///   (`corecrt.h`), the part of the locale data the SDK's inline ctype
///   functions (`_chvalidchk_l`, `_ischartype_l`) read: the `__pctype_func`
///   table of the `LC_CTYPE` code page, `MB_CUR_MAX` and the code page;
/// - `state`: minwine's five categories, a `crate::locale::State`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LocaleObject {
    pub locinfo: Ptr,
    pub mbcinfo: Ptr,
    pub pctype: Ptr,
    pub mb_cur_max: i32,
    pub lc_codepage: u32,
    pub state: u32,
    /// The tail to the 8-byte alignment on x64; zero.
    pub _pad0: [u32; pick(1, 0)],
}

assert_layout!(LocaleObject, size = 40 | 24, {
    locinfo: 0, mbcinfo: 8 | 4, pctype: 16 | 8, mb_cur_max: 24 | 12, lc_codepage: 28 | 16, state: 32 | 20,
    _pad0: 36 | 24,
});

/// `struct lconv` (`locale.h`), with the eight `wchar_t *` of the Windows 7
/// and later CRTs, msvcrt's included (D177):
/// - `narrow`: `decimal_point`, `thousands_sep`, `grouping`,
///   `int_curr_symbol`, `currency_symbol`, `mon_decimal_point`,
///   `mon_thousands_sep`, `mon_grouping`, `positive_sign`, `negative_sign`;
/// - `chars`: `int_frac_digits`, `frac_digits`, `p_cs_precedes`,
///   `p_sep_by_space`, `n_cs_precedes`, `n_sep_by_space`, `p_sign_posn`,
///   `n_sign_posn`;
/// - `wide`: `_W_decimal_point`, `_W_thousands_sep`, `_W_int_curr_symbol`,
///   `_W_currency_symbol`, `_W_mon_decimal_point`, `_W_mon_thousands_sep`,
///   `_W_positive_sign`, `_W_negative_sign`.
///
/// guest-common's `lconv` writes all 152 bytes (80 on x86) into each CRT's per-thread
/// block (ucrtbase's and msvcrt's `errno::Ptd::lconv`, an `Lconv`).
/// Today's offsets: that writer's 80 and 88.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lconv {
    pub narrow: [Ptr; 10],
    pub chars: [u8; 8],
    pub wide: [Ptr; 8],
}

assert_layout!(Lconv, size = 152 | 80, { narrow: 0, chars: 80 | 40, wide: 88 | 48 });
const _: () = assert!(core::mem::align_of::<Lconv>() == pick(8, 4));

/// `__std_exception_data` (`vcruntime_exception.h`): `const char *_What;
/// bool _DoFree;`. Today: vcruntime140 `std.rs` (`WHAT` 0, `DO_FREE` 8).
/// Its writers store the two fields and leave the hole untouched, so its
/// typed form stays field by field (rule 10's partial writes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StdExceptionData {
    pub what: Ptr,
    pub do_free: u8,
    /// The hole after `_DoFree`; never written.
    pub _pad0: [u8; pick(7, 3)],
}

assert_layout!(StdExceptionData, size = 16 | 8, { what: 0, do_free: 8 | 4, _pad0: 9 | 5 });

// minwine's own vcruntime layouts (D168, D690): the two vcruntime DLLs
// share them, and programs reach the thread block. The literals are D168's
// and `docs/abi.md`'s; today's code read them at the offsets named below.

/// vcruntime140's per-thread exception block (D168, D690): a 40-byte heap
/// block in its FLS slot (`unexpected` since D791, `unwinding` since
/// D796). `__current_exception()` returns its address and
/// `__current_exception_context()` that of `context`; vcruntime140_1 finds
/// `chain` through the first. Today: vcruntime140 `state.rs` (`BLOCK` 24,
/// `block() + 8`) and vcruntime-eh `eh.rs` (`b`, `b + 8`, `b + 16`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThreadExceptionBlock {
    /// The current exception's `EXCEPTION_RECORD *`.
    pub current: u64,
    /// Its `CONTEXT *`.
    pub context: u64,
    /// The newest [`CatchRecord`], 0 for none.
    pub chain: u64,
    /// The thread's `set_unexpected` handler (D791), 0 for none.
    pub unexpected: u64,
    /// How many frames' unwind actions are running on the thread for a
    /// thrown C++ exception (D796): `__uncaught_exceptions()`.
    pub unwinding: u64,
}

assert_layout!(ThreadExceptionBlock, size = 40, { current: 0, context: 8, chain: 16, unexpected: 24, unwinding: 32 });

/// The parameters of minwine's `STATUS_UNWIND_CONSOLIDATE` record,
/// `ExceptionInformation[0..14]` (D168, D690). `callback` is the one ntdll
/// calls (Windows' rule for parameter 0); the rest are vcruntime's. Today:
/// vcruntime-eh `eh.rs` `param` (0 to 13, `COUNT` 14) and the callback's
/// assembly (`root` at `ExceptionInformation + 8 * 4`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConsolidationParams {
    pub callback: u64,
    /// minwine's tag, with the format (3 or 4) in its low byte.
    pub tag: u64,
    /// The exception record caught.
    pub record: u64,
    /// The frame the unwind stops at.
    pub target: u64,
    /// The root frame funclets get in RDX.
    pub root: u64,
    pub funclet: u64,
    /// Where the catch object goes, 0 for none.
    pub slot: u64,
    /// The `CatchableType`, 0 for none.
    pub catchable: u64,
    pub adjectives: u64,
    /// The state while the catch runs (an `i32`, sign-extended).
    pub state: u64,
    /// The FH4 continuation, 0 for none.
    pub continuation: u64,
    /// The target's image base.
    pub image: u64,
    /// The exception's `CONTEXT *`.
    pub context: u64,
    pub format: u64,
}

assert_layout!(ConsolidationParams, size = 112, {
    callback: 0, tag: 8, record: 16, target: 24, root: 32, funclet: 40, slot: 48, catchable: 56,
    adjectives: 64, state: 72, continuation: 80, image: 88, context: 96, format: 104,
});

/// A catch record (D168, D690), in the consolidation callback's frame and
/// linked from [`ThreadExceptionBlock::chain`]. Today: `cxxeh::chain::field`
/// (0 to 56, `SIZE` 64), which now takes its offsets from this.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CatchRecord {
    pub next: u64,
    /// The `EstablisherFrame` the catch's unwind stopped at.
    pub target: u64,
    /// The state while the catch runs (an `i32`, sign-extended).
    pub state: u64,
    /// The exception record the catch handles.
    pub record: u64,
    /// The current exception and context before the catch.
    pub previous: u64,
    pub previous_context: u64,
    /// `cxxeh::chain::ACTIVE`, `UNWOUND`, or 0 once the catch returned.
    pub status: u64,
    /// The thrown object (0 for a structured exception).
    pub object: u64,
}

assert_layout!(CatchRecord, size = 64, {
    next: 0, target: 8, state: 16, record: 24, previous: 32, previous_context: 40, status: 48, object: 56,
});

/// `_FPIEEE_VALUE` (`fpieee.h`, x64): a 16-byte value union, then the
/// `OperandValid:1` and `Format:4` bit-fields in one word, 16-aligned (the
/// union's `_FP128` member), so 32 bytes. Checked against
/// `math::fpieee`'s former `VALUE_FLAGS` 16 and the 32-byte stride of
/// `OPERAND1` 16, `OPERAND2` 48 and `RESULT` 80.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FpieeeValue {
    /// The union: `Fp32Value` in the low 4 bytes, `Fp64Value` in the low 8.
    pub value: [u64; 2],
    /// `OperandValid` (bit 0) and `Format` (bits 1 to 4).
    pub flags: u32,
    /// The tail up to the 16-byte alignment; zero.
    pub _pad0: [u32; 3],
}

assert_layout!(FpieeeValue, size = 32, { value: 0, flags: 16, _pad0: 20 });

impl FpieeeValue {
    /// The `OperandValid` and `Format` word.
    pub const fn flags_of(valid: bool, format: u32) -> u32 {
        valid as u32 | (format << 1)
    }
}

/// `_FPIEEE_RECORD` (`fpieee.h`, x64): the `RoundingMode:2`,
/// `Precision:3` and `Operation:12` bit-fields in one word, the Cause,
/// Enable and Status `_FPIEEE_EXCEPTION_FLAGS` words, then Operand1,
/// Operand2 and Result. Checked against `math::fpieee`'s former
/// `RECORD_SIZE` 112, `OPERAND1` 16, `OPERAND2` 48, `RESULT` 80 and the
/// words at 0, 4, 8 and 12, which `record` and `except_record` built as
/// bytes; ucrtbase's `_fpieee_flt` and `_except1` hand it to the program
/// (the former `Record([u8; 112])` with `align(16)`).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FpieeeRecord {
    /// `RoundingMode` (bits 0 and 1), `Precision` (bits 2 to 4) and
    /// `Operation` (bits 5 to 16).
    pub mode: u32,
    pub cause: u32,
    pub enable: u32,
    pub status: u32,
    pub operand1: FpieeeValue,
    pub operand2: FpieeeValue,
    pub result: FpieeeValue,
}

assert_layout!(FpieeeRecord, size = 112, {
    mode: 0, cause: 4, enable: 8, status: 12, operand1: 16, operand2: 48, result: 80,
});

impl FpieeeRecord {
    /// The `RoundingMode`, `Precision` and `Operation` word.
    pub const fn mode_of(rounding: u32, precision: u32, operation: u32) -> u32 {
        rounding | (precision << 2) | (operation << 5)
    }
}

// The MSVC C++ EH tables (`ehdata.h`, x64): image data the compiler emits
// and `cxxeh` reads through its `Mem` as a format (D688 rule 12): each
// table is read whole with a bounded read, then decoded with
// [`Decode::read_from`], after the engine has checked that its bytes lie in
// the image. Every `p*`/`disp*` field is an RVA of that image (`int` in
// `ehdata.h`, read as `u32` as the engine checks it); the counts and states
// keep the signedness the engine reads them with. None has padding.

/// A table decoded from little-endian bytes: the read half of `nt_types`'
/// `Plain`, which this crate cannot use (it does not depend on
/// `nt-types`). Each field is decoded at its `offset_of!`.
pub trait Decode: Copy {
    /// The bytes the table occupies (`size_of::<Self>()`).
    const SIZE: usize;

    /// The table in the first [`SIZE`](Self::SIZE) bytes of `bytes`;
    /// `None` if there are fewer.
    fn read_from(bytes: &[u8]) -> Option<Self>;
}

macro_rules! decode_primitive {
    ($($t:ty),*) => { $(
        impl Decode for $t {
            const SIZE: usize = core::mem::size_of::<$t>();

            fn read_from(bytes: &[u8]) -> Option<Self> {
                Some(<$t>::from_le_bytes(bytes.get(..Self::SIZE)?.try_into().ok()?))
            }
        }
    )* };
}

decode_primitive!(u32, i32, u64);

impl<T: Decode, const N: usize> Decode for [T; N] {
    const SIZE: usize = N * T::SIZE;

    fn read_from(bytes: &[u8]) -> Option<Self> {
        let bytes = bytes.get(..Self::SIZE)?;
        Some(core::array::from_fn(|i| T::read_from(&bytes[i * T::SIZE..]).expect("the length is checked above")))
    }
}

/// `decode_impl!(Struct { field, ... })`: [`Decode`] for a `#[repr(C)]`
/// struct of [`Decode`] fields, each at its `offset_of!`. Every field must
/// be listed (a missing one fails to build).
macro_rules! decode_impl {
    ($s:ty { $($f:ident),+ $(,)? }) => {
        impl Decode for $s {
            const SIZE: usize = core::mem::size_of::<$s>();

            fn read_from(bytes: &[u8]) -> Option<Self> {
                let bytes = bytes.get(..<Self as Decode>::SIZE)?;
                Some(Self { $( $f: Decode::read_from(&bytes[core::mem::offset_of!($s, $f)..])?, )+ })
            }
        }
    };
}

/// FH3's `FuncInfo` (`ehdata.h`). Checked against `cxxeh::fh3`'s former
/// reads (magic 0, `maxState` 4, `pUnwindMap` 8, `nTryBlocks` 12,
/// `pTryBlockMap` 16, `nIPMapEntries` 20, `pIPtoStateMap` 24, `EHFlags` 36,
/// 40 bytes checked in the image).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FuncInfo {
    /// `magicNumber:29`, then `bbtFlags:3`.
    pub magic_number: u32,
    pub max_state: i32,
    pub p_unwind_map: u32,
    pub n_try_blocks: u32,
    pub p_try_block_map: u32,
    pub n_ip_map_entries: u32,
    pub p_ip_to_state_map: u32,
    pub disp_unwind_help: i32,
    pub p_es_type_list: u32,
    /// Only from magic 0x19930522.
    pub eh_flags: u32,
}

assert_layout!(FuncInfo, size = 40, {
    magic_number: 0, max_state: 4, p_unwind_map: 8, n_try_blocks: 12, p_try_block_map: 16,
    n_ip_map_entries: 20, p_ip_to_state_map: 24, disp_unwind_help: 28, p_es_type_list: 32, eh_flags: 36,
});
decode_impl!(FuncInfo {
    magic_number,
    max_state,
    p_unwind_map,
    n_try_blocks,
    p_try_block_map,
    n_ip_map_entries,
    p_ip_to_state_map,
    disp_unwind_help,
    p_es_type_list,
    eh_flags,
});

/// FH3's `UnwindMapEntry` (`ehdata.h`). Checked against `cxxeh::fh3`'s
/// former reads (`toState` 0, `action` 4, stride 8).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnwindMapEntry {
    pub to_state: i32,
    /// The cleanup funclet's RVA, 0 for none.
    pub action: u32,
}

assert_layout!(UnwindMapEntry, size = 8, { to_state: 0, action: 4 });
decode_impl!(UnwindMapEntry { to_state, action });

/// FH3's `TryBlockMapEntry` (`ehdata.h`). Checked against `cxxeh::fh3`'s
/// former reads (`tryLow` 0, `tryHigh` 4, `catchHigh` 8, `nCatches` 12,
/// `pHandlerArray` 16, stride 20).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TryBlockMapEntry {
    pub try_low: i32,
    pub try_high: i32,
    pub catch_high: i32,
    pub n_catches: u32,
    pub p_handler_array: u32,
}

assert_layout!(TryBlockMapEntry, size = 20, {
    try_low: 0, try_high: 4, catch_high: 8, n_catches: 12, p_handler_array: 16,
});
decode_impl!(TryBlockMapEntry { try_low, try_high, catch_high, n_catches, p_handler_array });

/// FH3's `HandlerType` (`ehdata.h`). Checked against `cxxeh::fh3`'s
/// former reads (`adjectives` 0, `pType` 4, `dispCatchObj` 8,
/// `addressOfHandler` 12, `dispFrame` 16, stride 20).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HandlerType {
    pub adjectives: u32,
    /// The [`TypeDescriptor`]'s RVA, 0 for `catch (...)`.
    pub p_type: u32,
    pub disp_catch_obj: i32,
    pub address_of_handler: u32,
    pub disp_frame: u32,
}

assert_layout!(HandlerType, size = 20, {
    adjectives: 0, p_type: 4, disp_catch_obj: 8, address_of_handler: 12, disp_frame: 16,
});
decode_impl!(HandlerType { adjectives, p_type, disp_catch_obj, address_of_handler, disp_frame });

/// FH3's `IptoStateMapEntry` (`ehdata.h`). Checked against `cxxeh::fh3`'s
/// former reads (`Ip` 0, `State` 4, stride 8).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IpToStateMapEntry {
    pub ip: u32,
    pub state: i32,
}

assert_layout!(IpToStateMapEntry, size = 8, { ip: 0, state: 4 });
decode_impl!(IpToStateMapEntry { ip, state });

/// `ThrowInfo` (`ehdata.h`, `_ThrowInfo`). Checked against
/// `cxxeh::throw`'s former reads (`attributes` 0, `pmfnUnwind` 4,
/// `pCatchableTypeArray` 12, 16 bytes checked in the image).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThrowInfo {
    pub attributes: u32,
    /// The destructor's RVA, 0 if trivial.
    pub p_mfn_unwind: u32,
    pub p_forward_compat: u32,
    pub p_catchable_type_array: u32,
}

assert_layout!(ThrowInfo, size = 16, {
    attributes: 0, p_mfn_unwind: 4, p_forward_compat: 8, p_catchable_type_array: 12,
});
decode_impl!(ThrowInfo { attributes, p_mfn_unwind, p_forward_compat, p_catchable_type_array });

/// `CatchableTypeArray` (`ehdata.h`): the count, then that many RVAs of
/// [`CatchableType`]s (one shown). Checked against `cxxeh::throw`'s former
/// reads (count 0, the RVAs from 4, stride 4). Read field by field: the
/// count, then each RVA.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CatchableTypeArray {
    pub n_catchable_types: i32,
    pub array_of_catchable_types: [u32; 1],
}

assert_layout!(CatchableTypeArray, size = 8, { n_catchable_types: 0, array_of_catchable_types: 4 });

/// `PMD` (`ehdata.h`): the `this` displacement of a [`CatchableType`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pmd {
    pub mdisp: i32,
    pub pdisp: i32,
    pub vdisp: i32,
}

assert_layout!(Pmd, size = 12, { mdisp: 0, pdisp: 4, vdisp: 8 });
decode_impl!(Pmd { mdisp, pdisp, vdisp });

/// `CatchableType` (`ehdata.h`). Checked against `cxxeh::throw`'s former
/// reads (`properties` 0, `pType` 4, the PMD at 8, 12 and 16,
/// `sizeOrOffset` 20, `copyFunction` 24, 28 bytes checked in the image).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CatchableType {
    pub properties: u32,
    /// The [`TypeDescriptor`]'s RVA.
    pub p_type: u32,
    pub this_displacement: Pmd,
    pub size_or_offset: u32,
    /// The copy constructor's RVA, 0 if none.
    pub copy_function: u32,
}

assert_layout!(CatchableType, size = 28, {
    properties: 0, p_type: 4, this_displacement: 8, size_or_offset: 20, copy_function: 24,
});
decode_impl!(CatchableType { properties, p_type, this_displacement, size_or_offset, copy_function });

/// `TypeDescriptor` (`ehdata.h`, `type_info`'s data): two pointers, then
/// the NUL-terminated decorated name, a flexible array at its end (16, as
/// `sizeof` counts it without the name). Checked against `cxxeh::throw`'s
/// former name at 16 (16 bytes checked in the image). The name is compared
/// byte by byte.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TypeDescriptor {
    pub p_vf_table: Ptr,
    pub spare: Ptr,
}

assert_layout!(TypeDescriptor, size = 16 | 8, { p_vf_table: 0, spare: 8 | 4 });

/// `_RTTICompleteObjectLocator` (`rttidata.h`, x64 `COL_SIG_REV1`): where
/// a vftable's sub-object sits in its complete object, and the RVAs of the
/// type, the hierarchy and the locator itself (D772).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RttiCompleteObjectLocator {
    pub signature: u32,
    /// The sub-object's offset in the complete object.
    pub offset: u32,
    /// The constructor displacement's offset, 0 if none.
    pub cd_offset: u32,
    pub p_type_descriptor: i32,
    pub p_class_descriptor: i32,
    /// The locator's own RVA: the image base is its address less this.
    pub p_self: i32,
}

assert_layout!(RttiCompleteObjectLocator, size = 24, {
    signature: 0, offset: 4, cd_offset: 8, p_type_descriptor: 12, p_class_descriptor: 16, p_self: 20,
});
decode_impl!(RttiCompleteObjectLocator { signature, offset, cd_offset, p_type_descriptor, p_class_descriptor, p_self });

/// `_RTTIClassHierarchyDescriptor` (`rttidata.h`) (D772).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RttiClassHierarchyDescriptor {
    pub signature: u32,
    /// `CHD_MULTINH` 1, `CHD_VIRTINH` 2.
    pub attributes: u32,
    pub num_base_classes: u32,
    /// The RVA of the array of base class descriptor RVAs.
    pub p_base_class_array: i32,
}

assert_layout!(RttiClassHierarchyDescriptor, size = 16, {
    signature: 0, attributes: 4, num_base_classes: 8, p_base_class_array: 12,
});
decode_impl!(RttiClassHierarchyDescriptor { signature, attributes, num_base_classes, p_base_class_array });

/// `_RTTIBaseClassDescriptor` (`rttidata.h`) (D772).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RttiBaseClassDescriptor {
    pub p_type_descriptor: i32,
    pub num_contained_bases: u32,
    /// `where`: the base's displacement in the complete object.
    pub pmd: Pmd,
    /// `BCD_NOTVISIBLE` 1, `BCD_AMBIGUOUS` 2, ...
    pub attributes: u32,
    pub p_class_descriptor: i32,
}

assert_layout!(RttiBaseClassDescriptor, size = 28, {
    p_type_descriptor: 0, num_contained_bases: 4, pmd: 8, attributes: 20, p_class_descriptor: 24,
});
decode_impl!(RttiBaseClassDescriptor { p_type_descriptor, num_contained_bases, pmd, attributes, p_class_descriptor });

// `struct tm` (`corecrt_wtime.h`): nine `int`s. Checked against ucrtbase's
// and msvcrt's former `time.rs` `read_tm`/`write_tm` (`4 * i`) and the
// per-thread `TM` slot; both read and write it whole now (units E5, E7).
assert_layout!(Tm, size = 36, {
    sec: 0, min: 4, hour: 8, mday: 12, mon: 16, year: 20, wday: 24, yday: 28, isdst: 32,
});
