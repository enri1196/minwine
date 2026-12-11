//! Volume and pan, in hundredths of a decibel, and the range checks of
//! volume, pan and frequency.
//!
//! Microsoft's `SetVolume` page: the volume is an attenuation in
//! hundredths of a decibel, from `DSBVOLUME_MAX` (0, the original
//! loudness) to `DSBVOLUME_MIN` (-10000, silence). `SetPan`'s: a negative
//! pan attenuates the right channel by its value in hundredths of a
//! decibel, a positive one the left, and at 0 both play at full volume.
//! Out-of-range values are `DSERR_INVALIDPARAM` on both pages, and on
//! `SetFrequency`'s, whose range is `DSBFREQUENCY_MIN` to
//! `DSBFREQUENCY_MAX` with `DSBFREQUENCY_ORIGINAL` (0) the format's rate.

use crate::flags::*;
use crate::hr::DSERR_INVALIDPARAM;

/// `log2(10) / 2000`: a hundredth of a decibel as a power of two of the
/// amplitude.
const LOG2_10_OVER_2000: f64 = core::f64::consts::LOG2_10 / 2000.0;

/// 2 to the power `x`, for `x` from -1000 to 0 (no `libm` in `no_std`): the
/// integer part sets the exponent, the fraction is a Taylor series of
/// `e^(f ln 2)` to the ninth term (error under 1e-8).
fn exp2(x: f64) -> f64 {
    let x = x.clamp(-1000.0, 0.0);
    // floor(x), x being 0 or less (truncation goes toward 0).
    let mut k = x as i64;
    if (k as f64) > x {
        k -= 1;
    }
    let t = (x - k as f64) * core::f64::consts::LN_2;
    let mut term = 1.0;
    let mut sum = 1.0;
    for n in 1..=10 {
        term *= t / f64::from(n);
        sum += term;
    }
    // 2^k for k in -1000..=0, built from its exponent bits.
    sum * f64::from_bits(((k + 1023) as u64) << 52)
}

/// The amplitude of an attenuation of `hundredths` hundredths of a decibel
/// (0 or less): `10^(hundredths / 2000)`. `DSBVOLUME_MIN` and below are
/// silence ("effectively silent", Microsoft).
pub fn gain(hundredths: i32) -> f32 {
    if hundredths <= DSBVOLUME_MIN {
        return 0.0;
    }
    if hundredths >= 0 {
        return 1.0;
    }
    exp2(f64::from(hundredths) * LOG2_10_OVER_2000) as f32
}

/// The left and right amplitudes of `pan`.
pub fn pan_gains(pan: i32) -> (f32, f32) {
    if pan < 0 { (1.0, gain(pan)) } else { (gain(-pan), 1.0) }
}

pub fn check_volume(v: i32) -> Result<i32, u32> {
    if (DSBVOLUME_MIN..=DSBVOLUME_MAX).contains(&v) { Ok(v) } else { Err(DSERR_INVALIDPARAM) }
}

pub fn check_pan(p: i32) -> Result<i32, u32> {
    if (DSBPAN_LEFT..=DSBPAN_RIGHT).contains(&p) { Ok(p) } else { Err(DSERR_INVALIDPARAM) }
}

/// The frequency `SetFrequency(f)` sets on a buffer whose format's rate is
/// `original`.
pub fn check_frequency(f: u32, original: u32) -> Result<u32, u32> {
    match f {
        DSBFREQUENCY_ORIGINAL => Ok(original),
        DSBFREQUENCY_MIN..=DSBFREQUENCY_MAX => Ok(f),
        _ => Err(DSERR_INVALIDPARAM),
    }
}
