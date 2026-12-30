//! The `RTL_BITMAP` functions and the bit arithmetic beside them (D1275)
//! over [`rtl::bitmap`]. The `Ex` functions, whose bitmaps have 64-bit sizes,
//! are 64-bit ntdll's only (inferred, D1276).

use nt_types::{NtStatus, Ptr};
use rtl::bitmap::{Bitmap, NONE, RtlBitmap, RtlBitmapRun, words};

use crate::mem::Guest;
use crate::ptr::GuestPtr;

/// `PRTL_BITMAP`.
type HeaderPtr = GuestPtr<RtlBitmap<Ptr>>; // raw-address: this width's layout

/// The bitmap at `header`, which is read once.
fn load(header: HeaderPtr) -> Bitmap {
    Bitmap::load(&Guest, header.addr()) // raw-address: `rtl`'s bitmaps have numbers
}

/// `VOID RtlInitializeBitMap(PRTL_BITMAP BitMapHeader, PULONG BitMapBuffer, ULONG SizeOfBitMap)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeBitMap(header: HeaderPtr, buffer: GuestPtr<u32>, bits: u32) {
    Bitmap { bits: u64::from(bits), buffer: buffer.addr() }.store(&mut Guest, header.addr()) // raw-address: as above
}

/// `VOID RtlClearBit(PRTL_BITMAP BitMapHeader, ULONG BitNumber)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlClearBit(header: HeaderPtr, bit: u32) {
    load(header).assign(&mut Guest, u64::from(bit), false)
}

/// `VOID RtlSetBit(PRTL_BITMAP BitMapHeader, ULONG BitNumber)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetBit(header: HeaderPtr, bit: u32) {
    load(header).assign(&mut Guest, u64::from(bit), true)
}

/// `BOOLEAN RtlTestBit(PRTL_BITMAP BitMapHeader, ULONG BitNumber)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTestBit(header: HeaderPtr, bit: u32) -> u8 {
    load(header).test(&Guest, u64::from(bit)).into()
}

/// `VOID RtlClearAllBits(PRTL_BITMAP BitMapHeader)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlClearAllBits(header: HeaderPtr) {
    load(header).assign_all(&mut Guest, false)
}

/// `VOID RtlSetAllBits(PRTL_BITMAP BitMapHeader)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetAllBits(header: HeaderPtr) {
    load(header).assign_all(&mut Guest, true)
}

/// `VOID RtlClearBits(PRTL_BITMAP BitMapHeader, ULONG StartingIndex, ULONG NumberToClear)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlClearBits(header: HeaderPtr, start: u32, len: u32) {
    load(header).assign_run(&mut Guest, u64::from(start), u64::from(len), false)
}

/// `VOID RtlSetBits(PRTL_BITMAP BitMapHeader, ULONG StartingIndex, ULONG NumberToSet)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetBits(header: HeaderPtr, start: u32, len: u32) {
    load(header).assign_run(&mut Guest, u64::from(start), u64::from(len), true)
}

/// The bits of `start..start + len` made `value`, one interlocked operation
/// per `ULONG`.
fn interlocked(header: HeaderPtr, start: u32, len: u32, value: bool) {
    let b = load(header);
    for (i, bits) in words(u64::from(start), u64::from(len)) {
        let at = GuestPtr::<u32>::new(b.buffer).add(i as usize); // raw-address: `rtl` has numbers
        loop {
            let old = at.load();
            if at.compare_exchange(old, if value { old | bits } else { old & !bits }) {
                break;
            }
        }
    }
}

/// `VOID RtlInterlockedClearBitRun(PRTL_BITMAP BitMapHeader, ULONG StartingIndex, ULONG NumberToClear)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInterlockedClearBitRun(header: HeaderPtr, start: u32, len: u32) {
    interlocked(header, start, len, false)
}

/// `VOID RtlInterlockedSetBitRun(PRTL_BITMAP BitMapHeader, ULONG StartingIndex, ULONG NumberToSet)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInterlockedSetBitRun(header: HeaderPtr, start: u32, len: u32) {
    interlocked(header, start, len, true)
}

/// `BOOLEAN RtlAreBitsClear(PRTL_BITMAP BitMapHeader, ULONG StartingIndex, ULONG Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAreBitsClear(header: HeaderPtr, start: u32, len: u32) -> u8 {
    load(header).is_run(&Guest, u64::from(start), u64::from(len), false).into()
}

