//! The C runtime's public structures as `#[repr(C)]` types (D688 rule 5:
//! CRT structures live here, NT and Win32 ones in `nt_types::abi`): what
//! ucrtbase and msvcrt hand to programs or read from them, on x64.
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
//! This crate does not depend on `nt-types`, so the asserts are this
//! module's own [`assert_layout!`] rather than `nt_types::assert_layout!`,
//! and the types have no `Plain` codec: the guest DLLs reach them through
//! guest-common's `GuestPtr`, which needs only their `#[repr(C)]` layout.

pub use crate::calendar::Tm;

/// The size of the field `field` returns, for [`assert_layout!`]'s padding
/// check: the closure is never called, it only names the field's type.
const fn field_size<T, F>(_field: fn(T) -> F) -> usize {
    core::mem::size_of::<F>()
}

/// `assert_layout!(Struct, size = N, { field: offset, ... })`: compile-time
/// asserts of the size and of every field's offset, against literals
/// written from the header, and that the listed fields add up to the size
/// (no implicit padding, no field left out).
macro_rules! assert_layout {
    ($s:ty, size = $size:literal, { $($f:ident: $off:literal),+ $(,)? }) => {
        const _: () = {
            assert!(::core::mem::size_of::<$s>() == $size, concat!("the size of ", stringify!($s)));
            $(
                assert!(
                    ::core::mem::offset_of!($s, $f) == $off,
                    concat!("the offset of ", stringify!($s), ".", stringify!($f)),
                );
            )+
            assert!(
                0 $(+ field_size(|s: $s| s.$f))+ == $size,
                concat!(stringify!($s), " has implicit padding, or a field is not listed"),
            );
        };
    };
}

/// msvcrt's `FILE` (`struct _iobuf`, the msvcrt SDK's `stdio.h`; UCRT's
/// `FILE` is opaque). Today: msvcrt `stdio.rs` `field` (`PTR` 0, `CNT` 8,
/// `BASE` 16, `FLAG` 24, `FILE` 28, `CHARBUF` 32, `BUFSIZ` 36, `SIZE` 48).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Iobuf {
    pub ptr: u64,
    pub cnt: i32,
    /// The hole before `_base`; zero.
    pub _pad0: u32,
    pub base: u64,
    pub flag: i32,
    pub file: i32,
    pub charbuf: i32,
    pub bufsiz: i32,
    pub tmpfname: u64,
}

assert_layout!(Iobuf, size = 48, {
    ptr: 0, cnt: 8, _pad0: 12, base: 16, flag: 24, file: 28, charbuf: 32, bufsiz: 36, tmpfname: 40,
});

/// `struct _stat64` (`sys/stat.h`). Today: `crate::fileinfo::stat` (asserted
/// below) and its copy msvcrt `lowio.rs` `stat`; both DLLs fill the 56
/// bytes with zeros first, so the holes are zero.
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
/// Today: ucrtbase `fsops.rs` `_wstat64i32` (`S32_SIZE` 20, `S32_ATIME` 24,
/// `S32_LEN` 48; the first 20 bytes copied from a `_stat64`).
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

/// `struct _finddata64i32_t` (`corecrt_io.h`). Today: ucrtbase `fsops.rs`
/// (`FD_CREATE` 8, `FD_ACCESS` 16, `FD_WRITE` 24, `FD_SIZE` 32, `FD_NAME`
/// 36, `FD_NAME_LEN` 260). Its `fill` writes each field but neither the
/// hole at 4 nor the name past its NUL, so its typed form stays field by
/// field (rule 10's partial writes).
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

/// `mbstate_t` (`_Mbstatet`, `corecrt.h`). Today: ucrtbase `locale.rs`
/// `load_pending`/`store_pending` (`_Wchar` 0, `_Byte` 4, `_State` 6).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MbState {
    pub wchar: u32,
    pub byte: u16,
    pub state: u16,
}

assert_layout!(MbState, size = 8, { wchar: 0, byte: 4, state: 6 });

/// `fenv_t` (`fenv.h`). Today: ucrtbase `fp_control.rs`
/// `store_environment` and `fesetenv` (two `u32`s at 0 and 4).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FEnv {
    pub fe_ctl: u32,
    pub fe_stat: u32,
}

