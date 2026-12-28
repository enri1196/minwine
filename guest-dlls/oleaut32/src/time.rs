//! Dates in and out of their parts, and numbers in and out of their digits
//! (D1320), over the `automation` crate's `date` and `number`.

use alloc::vec::Vec;

use automation::date::{self, Udate as Parts};
use automation::number::{self, Parsed};
use com::hr;

use guest_common::field;
use guest_common::object::{Answer, OK, code};
use guest_common::ptr::{GuestPtr, read_bytes_into, write_bytes};
use nt_types::abi::{NumParse, SystemTime, Udate, Variant};

use crate::convert::flag::{CALENDAR_HIJRI, CALENDAR_THAI};
use crate::imports::ProcessHeap;
use crate::locale::Texts;
use crate::variant::Held;

/// English (United States), of the functions without a locale (Learn's
/// `VarDateFromUdate`).
const ENGLISH: u32 = 0x409;

fn parts(t: &SystemTime, day_of_year: u16) -> Parts {
    Parts {
        year: t.year,
        month: t.month,
        day_of_week: t.day_of_week,
        day: t.day,
        hour: t.hour,
        minute: t.minute,
        second: t.second,
        millisecond: t.milliseconds,
        day_of_year,
    }
}

fn system_time(u: &Parts) -> SystemTime {
    SystemTime {
        year: u.year,
        month: u.month,
        day_of_week: u.day_of_week,
        day: u.day,
        hour: u.hour,
        minute: u.minute,
        second: u.second,
        milliseconds: u.millisecond,
    }
}

fn pack(u: &Parts, lcid: u32, flags: u32, out: GuestPtr<f64>) -> Answer {
    if out.is_null() {
        return Err(hr::E_INVALIDARG);
    }
    let texts = Texts::new(lcid, flags)?;
    out.write(date::pack(u, flags, |y| texts.century(y))?);
    OK
}

/// `HRESULT VarDateFromUdateEx(UDATE *pudateIn, LCID lcid, ULONG dwFlags,
/// DATE *pdateOut)`
pub extern "system" fn VarDateFromUdateEx(from: GuestPtr<Udate>, lcid: u32, flags: u32, out: GuestPtr<f64>) -> u32 {
    code(if from.is_null() {
        Err(hr::E_INVALIDARG)
    } else {
        let u = from.read();
        pack(&parts(&u.time, u.day_of_year), lcid, flags, out)
    })
}

/// `HRESULT VarDateFromUdate(UDATE *pudateIn, ULONG dwFlags, DATE
/// *pdateOut)`: the same with the locale 0x0409 (Learn).
pub extern "system" fn VarDateFromUdate(from: GuestPtr<Udate>, flags: u32, out: GuestPtr<f64>) -> u32 {
    VarDateFromUdateEx(from, ENGLISH, flags, out)
}

/// `HRESULT VarUdateFromDate(DATE dateIn, ULONG dwFlags, UDATE *pudateOut)`:
/// the Gregorian calendar only.
pub extern "system" fn VarUdateFromDate(d: f64, flags: u32, out: GuestPtr<Udate>) -> u32 {
    code(if out.is_null() || flags & (CALENDAR_HIJRI | CALENDAR_THAI) != 0 {
        Err(hr::E_INVALIDARG)
    } else {
        date::unpack(d, flags).and_then(|u| {
            out.write(Udate { time: system_time(&u), day_of_year: u.day_of_year });
            OK
        })
    })
}

/// `INT SystemTimeToVariantTime(LPSYSTEMTIME lpSystemTime, DOUBLE *pvtime)`
pub extern "system" fn SystemTimeToVariantTime(from: GuestPtr<SystemTime>, out: GuestPtr<f64>) -> i32 {
    (!from.is_null() && pack(&parts(&from.read(), 0), ENGLISH, 0, out).is_ok()).into()
}

/// `INT VariantTimeToSystemTime(DOUBLE vtime, LPSYSTEMTIME lpSystemTime)`
pub extern "system" fn VariantTimeToSystemTime(d: f64, out: GuestPtr<SystemTime>) -> i32 {
    match date::unpack(d, 0) {
        Ok(u) if !out.is_null() => {
            out.write(system_time(&u));
            1
        }
        _ => 0,
    }
}