/// `BOOLEAN RtlAreBitsSet(PRTL_BITMAP BitMapHeader, ULONG StartingIndex, ULONG Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAreBitsSet(header: HeaderPtr, start: u32, len: u32) -> u8 {
    load(header).is_run(&Guest, u64::from(start), u64::from(len), true).into()
}

/// `ULONG RtlNumberOfClearBits(PRTL_BITMAP BitMapHeader)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlNumberOfClearBits(header: HeaderPtr) -> u32 {
    load(header).count(&Guest, false) as u32
}

/// `ULONG RtlNumberOfSetBits(PRTL_BITMAP BitMapHeader)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlNumberOfSetBits(header: HeaderPtr) -> u32 {
    load(header).count(&Guest, true) as u32
}

/// `ULONG RtlNumberOfClearBitsInRange(PRTL_BITMAP BitMapHeader, ULONG StartingIndex, ULONG Length)`:
/// `0xFFFFFFFF` for a range that is empty or not in the bitmap.
#[unsafe(no_mangle)]
pub extern "system" fn RtlNumberOfClearBitsInRange(header: HeaderPtr, start: u32, len: u32) -> u32 {
    load(header).count_run(&Guest, u64::from(start), u64::from(len), false) as u32
}

/// `ULONG RtlNumberOfSetBitsInRange(PRTL_BITMAP BitMapHeader, ULONG StartingIndex, ULONG Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlNumberOfSetBitsInRange(header: HeaderPtr, start: u32, len: u32) -> u32 {
    load(header).count_run(&Guest, u64::from(start), u64::from(len), true) as u32
}

/// `ULONG RtlFindClearBits(PRTL_BITMAP BitMapHeader, ULONG NumberToFind, ULONG HintIndex)`:
/// `0xFFFFFFFF` when there is no such run.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindClearBits(header: HeaderPtr, len: u32, hint: u32) -> u32 {
    load(header).find(&Guest, u64::from(len), u64::from(hint), false) as u32
}

/// `ULONG RtlFindSetBits(PRTL_BITMAP BitMapHeader, ULONG NumberToFind, ULONG HintIndex)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindSetBits(header: HeaderPtr, len: u32, hint: u32) -> u32 {
    load(header).find(&Guest, u64::from(len), u64::from(hint), true) as u32
}

/// `ULONG RtlFindClearBitsAndSet(PRTL_BITMAP BitMapHeader, ULONG NumberToFind, ULONG HintIndex)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindClearBitsAndSet(header: HeaderPtr, len: u32, hint: u32) -> u32 {
    load(header).find_and_flip(&mut Guest, u64::from(len), u64::from(hint), false) as u32
}

/// `ULONG RtlFindSetBitsAndClear(PRTL_BITMAP BitMapHeader, ULONG NumberToFind, ULONG HintIndex)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindSetBitsAndClear(header: HeaderPtr, len: u32, hint: u32) -> u32 {
    load(header).find_and_flip(&mut Guest, u64::from(len), u64::from(hint), true) as u32
}

/// Store a run's start in `*starting`, which is left alone when there is no
/// run (its value is then meaningless, Learn), and return its length.
fn run(found: Option<(u64, u64)>, starting: GuestPtr<u32>) -> u32 {
    let Some((start, len)) = found else { return 0 };
    starting.write(start as u32);
    len as u32
}

/// `ULONG RtlFindLongestRunClear(PRTL_BITMAP BitMapHeader, PULONG StartingIndex)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindLongestRunClear(header: HeaderPtr, starting: GuestPtr<u32>) -> u32 {
    run(load(header).longest_clear_run(&Guest), starting)
}

/// `ULONG RtlFindNextForwardRunClear(PRTL_BITMAP BitMapHeader, ULONG FromIndex, PULONG StartingRunIndex)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindNextForwardRunClear(header: HeaderPtr, from: u32, starting: GuestPtr<u32>) -> u32 {
    run(load(header).next_clear_run(&Guest, u64::from(from)), starting)
}

/// `ULONG RtlFindLastBackwardRunClear(PRTL_BITMAP BitMapHeader, ULONG FromIndex, PULONG StartingRunIndex)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindLastBackwardRunClear(header: HeaderPtr, from: u32, starting: GuestPtr<u32>) -> u32 {
    run(load(header).previous_clear_run(&Guest, u64::from(from)), starting)
}