assert_layout!(FEnv, size = 8, { fe_ctl: 0, fe_stat: 4 });

/// `_onexit_table_t` (`corecrt_startup.h`). Today: ucrtbase `startup.rs`
/// `_initialize_onexit_table`, `_register_onexit_function` and
/// `_execute_onexit_table` (0, 8, 16).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OnexitTable {
    pub first: u64,
    pub last: u64,
    pub end: u64,
}

assert_layout!(OnexitTable, size = 24, { first: 0, last: 8, end: 16 });

/// `struct __utimbuf64` (`sys/utime.h`). Today: ucrtbase `files.rs`
/// `_futime64` and msvcrt `files.rs` `_utime64` (0, 8).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Utimbuf64 {
    pub actime: i64,
    pub modtime: i64,
}

assert_layout!(Utimbuf64, size = 16, { actime: 0, modtime: 8 });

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
/// guest-common's `lconv` writes all 152 bytes into each CRT's per-thread
/// block (ucrtbase and msvcrt `errno.rs` `field::LCONV`), whose slot both
/// DLLs assert is that large. Today's offsets: that writer's 80 and 88.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lconv {
    pub narrow: [u64; 10],
    pub chars: [u8; 8],
    pub wide: [u64; 8],
}

assert_layout!(Lconv, size = 152, { narrow: 0, chars: 80, wide: 88 });
const _: () = assert!(core::mem::align_of::<Lconv>() == 8);

/// `__std_exception_data` (`vcruntime_exception.h`): `const char *_What;
/// bool _DoFree;`. Today: vcruntime140 `std.rs` (`WHAT` 0, `DO_FREE` 8).
/// Its writers store the two fields and leave the hole untouched, so its
/// typed form stays field by field (rule 10's partial writes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StdExceptionData {
    pub what: u64,
    pub do_free: u8,
    /// The hole after `_DoFree`; never written.
    pub _pad0: [u8; 7],
}

assert_layout!(StdExceptionData, size = 16, { what: 0, do_free: 8, _pad0: 9 });

// minwine's own vcruntime layouts (D168, D690): the two vcruntime DLLs
// share them, and programs reach the thread block. The literals are D168's
// and `docs/abi.md`'s; today's code read them at the offsets named below.

/// vcruntime140's per-thread exception block (D168, D690): a 24-byte heap
/// block in its FLS slot. `__current_exception()` returns its address and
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
}

assert_layout!(ThreadExceptionBlock, size = 24, { current: 0, context: 8, chain: 16 });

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

// `struct tm` (`corecrt_wtime.h`): nine `int`s. Today: ucrtbase and msvcrt
// `time.rs` `read_tm` and the per-thread `TM` slot.
assert_layout!(Tm, size = 36, {
    sec: 0, min: 4, hour: 8, mday: 12, mon: 16, year: 20, wday: 24, yday: 28, isdst: 32,
});

// `_stat64` against `crate::fileinfo::stat`, which both DLLs fill with.
const _: () = {
    use crate::fileinfo::stat;
    use core::mem::{offset_of, size_of};

    assert!(size_of::<Stat64>() as u64 == stat::LEN);
    assert!(offset_of!(Stat64, dev) as u64 == stat::DEV);
    assert!(offset_of!(Stat64, mode) as u64 == stat::MODE);
    assert!(offset_of!(Stat64, nlink) as u64 == stat::NLINK);
    assert!(offset_of!(Stat64, rdev) as u64 == stat::RDEV);
    assert!(offset_of!(Stat64, size) as u64 == stat::SIZE);
    assert!(offset_of!(Stat64, atime) as u64 == stat::ATIME);
    assert!(offset_of!(Stat64, mtime) as u64 == stat::MTIME);
    assert!(offset_of!(Stat64, ctime) as u64 == stat::CTIME);
    // `_wstat64i32` copies `_stat64`'s first 20 bytes and its three times.
    assert!(offset_of!(Stat64i32, size) == offset_of!(Stat64, rdev) + 4);
};
