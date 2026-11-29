//! The shared helpers: the heap, vtables, window-bridge operation 115, the
//! locks and the log.

use core::sync::atomic::{AtomicU64, Ordering};

use nt_types::window::{self as op};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::imports as k;
use crate::ptr::{self, write_u64};

/// A zeroed block of the process heap; 0 on failure.
pub fn alloc(n: u64) -> u64 {
    k::RtlAllocateHeap(k::GetProcessHeap(), 0x8, n)
}

pub fn free(p: u64) {
    if p != 0 {
        k::RtlFreeHeap(k::GetProcessHeap(), 0, p);
    }
}

/// A vtable on the heap holding `fns` (built once, at attach).
pub fn vtable(fns: &[u64]) -> u64 {
    let v = alloc(8 * fns.len() as u64);
    if v != 0 {
        for (i, &f) in fns.iter().enumerate() {
            write_u64(v + 8 * i as u64, f);
        }
    }
    v
}

/// The address of a function, for a vtable or a thread.
#[macro_export]
macro_rules! f {
    ($f:expr) => {
        $crate::ptr::fn_addr($f as *const ())
    };
}

/// Method `slot` of the COM object `o`.
pub fn method(o: u64, slot: usize) -> u64 {
    ptr::read_u64(ptr::read_u64(o) + 8 * slot as u64)
}

/// `IUnknown::Release` on `o` (0: nothing).
pub fn release(o: u64) {
    if o != 0 {
        ptr::call1(method(o, 2), o);
    }
}

/// One operation 115 call (D550 item 5): (HRESULT, value). A refused
/// bridge call is `E_FAIL`.
pub fn x(selector: u64, args: &[u64]) -> (u32, u32) {
    let mut slots = [0u64; 12];
    slots[0] = selector;
    slots[1..=args.len()].copy_from_slice(args);
    let mut result = [0u64; 2];
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::XAUDIO2), slots.as_ptr() as u64, result.as_mut_ptr() as u64],
    ));
    if status != NtStatus::SUCCESS || result[1] != 0 {
        return (xaudio2::hr::E_FAIL, 0);
    }
    (result[0] as u32, (result[0] >> 32) as u32)
}

/// The HRESULT of an operation 115 call.
pub fn xh(selector: u64, args: &[u64]) -> u32 {
    x(selector, args).0
}

/// The address of a static word, for the SRW lock and address-wait calls.
pub fn addr<T>(a: &T) -> u64 {
    core::ptr::from_ref(a) as u64
}

/// One `MinwineLog` line (D66).
pub fn log(parts: &[&[u8]]) {
    let mut buf = [0u8; 256];
    let mut n = 0;
    for &b in parts.iter().flat_map(|p| p.iter()) {
        if n < buf.len() {
            buf[n] = b;
            n += 1;
        }
    }
    let _ = ptr::gate_call(&RawCall::new(Sysno::MinwineLog, &[buf.as_ptr() as u64, n as u64]));
}

/// Restriction lines already written, by bit (see [`absent`]).
static NOTED: AtomicU64 = AtomicU64::new(0);

/// `restriction xaudio2-<row> absent: <what>` once per `bit`: a slot or
/// export of a later slice of Task 34 (each one is listed in the
/// execution record).
pub fn absent(bit: u32, row: &[u8], what: &[u8]) {
    let b = 1u64 << (bit & 63);
    if NOTED.fetch_or(b, Ordering::Relaxed) & b == 0 {
        log(&[b"restriction xaudio2-", row, b" absent: ", what, b" (a later slice of M9 Task 34)"]);
    }
}

/// One line of `parts` once per `bit` (a bit of [`NOTED`] that [`absent`]
/// does not use): a `restriction xaudio2-<row> absent: ...` line of a
/// recorded difference that stays (D549 item 5, D560).
pub fn restriction(bit: u32, parts: &[&[u8]]) {
    let b = 1u64 << (bit & 63);
    if NOTED.fetch_or(b, Ordering::Relaxed) & b == 0 {
        log(parts);
    }
}
