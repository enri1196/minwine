//! `<random>`'s multiprecision helpers `_MP_Get`, `_MP_Add`, `_MP_Mul` and
//! `_MP_Rem` (D796) over the program's `_MP_arr`, five
//! `unsigned long long`s; the arithmetic is `crt::multprec`'s.

use crt::multprec::{self, MP_LEN, MpArr};

use crate::imports;
use crate::ptr::{GuestPtr, c_str};

const _: () = assert!(MP_LEN == 5);

/// `unsigned int _Random_device()` (D881), what `random_device::operator()`
/// calls: ucrtbase's `rand_s`. When it has no value, an `out_of_range`
/// ("invalid random_device value") is thrown, an exception derived from
/// `exception` as [rand.device] asks; which type Microsoft's msvcp140
/// throws is inferred, not observed.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Random_device@std@@YAIXZ"))]
pub extern "C" fn random_device() -> u32 {
    let mut v = 0u32;
    if imports::rand_s(GuestPtr::of(&mut v)) != 0 {
        crate::except::x_out_of_range(c_str(c"invalid random_device value"));
    }
    v
}

/// `unsigned long long _MP_Get(_MP_arr)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_MP_Get@std@@YA_KQEA_K@Z"))]
pub extern "C" fn mp_get(w: GuestPtr<MpArr>) -> u64 {
    multprec::get(&w.read())
}

/// `void _MP_Add(_MP_arr, unsigned long long)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_MP_Add@std@@YAXQEA_K_K@Z"))]
pub extern "C" fn mp_add(w: GuestPtr<MpArr>, v: u64) {
    let mut a = w.read();
    multprec::add(&mut a, v);
    w.write(a);
}

/// `void _MP_Mul(_MP_arr, unsigned long long, unsigned long long)`: the
/// array's old contents are not read.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_MP_Mul@std@@YAXQEA_K_K1@Z"))]
pub extern "C" fn mp_mul(w: GuestPtr<MpArr>, u: u64, v: u64) {
    let mut a = [0; MP_LEN];
    multprec::mul(&mut a, u, v);
    w.write(a);
}

/// `void _MP_Rem(_MP_arr, unsigned long long)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_MP_Rem@std@@YAXQEA_K_K@Z"))]
pub extern "C" fn mp_rem(w: GuestPtr<MpArr>, m: u64) {
    let mut a = w.read();
    multprec::rem(&mut a, m);
    w.write(a);
}