/// `ULONG RtlFindClearRuns(PRTL_BITMAP BitMapHeader, PRTL_BITMAP_RUN RunArray, ULONG SizeOfRunArray, BOOLEAN
/// LocateLongestRuns)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindClearRuns(
    header: HeaderPtr,
    runs: GuestPtr<RtlBitmapRun>,
    room: u32,
    longest: u8,
) -> u32 {
    load(header).find_clear_runs(&mut Guest, runs.addr(), room, longest != 0) // raw-address: as above
}

/// `VOID RtlCopyBitMap(PRTL_BITMAP Source, PRTL_BITMAP Destination, ULONG TargetBit)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyBitMap(source: HeaderPtr, destination: HeaderPtr, target: u32) {
    load(source).copy_to(&mut Guest, load(destination), u64::from(target))
}

/// `VOID RtlExtractBitMap(PRTL_BITMAP Source, PRTL_BITMAP Destination, ULONG TargetBit, ULONG NumberOfBits)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlExtractBitMap(source: HeaderPtr, destination: HeaderPtr, target: u32, len: u32) {
    load(source).extract_to(&mut Guest, load(destination), u64::from(target), u64::from(len))
}

/// `CCHAR RtlFindMostSignificantBit(ULONGLONG Set)`: -1 for no bit.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindMostSignificantBit(set: u64) -> i8 {
    63 - set.leading_zeros() as i8
}

/// `CCHAR RtlFindLeastSignificantBit(ULONGLONG Set)`: -1 for no bit.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindLeastSignificantBit(set: u64) -> i8 {
    if set == 0 { -1 } else { set.trailing_zeros() as i8 }
}

/// `ULONG RtlNumberOfSetBitsUlongPtr(ULONG_PTR Target)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlNumberOfSetBitsUlongPtr(target: usize) -> u32 {
    target.count_ones()
}

/// `ULONG64 RtlUdiv128(ULONG64 DividendHigh, ULONG64 DividendLow, ULONG64 Divisor, PULONG64 Remainder)`
/// (phnt): `Remainder` is optional. A divisor of 0 raises
/// `STATUS_INTEGER_DIVIDE_BY_ZERO`, and a quotient that needs more than 64
/// bits loses its high ones (both inferred: neither is checked, phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlUdiv128(high: u64, low: u64, divisor: u64, remainder: GuestPtr<u64>) -> u64 {
    let Some(quotient) = (u128::from(high) << 64 | u128::from(low)).checked_div(u128::from(divisor)) else {
        crate::except::RtlRaiseStatus(NtStatus::INTEGER_DIVIDE_BY_ZERO);
        return 0;
    };
    let quotient = quotient as u64;
    if !remainder.is_null() {
        remainder.write(low.wrapping_sub(quotient.wrapping_mul(divisor)));
    }
    quotient
}

/// The functions of `RTL_BITMAP_EX`.
#[cfg(not(target_arch = "x86"))]
mod ex {
    use rtl::bitmap::RtlBitmapEx;

    use super::*;

    /// `PRTL_BITMAP_EX`.
    type HeaderPtr = GuestPtr<RtlBitmapEx>;

    fn load(header: HeaderPtr) -> Bitmap {
        Bitmap::load_ex(&Guest, header.addr()) // raw-address: as above
    }

    /// `VOID RtlInitializeBitMapEx(PRTL_BITMAP_EX BitMapHeader, PULONG64 BitMapBuffer, ULONG64 SizeOfBitMap)`
    #[unsafe(no_mangle)]
    pub extern "system" fn RtlInitializeBitMapEx(header: HeaderPtr, buffer: GuestPtr<u64>, bits: u64) {
        Bitmap { bits, buffer: buffer.addr() }.store_ex(&mut Guest, header.addr()) // raw-address: as above
    }

    /// `VOID RtlClearBitEx(PRTL_BITMAP_EX BitMapHeader, ULONG64 BitNumber)`
    #[unsafe(no_mangle)]
    pub extern "system" fn RtlClearBitEx(header: HeaderPtr, bit: u64) {
        load(header).assign(&mut Guest, bit, false)
    }

    /// `VOID RtlSetBitEx(PRTL_BITMAP_EX BitMapHeader, ULONG64 BitNumber)`
    #[unsafe(no_mangle)]
    pub extern "system" fn RtlSetBitEx(header: HeaderPtr, bit: u64) {
        load(header).assign(&mut Guest, bit, true)
    }

