//! The class key's values for a host card (D845).

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::{AMD, Card, HardwareId, NVIDIA, amd, names, nvidia, write_location};

/// A registry value's data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    Sz(String),
    MultiSz(Vec<String>),
    Qword(u64),
    /// UTF-16 text stored as `REG_BINARY`, as Windows stores
    /// `HardwareInformation.AdapterString` (inferred).
    BinaryText(String),
}

impl Data {
    /// The `REG_*` type.
    pub fn reg_type(&self) -> u32 {
        match self {
            Data::Sz(_) => 1,
            Data::BinaryText(_) => 3,
            Data::MultiSz(_) => 7,
            Data::Qword(_) => 11,
        }
    }

    /// The value's bytes: UTF-16LE text, a `REG_SZ`'s NUL included, a
    /// `REG_MULTI_SZ`'s final empty string included; a `BinaryText`'s
    /// without a NUL.
    pub fn bytes(&self) -> Vec<u8> {
        let utf16 = |s: &str, out: &mut Vec<u8>| out.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        let mut out = Vec::new();
        match self {
            Data::Sz(s) => {
                utf16(s, &mut out);
                out.extend([0, 0]);
            }
            Data::BinaryText(s) => utf16(s, &mut out),
            Data::MultiSz(v) => {
                for s in v {
                    utf16(s, &mut out);
                    out.extend([0, 0]);
                }
                out.extend([0, 0]);
            }
            Data::Qword(q) => out.extend(q.to_le_bytes()),
        }
        out
    }
}

/// The class key's values for `card` (D845), in this order; empty for a
/// card no driver of minwine's describes ([`Card::has_driver`]).
pub fn class_values(card: &Card<'_>) -> Vec<(&'static str, Data)> {
    if !card.has_driver() {
        return Vec::new();
    }
    let s = |v: &str| Data::Sz(v.to_string());
    let (provider, generic, version) = match card.vendor {
        AMD => (amd::PROVIDER, amd::GENERIC_NAME, amd::STORE_VERSION.to_string()),
        NVIDIA => {
            let v = card.nvidia_version.and_then(nvidia::version_of_linux).unwrap_or(0);
            let mut t = String::new();
            let _ = nvidia::windows_version(v, &mut t);
            (nvidia::PROVIDER, nvidia::GENERIC_NAME, t)
        }
        _ => return Vec::new(),
    };
    let name = card.name.unwrap_or(generic);
    let id = HardwareId {
        vendor: card.vendor,
        device: card.device,
        subsys: u32::from(card.subsys_device) << 16 | u32::from(card.subsys_vendor),
        revision: card.revision,
    };
    let mut full = String::new();
    let _ = id.write(&mut full);
    let short = |extra: &str| alloc::format!("PCI\\VEN_{:04X}&DEV_{:04X}{extra}", card.vendor, card.device);
    let hardware_ids = alloc::vec![
        full,
        short(&alloc::format!("&SUBSYS_{:08X}", id.subsys)),
        short(&alloc::format!("&CC_{:06X}", card.class)),
        short(&alloc::format!("&CC_{:04X}", card.class >> 8)),
    ];
    let mut location = String::new();
    let _ = write_location(card.bus, card.slot, card.function, &mut location);
    let mut v = alloc::vec![
        (names::DRIVER_DESC, s(name)),
        (names::PROVIDER_NAME, s(provider)),
        (names::DRIVER_VERSION, Data::Sz(version)),
        (names::MATCHING_DEVICE_ID, Data::Sz(short("").to_ascii_lowercase())),
    ];
    if let Some(bytes) = card.vram {
        v.push((names::MEMORY_SIZE, Data::Qword(bytes)));
    }
    v.push((names::ADAPTER_STRING, Data::BinaryText(name.to_string())));
    v.push((names::HARDWARE_ID, Data::MultiSz(hardware_ids)));
    v.push((names::LOCATION, Data::Sz(location)));
    if card.vendor == AMD {
        v.push((names::RADEON_SOFTWARE_VERSION, s(amd::ADRENALIN)));
        v.push((names::RELEASE_VERSION, s(amd::DRIVER_VERSION)));
    }
    v
}
