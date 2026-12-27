//! `mciSendCommandA` and `mciSendCommandW` with no MCI device (D1189): a
//! program that plays CD audio or a file through MCI learns that the driver
//! is not there. The answers are `crates/winmm`'s (`mci`).

use guest_common::field;
use mm::mci::{self as m, Asked};
use nt_types::abi::{MciOpenParms, MciSysinfoParms};

use crate::base;
use crate::ptr::GuestPtr;
use crate::strings::Str;

/// The characters of a device type name read (the longest name known is 12).
const NAME: usize = 64;

/// The device type's name; how many units.
fn read_name(name: Str, out: &mut [u16; NAME]) -> usize {
    let mut n = 0;
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = name.get(i);
        if *slot == 0 {
            break;
        }
        n = i + 1;
    }
    n
}

/// `MCI_OPEN`, its names UTF-16 when `wide`.
fn open(flags: u32, p: GuestPtr<MciOpenParms>, wide: bool) -> u32 {
    let mut name = [0u16; NAME];
    let asked = if flags & m::MCI_OPEN_TYPE != 0 {
        let kind = nt_types::wide(field!(p, MciOpenParms.device_type).read());
        if flags & m::MCI_OPEN_TYPE_ID != 0 {
            Asked::Type(kind as u32 & 0xFFFF)
        } else if kind == 0 {
            Asked::Nothing
        } else {
            let n = read_name(Str::at(kind, wide), &mut name);
            Asked::Name(&name[..n])
        }
    } else if flags & m::MCI_OPEN_ELEMENT != 0 && field!(p, MciOpenParms.element).read() != 0 {
        Asked::Element
    } else {
        Asked::Nothing
    };
    m::open(asked)
}

/// `mciSendCommand*(IDDevice, uMsg, fdwCommand, dwParam)`: an `MCIERR_*`.
/// `parms` is the address of the block that `msg` takes.
pub fn send_command(id: u32, msg: u32, flags: u32, parms: u64, wide: bool) -> u32 {
    base::once(32768, &[b"restriction winmm-mci absent: no MCI driver; mciSendCommand opens no device (D1189)"]);
    match msg {
        m::MCI_OPEN | m::MCI_SYSINFO if parms == 0 => m::MCIERR_NULL_PARAMETER_BLOCK,
        m::MCI_OPEN => open(flags, GuestPtr::new(parms), wide),
        // The quantity of devices, installed or open: none.
        m::MCI_SYSINFO if flags & m::MCI_SYSINFO_QUANTITY != 0 => {
            let p = GuestPtr::<MciSysinfoParms>::new(parms);
            let ret = GuestPtr::<u32>::new(nt_types::wide(field!(p, MciSysinfoParms.ret).read()));
            if ret.is_null() {
                return m::MCIERR_MISSING_PARAMETER;
            }
            if field!(p, MciSysinfoParms.ret_size).read() < 4 {
                return m::MCIERR_PARAM_OVERFLOW;
            }
            ret.write(0);
            0
        }
        m::MCI_SYSINFO => m::system_name(id, flags),
        _ => m::command(id, msg),
    }
}
