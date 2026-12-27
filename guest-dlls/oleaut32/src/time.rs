//! Dates in and out of their parts, and numbers in and out of their digits
//! (D1320), over the `automation` crate's `date` and `number`.

use alloc::vec::Vec;

use automation::date::{self, Udate as Parts};
use automation::number::{self, Parsed};
use com::hr;

use guest_common::field;
use guest_common::object::{Answer, OK, code};
use guest_common::ptr::GuestPtr;
use nt_types::Ptr;
use nt_types::abi::{NumParse, SystemTime, Udate};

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

fn pack(u: &Parts, lcid: u32, flags: u32, out: Ptr) -> Answer {
    let out = nt_types::wide(out);
    if out == 0 {
        return Err(hr::E_INVALIDARG);
    }
    let texts = Texts::new(lcid, flags)?;
    GuestPtr::<f64>::new(out).write(date::pack(u, flags, |y| texts.century(y))?);
    OK
}

/// `HRESULT VarDateFromUdateEx(UDATE *pudateIn, LCID lcid, ULONG dwFlags,
/// DATE *pdateOut)`
pub extern "system" fn VarDateFromUdateEx(from: Ptr, lcid: u32, flags: u32, out: Ptr) -> u32 {
    let from = nt_types::wide(from);
    code(if from == 0 {
        Err(hr::E_INVALIDARG)
    } else {
        let u = GuestPtr::<Udate>::new(from).read();
        pack(&parts(&u.time, u.day_of_year), lcid, flags, out)
    })
}

/// `HRESULT VarDateFromUdate(UDATE *pudateIn, ULONG dwFlags, DATE
/// *pdateOut)`: the same with the locale 0x0409 (Learn).
pub extern "system" fn VarDateFromUdate(from: Ptr, flags: u32, out: Ptr) -> u32 {
    VarDateFromUdateEx(from, ENGLISH, flags, out)
}

/// `HRESULT VarUdateFromDate(DATE dateIn, ULONG dwFlags, UDATE *pudateOut)`:
/// the Gregorian calendar only.
pub extern "system" fn VarUdateFromDate(d: f64, flags: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    code(if out == 0 || flags & (CALENDAR_HIJRI | CALENDAR_THAI) != 0 {
        Err(hr::E_INVALIDARG)
    } else {
        date::unpack(d, flags).and_then(|u| {
            GuestPtr::<Udate>::new(out).write(Udate { time: system_time(&u), day_of_year: u.day_of_year });
            OK
        })
    })
}

/// `INT SystemTimeToVariantTime(LPSYSTEMTIME lpSystemTime, DOUBLE *pvtime)`
pub extern "system" fn SystemTimeToVariantTime(from: Ptr, out: Ptr) -> i32 {
    let from = nt_types::wide(from);
    let done = from != 0 && pack(&parts(&GuestPtr::<SystemTime>::new(from).read(), 0), ENGLISH, 0, out).is_ok();
    done.into()
}

/// `INT VariantTimeToSystemTime(DOUBLE vtime, LPSYSTEMTIME lpSystemTime)`
pub extern "system" fn VariantTimeToSystemTime(d: f64, out: Ptr) -> i32 {
    let out = nt_types::wide(out);
    match date::unpack(d, 0) {
        Ok(u) if out != 0 => {
            GuestPtr::<SystemTime>::new(out).write(system_time(&u));
            1
        }
        _ => 0,
    }
}

/// `INT DosDateTimeToVariantTime(USHORT wDosDate, USHORT wDosTime, DOUBLE
/// *pvtime)`
pub extern "system" fn DosDateTimeToVariantTime(day: u32, time: u32, out: Ptr) -> i32 {
    let u = date::from_dos(day as u16, time as u16);
    (u.year <= date::DOS_LAST_YEAR && pack(&u, ENGLISH, 0, out).is_ok()).into()
}

/// `INT VariantTimeToDosDateTime(DOUBLE vtime, USHORT *pwDosDate, USHORT
/// *pwDosTime)`
pub extern "system" fn VariantTimeToDosDateTime(d: f64, day: Ptr, time: Ptr) -> i32 {
    let (day, time) = (nt_types::wide(day), nt_types::wide(time));
    match date::unpack(d, 0).ok().and_then(|u| date::to_dos(&u)) {
        Some((d, t)) if day != 0 && time != 0 => {
            GuestPtr::<u16>::new(day).write(d);
            GuestPtr::<u16>::new(time).write(t);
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
pub extern "system" fn VarParseNumFromStr(s: Ptr, lcid: u32, flags: u32, parsed: Ptr, digits: Ptr) -> u32 {
    let (s, parsed, digits) = (nt_types::wide(s), nt_types::wide(parsed), nt_types::wide(digits));
    let f = || -> Answer {
        if s == 0 || parsed == 0 || digits == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let texts = Texts::new(lcid, flags)?;
        let (text, parsed, out) =
            (GuestPtr::<u16>::new(s), GuestPtr::<NumParse>::new(parsed), GuestPtr::<u8>::new(digits));
        let length = (0..).take_while(|&i| text.add(i).read() != 0).count();
        let room = usize::try_from(field!(parsed, NumParse.digits).read()).unwrap_or(0).min(length);
        let mut own = Vec::new_in(ProcessHeap::new());
        own.try_reserve_exact(room).map_err(|_| hr::E_OUTOFMEMORY)?;
        own.resize(room, 0u8);
        let given = field!(parsed, NumParse.in_flags).read();
        let syntax = (flags | given) & number::flag::STD;
        let (p, r) = number::parse(|i| text.add(i).read(), syntax, &texts, &mut own);
        for (i, &d) in own.iter().take(p.digits).enumerate() {
            out.add(i).write(d);
        }
        parsed.write(NumParse {
            digits: p.digits as i32,
            in_flags: given,
            out_flags: p.out,
            used: p.used as i32,
            base_shift: p.base_shift,
            power: p.power,
        });
        r.and(OK)
    };
    code(f())
}

/// The digits looked at, more than any type has: the rest only count.
const LOOKED_AT: usize = 64;

/// `HRESULT VarNumFromParseNum(NUMPARSE *pnumprs, BYTE *rgbDig, ULONG
/// dwVtBits, VARIANT *pvar)`
pub extern "system" fn VarNumFromParseNum(parsed: Ptr, digits: Ptr, types: u32, out: Ptr) -> u32 {
    let (parsed, digits, out) = (nt_types::wide(parsed), nt_types::wide(digits), nt_types::wide(out));
    let f = || -> Answer {
        if parsed == 0 || digits == 0 || out == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let p = GuestPtr::<NumParse>::new(parsed).read();
        let count = usize::try_from(p.digits).map_err(|_| hr::E_INVALIDARG)?;
        if count > LOOKED_AT && p.base_shift != 0 {
            return Err(hr::DISP_E_OVERFLOW);
        }
        let mut own = [0u8; LOOKED_AT];
        let taken = count.min(LOOKED_AT);
        for (i, d) in own[..taken].iter_mut().enumerate() {
            *d = GuestPtr::<u8>::new(digits).add(i).read();
        }
        let p = Parsed {
            digits: taken,
            out: p.out_flags,
            used: 0,
            base_shift: p.base_shift,
            power: p.power.saturating_add((count - taken) as i32),
        };
        Held::of(number::value(&p, &own, types)?).give(out);
        OK
    };
    code(f())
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