/// `INT DosDateTimeToVariantTime(USHORT wDosDate, USHORT wDosTime, DOUBLE
/// *pvtime)`
pub extern "system" fn DosDateTimeToVariantTime(day: u32, time: u32, out: GuestPtr<f64>) -> i32 {
    let u = date::from_dos(day as u16, time as u16);
    (u.year <= date::DOS_LAST_YEAR && pack(&u, ENGLISH, 0, out).is_ok()).into()
}

/// `INT VariantTimeToDosDateTime(DOUBLE vtime, USHORT *pwDosDate, USHORT
/// *pwDosTime)`
pub extern "system" fn VariantTimeToDosDateTime(d: f64, day: GuestPtr<u16>, time: GuestPtr<u16>) -> i32 {
    match date::unpack(d, 0).ok().and_then(|u| date::to_dos(&u)) {
        Some((d, t)) if !day.is_null() && !time.is_null() => {
            day.write(d);
            time.write(t);
            1
        }
        _ => 0,
    }
}

/// `HRESULT VarParseNumFromStr(LPCOLESTR strIn, LCID lcid, ULONG dwFlags,
/// NUMPARSE *pnumprs, BYTE *rgbDig)`: `cDig` is the room for digits before
/// the call and their number after it. The syntax allowed is that of `dwFlags`
/// and of `dwInFlags`, which Learn's two pages each call the input flags; that
/// they add up is inferred.
pub extern "system" fn VarParseNumFromStr(
    text: GuestPtr<u16>,
    lcid: u32,
    flags: u32,
    parsed: GuestPtr<NumParse>,
    digits: GuestPtr<u8>,
) -> u32 {
    code((|| {
        if text.is_null() || parsed.is_null() || digits.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let texts = Texts::new(lcid, flags)?;
        let length = (0..).take_while(|&i| text.add(i).read() != 0).count();
        let room = usize::try_from(field!(parsed, NumParse.digits).read()).unwrap_or(0).min(length);
        let mut own = Vec::new_in(ProcessHeap::new());
        own.try_reserve_exact(room).map_err(|_| hr::E_OUTOFMEMORY)?;
        own.resize(room, 0u8);
        let given = field!(parsed, NumParse.in_flags).read();
        let syntax = (flags | given) & number::flag::STD;
        let (p, r) = number::parse(|i| text.add(i).read(), syntax, &texts, &mut own);
        write_bytes(digits, &own[..p.digits.min(room)]);
        parsed.write(NumParse {
            digits: p.digits as i32,
            in_flags: given,
            out_flags: p.out,
            used: p.used as i32,
            base_shift: p.base_shift,
            power: p.power,
        });
        r.and(OK)
    })())
}

/// The digits looked at, more than any type has: the rest only count.
const LOOKED_AT: usize = 64;

/// `HRESULT VarNumFromParseNum(NUMPARSE *pnumprs, BYTE *rgbDig, ULONG
/// dwVtBits, VARIANT *pvar)`
pub extern "system" fn VarNumFromParseNum(
    parsed: GuestPtr<NumParse>,
    digits: GuestPtr<u8>,
    types: u32,
    out: GuestPtr<Variant>,
) -> u32 {
    code((|| {
        if parsed.is_null() || digits.is_null() || out.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let p = parsed.read();
        let count = usize::try_from(p.digits).map_err(|_| hr::E_INVALIDARG)?;
        if count > LOOKED_AT && p.base_shift != 0 {
            return Err(hr::DISP_E_OVERFLOW);
        }
        let mut own = [0u8; LOOKED_AT];
        let taken = count.min(LOOKED_AT);
        read_bytes_into(digits, &mut own[..taken]);
        let p = Parsed {
            digits: taken,
            out: p.out_flags,
            used: 0,
            base_shift: p.base_shift,
            power: p.power.saturating_add((count - taken) as i32),
        };
        Held::of(number::value(&p, &own, types)?).give(out);
        OK
    })())
}

guest_common::own_entry! {
    VarDateFromUdate => VarDateFromUdate,
    VarDateFromUdateEx => VarDateFromUdateEx,
    VarUdateFromDate => VarUdateFromDate,
    SystemTimeToVariantTime => SystemTimeToVariantTime,
    VariantTimeToSystemTime => VariantTimeToSystemTime,
    DosDateTimeToVariantTime => DosDateTimeToVariantTime,
    VariantTimeToDosDateTime => VariantTimeToDosDateTime,
    VarParseNumFromStr => VarParseNumFromStr,
    VarNumFromParseNum => VarNumFromParseNum,
}
