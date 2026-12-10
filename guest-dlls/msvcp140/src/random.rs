//! `<random>`'s multiprecision helpers `_MP_Get`, `_MP_Add`, `_MP_Mul` and
//! `_MP_Rem` (D796) over the program's `_MP_arr`, five
//! `unsigned long long`s; the arithmetic is `crt::multprec`'s.

use crt::multprec::{self, MP_LEN, MpArr};
use guest_common::ptr::GuestPtr;

fn load(w: u64) -> MpArr {
    GuestPtr::<MpArr>::new(w).read()
}

fn store(w: u64, v: MpArr) {
    GuestPtr::<MpArr>::new(w).write(v);
}

const _: () = assert!(MP_LEN == 5);

/// `unsigned long long _MP_Get(_MP_arr)`.
#[unsafe(export_name = "?_MP_Get@std@@YA_KQEA_K@Z")]
pub extern "C" fn mp_get(w: u64) -> u64 {
    multprec::get(&load(w))
}

/// `void _MP_Add(_MP_arr, unsigned long long)`.
#[unsafe(export_name = "?_MP_Add@std@@YAXQEA_K_K@Z")]
pub extern "C" fn mp_add(w: u64, v: u64) {
    let mut a = load(w);
    multprec::add(&mut a, v);
    store(w, a);
}

/// `void _MP_Mul(_MP_arr, unsigned long long, unsigned long long)`: the
/// array's old contents are not read.
#[unsafe(export_name = "?_MP_Mul@std@@YAXQEA_K_K1@Z")]
pub extern "C" fn mp_mul(w: u64, u: u64, v: u64) {
    let mut a = [0; MP_LEN];
    multprec::mul(&mut a, u, v);
    store(w, a);
}

/// `void _MP_Rem(_MP_arr, unsigned long long)`.
#[unsafe(export_name = "?_MP_Rem@std@@YAXQEA_K_K@Z")]
pub extern "C" fn mp_rem(w: u64, m: u64) {
    let mut a = load(w);
    multprec::rem(&mut a, m);
    store(w, a);
}