    /// `BOOLEAN RtlTestBitEx(PRTL_BITMAP_EX BitMapHeader, ULONG64 BitNumber)`
    #[unsafe(no_mangle)]
    pub extern "system" fn RtlTestBitEx(header: HeaderPtr, bit: u64) -> u8 {
        load(header).test(&Guest, bit).into()
    }

    /// `VOID RtlClearAllBitsEx(PRTL_BITMAP_EX BitMapHeader)`
    #[unsafe(no_mangle)]
    pub extern "system" fn RtlClearAllBitsEx(header: HeaderPtr) {
        load(header).assign_all(&mut Guest, false)
    }

    /// `VOID RtlSetAllBitsEx(PRTL_BITMAP_EX BitMapHeader)`
    #[unsafe(no_mangle)]
    pub extern "system" fn RtlSetAllBitsEx(header: HeaderPtr) {
        load(header).assign_all(&mut Guest, true)
    }

    /// `VOID RtlClearBitsEx(PRTL_BITMAP_EX BitMapHeader, ULONG64 StartingIndex, ULONG64 NumberToClear)`
    #[unsafe(no_mangle)]
    pub extern "system" fn RtlClearBitsEx(header: HeaderPtr, start: u64, len: u64) {
        load(header).assign_run(&mut Guest, start, len, false)
    }

    /// `VOID RtlSetBitsEx(PRTL_BITMAP_EX BitMapHeader, ULONG64 StartingIndex, ULONG64 NumberToSet)`
    #[unsafe(no_mangle)]
    pub extern "system" fn RtlSetBitsEx(header: HeaderPtr, start: u64, len: u64) {
        load(header).assign_run(&mut Guest, start, len, true)
    }

    /// `BOOLEAN RtlAreBitsClearEx(PRTL_BITMAP_EX BitMapHeader, ULONG64 StartingIndex, ULONG64 Length)`
    #[unsafe(no_mangle)]
    pub extern "system" fn RtlAreBitsClearEx(header: HeaderPtr, start: u64, len: u64) -> u8 {
        load(header).is_run(&Guest, start, len, false).into()
    }

    /// `ULONG64 RtlNumberOfClearBitsEx(PRTL_BITMAP_EX BitMapHeader)`
    #[unsafe(no_mangle)]
    pub extern "system" fn RtlNumberOfClearBitsEx(header: HeaderPtr) -> u64 {
        load(header).count(&Guest, false)
    }

    /// `ULONG64 RtlNumberOfSetBitsEx(PRTL_BITMAP_EX BitMapHeader)`
    #[unsafe(no_mangle)]
    pub extern "system" fn RtlNumberOfSetBitsEx(header: HeaderPtr) -> u64 {
        load(header).count(&Guest, true)
    }

    /// `ULONG64 RtlFindClearBitsEx(PRTL_BITMAP_EX BitMapHeader, ULONG64 NumberToFind, ULONG64 HintIndex)`:
    /// all ones when there is no such run.
    #[unsafe(no_mangle)]
    pub extern "system" fn RtlFindClearBitsEx(header: HeaderPtr, len: u64, hint: u64) -> u64 {
        load(header).find(&Guest, len, hint, false)
    }

    /// `ULONG64 RtlFindSetBitsEx(PRTL_BITMAP_EX BitMapHeader, ULONG64 NumberToFind, ULONG64 HintIndex)`
    #[unsafe(no_mangle)]
    pub extern "system" fn RtlFindSetBitsEx(header: HeaderPtr, len: u64, hint: u64) -> u64 {
        load(header).find(&Guest, len, hint, true)
    }

    /// `ULONG64 RtlFindClearBitsAndSetEx(PRTL_BITMAP_EX BitMapHeader, ULONG64 NumberToFind, ULONG64 HintIndex)`
    #[unsafe(no_mangle)]
    pub extern "system" fn RtlFindClearBitsAndSetEx(header: HeaderPtr, len: u64, hint: u64) -> u64 {
        load(header).find_and_flip(&mut Guest, len, hint, false)
    }

    /// `ULONG64 RtlFindSetBitsAndClearEx(PRTL_BITMAP_EX BitMapHeader, ULONG64 NumberToFind, ULONG64 HintIndex)`
    #[unsafe(no_mangle)]
    pub extern "system" fn RtlFindSetBitsAndClearEx(header: HeaderPtr, len: u64, hint: u64) -> u64 {
        load(header).find_and_flip(&mut Guest, len, hint, true)
    }
}

const _: () = assert!(NONE as u32 == u32::MAX);
