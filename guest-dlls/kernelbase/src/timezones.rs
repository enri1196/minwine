//! The time zones the registry describes (`api-ms-win-core-timezone`, M11,
//! D1281): Learn's `DYNAMIC_TIME_ZONE_INFORMATION` and
//! `TIME_ZONE_INFORMATION` pages give the key and its values. A new
//! prefix's registry has none (the local zone is UTC, `time.rs`), so these
//! answer for the zones a program or its installer wrote.

use guest_common::field;
use nt_types::abi::{DynamicTimeZoneInformation, KeyBasicInformation, Plain, RegTziFormat, TimeZoneInformation};
use nt_types::registry::{access as ka, key_class as kc, value_type as ty};

use crate::answer::*;
use crate::ptr::GuestPtr;
use crate::registry::key::{Key, units};
use crate::registry::list::nth_key;
use crate::registry::machine_key;
use crate::text::touch_out;

/// The key of the zones, one key each, named after it.
fn zones() -> R<Key> {
    machine_key(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones")
}

/// The name `name` of a zone, or its value `name`, in the system structure's `N` units with
/// a NUL: `ERROR_MORE_DATA` for a longer one.
fn fixed<const N: usize>(text: &[u16]) -> R<[u16; N]> {
    let mut fixed = [0; N];
    fixed[..N - 1].get_mut(..text.len()).ok_or(Win32::MORE_DATA)?.copy_from_slice(text);
    Ok(fixed)
}

/// The text of `key`'s value `name`.
fn text_of<const N: usize>(key: &Key, name: &str) -> R<[u16; N]> {
    let value = key.value(&units(name)?)?;
    if value.kind != ty::SZ {
        return Err(Win32::INVALID_DATA);
    }
    fixed(value.text())
}

/// The zone of `list`'s key `name`. One without its `TZI`, `Std` and `Dlt` values is an
/// error (inferred: its value's, or `ERROR_INVALID_DATA` for a wrong type or size).
fn zone(list: Key, name: &[u16]) -> R<DynamicTimeZoneInformation> {
    let key = list.at(name, ka::READ)?;
    let rules = key.value(&units("TZI")?)?;
    let exact = rules.kind == ty::BINARY && rules.bytes().len() == RegTziFormat::SIZE;
    let rules = RegTziFormat::read_from(rules.bytes()).filter(|_| exact).ok_or(Win32::INVALID_DATA)?;
    Ok(DynamicTimeZoneInformation {
        time_zone: TimeZoneInformation {
            bias: rules.bias,
            standard_name: text_of(&key, "Std")?,
            standard_date: rules.standard_date,
            standard_bias: rules.standard_bias,
            daylight_name: text_of(&key, "Dlt")?,
            daylight_date: rules.daylight_date,
            daylight_bias: rules.daylight_bias,
        },
        time_zone_key_name: fixed(name)?,
        dynamic_daylight_time_disabled: 0,
        _pad0: [0; 3],
    })
}

/// `DWORD EnumDynamicTimeZoneInformation(DWORD dwIndex, PDYNAMIC_TIME_ZONE_INFORMATION
/// lpTimeZoneInformation)`: `ERROR_NO_MORE_ITEMS` past the last zone. A registry without the
/// list has no zones.
#[unsafe(no_mangle)]
pub extern "system" fn EnumDynamicTimeZoneInformation(index: u32, out: GuestPtr<DynamicTimeZoneInformation>) -> Win32 {
    let tell = || {
        let out = given(out)?;
        touch_out(out);
        let list = zones().map_err(|e| if e == Win32::FILE_NOT_FOUND { NO_MORE_ITEMS } else { e })?;
        let info = nth_key(list.handle(), index, kc::BASIC)?;
        let name = info.behind::<KeyBasicInformation>(info.head::<KeyBasicInformation>().name_length);
        out.write(zone(list, name)?);
        Ok(())
    };
    tell().into()
}

/// `DWORD GetDynamicTimeZoneInformationEffectiveYears(const PDYNAMIC_TIME_ZONE_INFORMATION
/// lpTimeZoneInformation, LPDWORD FirstYear, LPDWORD LastYear)`: the years of the zone's
/// `Dynamic DST` key; `ERROR_FILE_NOT_FOUND` for a zone without one (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetDynamicTimeZoneInformationEffectiveYears(
    zone: GuestPtr<DynamicTimeZoneInformation>,
    first: GuestPtr<u32>,
    last: GuestPtr<u32>,
) -> Win32 {
    let tell = || {
        let (zone, first, last) = (given(zone)?, given(first)?, given(last)?);
        touch_out(first);
        touch_out(last);
        let name = field!(zone, DynamicTimeZoneInformation.time_zone_key_name).read();
        let length = name.iter().position(|&unit| unit == 0).filter(|&length| length != 0);
        let name = &name[..length.ok_or(Win32::INVALID_PARAMETER)?];
        let years = zones()?.at(name, ka::READ)?.at(&units("Dynamic DST")?, ka::READ)?;
        let year = |name| years.value(&units(name)?)?.number().ok_or(Win32::INVALID_DATA);
        let (from, to) = (year("FirstEntry")?, year("LastEntry")?);
        first.write(from);
        last.write(to);
        Ok(())
    };
    tell().into()
}
