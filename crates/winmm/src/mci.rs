//! `mciSendCommand`'s answers with no MCI device (D1189): minwine has no MCI
//! driver, so nothing opens and no device ID exists. The codes are
//! `mciapi.h`'s; which one Windows gives a machine without the driver is
//! inferred from their documented meanings.

pub const MCI_OPEN: u32 = 0x803;
pub const MCI_CLOSE: u32 = 0x804;
pub const MCI_SYSINFO: u32 = 0x810;

/// `MCI_ALL_DEVICE_ID`, cut to an `MCIDEVICEID`.
pub const ALL_DEVICES: u32 = u32::MAX;

pub const MCI_OPEN_ELEMENT: u32 = 0x200;
pub const MCI_OPEN_TYPE_ID: u32 = 0x1000;
pub const MCI_OPEN_TYPE: u32 = 0x2000;
pub const MCI_SYSINFO_QUANTITY: u32 = 0x100;
pub const MCI_SYSINFO_NAME: u32 = 0x400;
pub const MCI_SYSINFO_INSTALLNAME: u32 = 0x800;

pub const MCIERR_INVALID_DEVICE_ID: u32 = 257;
pub const MCIERR_INVALID_DEVICE_NAME: u32 = 263;
pub const MCIERR_PARAM_OVERFLOW: u32 = 268;
pub const MCIERR_MISSING_PARAMETER: u32 = 273;
pub const MCIERR_CANNOT_USE_ALL: u32 = 279;
pub const MCIERR_EXTENSION_NOT_FOUND: u32 = 281;
pub const MCIERR_NULL_PARAMETER_BLOCK: u32 = 297;
pub const MCIERR_DEVICE_NOT_INSTALLED: u32 = 306;

/// The standard device types, `MCI_DEVTYPE_FIRST` (513) onwards.
const TYPES: [&str; 11] = [
    "vcr",
    "videodisc",
    "overlay",
    "cdaudio",
    "dat",
    "scanner",
    "animation",
    "digitalvideo",
    "other",
    "waveaudio",
    "sequencer",
];
const FIRST_TYPE: u32 = 513;

/// The device an `MCI_OPEN` asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked<'a> {
    /// `MCI_OPEN_TYPE` with a name (to its `!`, which begins the element).
    Name(&'a [u16]),
    /// `MCI_OPEN_TYPE | MCI_OPEN_TYPE_ID`: the low word of the pointer.
    Type(u32),
    /// An element alone: the device its extension names.
    Element,
    Nothing,
}

/// `MCI_OPEN`'s error: a type Windows knows whose driver is not there, a
/// name it does not know, a file no driver plays, or no device at all.
pub fn open(asked: Asked) -> u32 {
    match asked {
        Asked::Name(name) => {
            let name = name.split(|&c| c == u16::from(b'!')).next().unwrap_or(name);
            let is = |t: &&str| {
                name.len() == t.len()
                    && t.bytes().zip(name).all(|(b, &c)| u8::try_from(c).is_ok_and(|c| c.eq_ignore_ascii_case(&b)))
            };
            if TYPES.iter().any(is) { MCIERR_DEVICE_NOT_INSTALLED } else { MCIERR_INVALID_DEVICE_NAME }
        }
        Asked::Type(id) if (FIRST_TYPE..FIRST_TYPE + TYPES.len() as u32).contains(&id) => MCIERR_DEVICE_NOT_INSTALLED,
        Asked::Type(_) => MCIERR_INVALID_DEVICE_NAME,
        Asked::Element => MCIERR_EXTENSION_NOT_FOUND,
        Asked::Nothing => MCIERR_MISSING_PARAMETER,
    }
}

/// `MCI_SYSINFO` for a name: of all devices at once is refused, and there is
/// no device to name.
pub fn system_name(id: u32, flags: u32) -> u32 {
    if flags & (MCI_SYSINFO_NAME | MCI_SYSINFO_INSTALLNAME) == 0 {
        MCIERR_MISSING_PARAMETER
    } else if id == ALL_DEVICES {
        MCIERR_CANNOT_USE_ALL
    } else {
        MCIERR_INVALID_DEVICE_NAME
    }
}

/// Any other command than `MCI_OPEN` and `MCI_SYSINFO`: no device has an
/// ID, and to stop or close all of none is done.
pub fn command(id: u32, msg: u32) -> u32 {
    match msg {
        MCI_CLOSE if id == ALL_DEVICES => 0,
        _ if id == ALL_DEVICES => MCIERR_CANNOT_USE_ALL,
        _ => MCIERR_INVALID_DEVICE_ID,
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    #[test]
    fn nothing_opens() {
        let name = |s: &str| open(Asked::Name(&s.encode_utf16().collect::<Vec<_>>()));
        assert_eq!(name("cdaudio"), MCIERR_DEVICE_NOT_INSTALLED);
        assert_eq!(name("CDAudio!d:"), MCIERR_DEVICE_NOT_INSTALLED);
        assert_eq!(name("cdaudi"), MCIERR_INVALID_DEVICE_NAME);
        assert_eq!(name(""), MCIERR_INVALID_DEVICE_NAME);
        assert_eq!(open(Asked::Type(516)), MCIERR_DEVICE_NOT_INSTALLED);
        assert_eq!(open(Asked::Type(524)), MCIERR_INVALID_DEVICE_NAME);
        assert_eq!(open(Asked::Element), MCIERR_EXTENSION_NOT_FOUND);
        assert_eq!(system_name(0, MCI_SYSINFO_INSTALLNAME), MCIERR_INVALID_DEVICE_NAME);
        assert_eq!(system_name(ALL_DEVICES, MCI_SYSINFO_NAME), MCIERR_CANNOT_USE_ALL);
        assert_eq!(system_name(1, 0), MCIERR_MISSING_PARAMETER);
        assert_eq!(command(1, MCI_CLOSE), MCIERR_INVALID_DEVICE_ID);
        assert_eq!(command(ALL_DEVICES, MCI_CLOSE), 0);
        assert_eq!(command(ALL_DEVICES, 0x806), MCIERR_CANNOT_USE_ALL);
    }
}
