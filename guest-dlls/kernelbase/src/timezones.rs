//! The time zones the registry describes (`api-ms-win-core-timezone`, M11,
//! D1175): Learn's `DYNAMIC_TIME_ZONE_INFORMATION` and
//! `TIME_ZONE_INFORMATION` pages give the key and its values. A new
//! prefix's registry has none (the local zone is UTC, `time.rs`), so these
//! answer for the zones a program or its installer wrote.

use guest_common::ptr::{GuestPtr, addr_of, write_u32};
use nt_types::abi::{DynamicTimeZoneInformation, Plain, RegTziFormat, TimeZoneInformation};
use nt_types::{Ptr, wide};

use crate::registry as reg;

const SUCCESS: u32 = 0;
const FILE_NOT_FOUND: u32 = 2;
const INVALID_DATA: u32 = 13;
const INVALID_PARAMETER: u32 = 87;
const HKEY_LOCAL_MACHINE: u64 = 0x8000_0002;
const KEY_READ: u32 = 0x2_0019;
const REG_SZ: u32 = 1;
const REG_BINARY: u32 = 3;
const REG_DWORD: u32 = 4;
const ZONES: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones";

/// `s` in UTF-16 with its NUL.
fn text<const N: usize>(s: &str) -> [u16; N] {
    let mut out = [0; N];
    for (d, c) in out[..N - 1].iter_mut().zip(s.encode_utf16()) {
        *d = c;
    }
    out
}

struct Key(u64);

impl Drop for Key {
    fn drop(&mut self) {
        reg::RegCloseKey(nt_types::narrow(self.0));
    }
}

impl Key {
    fn open(parent: u64, name: u64) -> Result<Key, u32> {
        let mut h = 0u64;
        let parent = nt_types::narrow(parent);
        match reg::RegOpenKeyExW(parent, nt_types::narrow(name), 0, KEY_READ, nt_types::narrow(addr_of(&mut h))) {
            SUCCESS => Ok(Key(h)),
            e => Err(e),
        }
    }

    fn zones() -> Result<Key, u32> {
        let mut path: [u16; 64] = text(ZONES);
        Key::open(HKEY_LOCAL_MACHINE, addr_of(&mut path))
    }

    /// The value `name` of type `ty` into `out`; how many bytes it had.
    fn value<T>(&self, name: &str, ty: u32, out: &mut T) -> Result<u32, u32> {
        let mut name: [u16; 16] = text(name);
        let (mut found, mut size) = (0u32, size_of::<T>() as u32);
        let at = |p: u64| nt_types::narrow(p);
        let (t, n) = (at(addr_of(&mut found)), at(addr_of(&mut size)));
        match reg::RegQueryValueExW(at(self.0), at(addr_of(&mut name)), 0, t, at(addr_of(out)), n) {
            SUCCESS if found == ty => Ok(size),
            SUCCESS => Err(INVALID_DATA),
            e => Err(e),
        }
    }
}

/// The time zone in key `name` (NUL-terminated) of the registry's list. One
/// without its `TZI`, `Std` and `Dlt` values is an error (inferred: its
/// value's, or `ERROR_INVALID_DATA` for a wrong type or size).
fn zone(list: &Key, mut name: [u16; 128]) -> Result<DynamicTimeZoneInformation, u32> {
    let key = Key::open(list.0, addr_of(&mut name))?;
    let mut tzi = [0u8; RegTziFormat::SIZE];
    let size = key.value("TZI", REG_BINARY, &mut tzi)?;
    let rules = RegTziFormat::read_from(&tzi).filter(|_| size as usize == tzi.len()).ok_or(INVALID_DATA)?;
    let mut time_zone = TimeZoneInformation::default();
    key.value("Std", REG_SZ, &mut time_zone.standard_name)?;
    key.value("Dlt", REG_SZ, &mut time_zone.daylight_name)?;
    time_zone.bias = rules.bias;
    time_zone.standard_bias = rules.standard_bias;
    time_zone.daylight_bias = rules.daylight_bias;
    time_zone.standard_date = rules.standard_date;
    time_zone.daylight_date = rules.daylight_date;
    Ok(DynamicTimeZoneInformation {
        time_zone,
        time_zone_key_name: name,
        dynamic_daylight_time_disabled: 0,
        _pad0: [0; 3],
    })
}

/// `ERROR_NO_MORE_ITEMS` past the last zone. A registry without the list has
/// no zones.
#[unsafe(no_mangle)]
pub extern "system" fn EnumDynamicTimeZoneInformation(index: u32, out: Ptr) -> u32 {
    const NO_MORE_ITEMS: u32 = 259;
    if out == 0 {
        return INVALID_PARAMETER;
    }
    let list = match Key::zones() {
        Ok(k) => k,
        Err(FILE_NOT_FOUND) => return NO_MORE_ITEMS,
        Err(e) => return e,
    };
    let mut name = [0u16; 128];
    let mut size = name.len() as u32;
    let at = |p: u64| nt_types::narrow(p);
    let (n, s) = (at(addr_of(&mut name)), at(addr_of(&mut size)));
    let e = reg::RegEnumKeyExW(at(list.0), index, n, s, 0, 0, 0, 0);
    if e != SUCCESS {
        return e;
    }
    match zone(&list, name) {
        Ok(z) => {
            GuestPtr::<DynamicTimeZoneInformation>::new(wide(out)).write(z);
            SUCCESS
        }
        Err(e) => e,
    }
}

/// The years of the zone's `Dynamic DST` key; `ERROR_FILE_NOT_FOUND` for a
/// zone without one (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetDynamicTimeZoneInformationEffectiveYears(zone: Ptr, first: Ptr, last: Ptr) -> u32 {
    if zone == 0 || first == 0 || last == 0 {
        return INVALID_PARAMETER;
    }
    let mut name = GuestPtr::<DynamicTimeZoneInformation>::new(wide(zone)).read().time_zone_key_name;
    if name[0] == 0 || !name.contains(&0) {
        return INVALID_PARAMETER;
    }
    let years = (|| {
        let zone = Key::open(Key::zones()?.0, addr_of(&mut name))?;
        let mut sub: [u16; 16] = text("Dynamic DST");
        let years = Key::open(zone.0, addr_of(&mut sub))?;
        let (mut a, mut b) = (0u32, 0u32);
        years.value("FirstEntry", REG_DWORD, &mut a)?;
        years.value("LastEntry", REG_DWORD, &mut b)?;
        Ok((a, b))
    })();
    match years {
        Ok((a, b)) => {
            write_u32(wide(first), a);
            write_u32(wide(last), b);
            SUCCESS
        }
        Err(e) => e,
    }
}
