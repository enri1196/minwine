//! The display driver identity (M11, D845 to D848).
//!
//! minwine describes the host's graphics cards as a Windows display driver
//! would, in one place: each card's display class key,
//! `HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\NNNN`,
//! which the NT layer serves in memory (D845). The guest `atiadlxx.dll`
//! reads it and nothing else; `nvapi64.dll` and the 32-bit `nvapi.dll` are
//! DXVK-NVAPI's (D1080, D1170), which asks DXVK. This crate holds what is vendor-specific, so the runtime and
//! the NT layer stay generic (in the spirit of D837):
//!
//! - [`class_values`] (feature `alloc`): the class key's values for a card;
//! - [`amd`]: the Adrenalin release minwine answers as (D846, chosen, not
//!   observed on the host);
//! - [`nvidia`]: the host driver's version in its Windows forms (D847);
//! - [`driver_files`] and [`hidden_files`]: which vendor DLLs a host's
//!   cards make present in `System32` and `SysWOW64` (D848, D1172);
//! - the parsers the guest DLLs share ([`parse_hardware_id`],
//!   [`parse_location`]), which allocate nothing;
//! - [`kmt`]: gdi32's D3DKMT adapter records and answers (D849).

#![no_std]

#[cfg(any(feature = "alloc", test))]
extern crate alloc;

use core::fmt::{self, Write};

/// AMD's PCI vendor id.
pub const AMD: u16 = 0x1002;
/// NVIDIA's PCI vendor id.
pub const NVIDIA: u16 = 0x10DE;

/// `GUID_DEVCLASS_DISPLAY`, as the class key's name spells it.
pub const DISPLAY_CLASS: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";

/// The class key of instance `index`, relative to
/// `HKLM\SYSTEM\CurrentControlSet`: `Control\Class\{...}\0000`.
pub fn class_key(index: u32, out: &mut impl Write) -> fmt::Result {
    write!(out, "Control\\Class\\{DISPLAY_CLASS}\\{index:04}")
}

/// The class key's value names (D845). The first six are the values a
/// Windows display driver's class key has (Learn, "Registering a Display
/// Miniport Driver" and the INF `AddReg` of display drivers); the next
/// two are minwine's copies of the device's own properties (on Windows
/// they are on its `Enum\PCI\...` key); the last two are AMD's (inferred
/// names, not observed in a native run).
pub mod names {
    pub const DRIVER_DESC: &str = "DriverDesc";
    pub const PROVIDER_NAME: &str = "ProviderName";
    pub const DRIVER_VERSION: &str = "DriverVersion";
    pub const MATCHING_DEVICE_ID: &str = "MatchingDeviceId";
    pub const MEMORY_SIZE: &str = "HardwareInformation.qwMemorySize";
    pub const ADAPTER_STRING: &str = "HardwareInformation.AdapterString";
    pub const HARDWARE_ID: &str = "HardwareID";
    pub const LOCATION: &str = "LocationInformation";
    pub const RADEON_SOFTWARE_VERSION: &str = "RadeonSoftwareVersion";
    pub const RELEASE_VERSION: &str = "ReleaseVersion";
}

/// The prefix keys whose values replace the class key's values of the
/// same name for one vendor's cards (D846) are below this one, relative to
/// `HKLM`: `SOFTWARE\minwine\DisplayDriver\VEN_1002`.
pub const OVERRIDE_PARENT: [&str; 3] = ["SOFTWARE", "minwine", "DisplayDriver"];

/// The override key's last component for `vendor`: `VEN_1002`.
pub fn override_name(vendor: u16, out: &mut impl Write) -> fmt::Result {
    write!(out, "VEN_{vendor:04X}")
}

/// The Adrenalin release minwine answers as (D846): chosen, a real
/// release, not the host's (Linux has no Adrenalin). AMD's release notes
/// for "AMD Software: Adrenalin Edition 26.11.2" (last updated November
/// 18th, 2026) give "Driver Version 26.20.29.02" and "Windows Driver
/// Store Version 32.0.32029.2010"; the page and its hash are filed in
/// `docs/m11-evidence/amd-adrenalin-26.11.2.md`.
pub mod amd {
    /// The release, `ADLVersionsInfoX2.strCrimsonVersion` (AGS's
    /// `radeonSoftwareVersion`).
    pub const ADRENALIN: &str = "26.11.2";
    /// The packaging driver version, `strDriverVer` (AGS's
    /// `driverVersion`).
    pub const DRIVER_VERSION: &str = "26.20.29.02";
    /// The class key's `DriverVersion`: the release notes' Windows Driver
    /// Store Version.
    pub const STORE_VERSION: &str = "32.0.32029.2010";
    /// `ProviderName` of AMD's display INFs (inferred from published
    /// device listings).
    pub const PROVIDER: &str = "Advanced Micro Devices, Inc.";
    /// `DriverDesc` when the host has no name for the card: what Windows
    /// shows for AMD's integrated graphics (inferred).
    pub const GENERIC_NAME: &str = "AMD Radeon(TM) Graphics";
}

/// The host NVIDIA driver's version in its Windows forms (D847).
///
/// Documented (NVAPI's `nvapi.h`): `NvAPI_SYS_GetDriverAndBranchVersion`
/// returns the version as an `NvU32` "in the form of" 56577 for 565.77.
/// Inferred, not observed in a native run: the class key's `DriverVersion`
/// is `32.0.1X.YYYY`, its last five digits the `NvU32` (565.77 is
/// `32.0.15.6577`); a Linux minor version of three digits (570.124.04) is
/// taken as 99, since Windows' are two.
pub mod nvidia {
    use core::fmt::{self, Write};

    /// `ProviderName` of NVIDIA's display INFs (inferred).
    pub const PROVIDER: &str = "NVIDIA";
    /// `DriverDesc` when the host has no name for the card (minwine's).
    pub const GENERIC_NAME: &str = "NVIDIA Graphics Device";

    /// The `NvU32` version of a Linux driver version: `565.77` is 56577.
    pub fn version_of_linux(v: &str) -> Option<u32> {
        let mut parts = v.trim().split('.');
        let major: u32 = parts.next()?.parse().ok()?;
        let minor = parts.next()?;
        if major == 0 || major > 9999 || minor.is_empty() || !minor.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let minor: u32 = if minor.len() > 2 { 99 } else { minor.parse().ok()? };
        Some(major * 100 + minor)
    }

    /// The class key's `DriverVersion` of an `NvU32` version:
    /// `32.0.15.6577` for 56577.
    pub fn windows_version(v: u32, out: &mut impl Write) -> fmt::Result {
        write!(out, "32.0.{}.{:04}", 10 + v / 10_000, v % 10_000)
    }
}

/// A host graphics card, as [`class_values`] needs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card<'a> {
    pub vendor: u16,
    pub device: u16,
    pub subsys_vendor: u16,
    pub subsys_device: u16,
    pub revision: u8,
    /// The PCI class code (`0x030000`).
    pub class: u32,
    pub bus: u8,
    pub slot: u8,
    pub function: u8,
    /// The kernel driver bound to it (`amdgpu`, `nvidia`, `nouveau`).
    pub kernel_driver: &'a str,
    /// Its dedicated memory in bytes, when the host says.
    pub vram: Option<u64>,
    /// Its marketing name, when the host has one.
    pub name: Option<&'a str>,
    /// The NVIDIA driver's version (`565.77`), for an NVIDIA card.
    pub nvidia_version: Option<&'a str>,
}

impl Card<'_> {
    /// Does a Windows driver of minwine's describe this card (D848)? An
    /// AMD card always; an NVIDIA card only under NVIDIA's own driver,
    /// which has a version to report.
    pub fn has_driver(&self) -> bool {
        match self.vendor {
            AMD => true,
            NVIDIA => {
                self.kernel_driver == "nvidia" && self.nvidia_version.and_then(nvidia::version_of_linux).is_some()
            }
            _ => false,
        }
    }
}

/// AMD's D3D12 user-mode driver, the DLL whose `AmdExtD3DCreateInterface`
/// AMD GPU Services asks for its extensions (D857).
pub const AMD_D3D12_UMD: &str = "amdxc64.dll";

/// `KMTUMDVERSION_DX12`: the `D3DKMT_UMDFILENAMEINFO.Version` that names
/// an adapter's D3D12 user-mode driver (`d3dkmthk.h`).
pub const UMD_VERSION_DX12: u32 = 3;

/// AMD's FSR 4 provider (D1021, D1022): the DLL behind `amdxc64.dll`'s
/// `IAmdExtFfxApi`, which the user installs and minwine never ships.
pub const AMD_FSR_PROVIDER: &str = "amdxcffx64.dll";

/// NVIDIA Optical Flow API library from DXVK-NVAPI, needed for DLSS Frame
/// Generation (D1269).
pub const NVIDIA_OPTICAL_FLOW: &str = "nvofapi64.dll";

/// NVIDIA's host-driver NGX libraries, linked into `System32` when the host
/// NVIDIA driver provides them (hidden on other hosts, D848, D1269).
pub const NVIDIA_NGX_FILES: [&str; 2] = ["_nvngx.dll", "nvngx.dll"];

/// Registry key under `HKLM\SYSTEM\CurrentControlSet` where NGX and Streamline
/// loaders look up `FullPath` and `NGXPath` for `_nvngx.dll`.
pub const NVIDIA_NGX_KEY: &str = r"Services\nvlddmkm\NGXCore";

/// The vendor DLLs (D848, D857, D1022, D1269): each present in `System32`, or in
/// `SysWOW64` if it is a 32-bit one (`nvapi.dll`, D1172), only when a card of
/// its vendor has a driver.
pub const DRIVER_FILES: [(u16, &str); 8] = [
    (AMD, "atiadlxx.dll"),
    (AMD, AMD_D3D12_UMD),
    (AMD, AMD_FSR_PROVIDER),
    (NVIDIA, "nvapi64.dll"),
    (NVIDIA, "nvapi.dll"),
    (NVIDIA, NVIDIA_OPTICAL_FLOW),
    (NVIDIA, NVIDIA_NGX_FILES[0]),
    (NVIDIA, NVIDIA_NGX_FILES[1]),
];

/// The user-mode driver file of minwine's that a `vendor` card's driver
/// names for UMD version `version` (D857): AMD's D3D12 one. `None` for the
/// others, which minwine does not have, and in a 32-bit program, whose
/// Direct3D 12 minwine does not have either (D1155, D1171).
pub fn umd_file(vendor: u16, version: u32) -> Option<&'static str> {
    (cfg!(target_pointer_width = "64") && vendor == AMD && version == UMD_VERSION_DX12).then_some(AMD_D3D12_UMD)
}

/// The vendor DLLs present for these cards.
pub fn driver_files<'a, 'c: 'a>(
    cards: impl IntoIterator<Item = &'a Card<'c>> + Clone,
) -> impl Iterator<Item = &'static str> {
    DRIVER_FILES
        .into_iter()
        .filter(move |(v, _)| cards.clone().into_iter().any(|c| c.vendor == *v && c.has_driver()))
        .map(|(_, f)| f)
}

/// The vendor DLLs absent for these cards: `System32` and `SysWOW64` hide them.
pub fn hidden_files<'a, 'c: 'a>(
    cards: impl IntoIterator<Item = &'a Card<'c>> + Clone,
) -> impl Iterator<Item = &'static str> {
    DRIVER_FILES
        .into_iter()
        .filter(move |(v, _)| !cards.clone().into_iter().any(|c| c.vendor == *v && c.has_driver()))
        .map(|(_, f)| f)
}

/// A device's PCI hardware id, the first of its `HardwareID` strings:
/// `PCI\VEN_1002&DEV_7A11&SUBSYS_0B361002&REV_C1` (Learn, "Identifiers
/// for PCI Devices").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HardwareId {
    pub vendor: u16,
    pub device: u16,
    /// The subsystem id as the id spells it: device, then vendor.
    pub subsys: u32,
    pub revision: u8,
}

impl HardwareId {
    /// `PCI\VEN_1002&DEV_7A11&SUBSYS_0B361002&REV_C1`.
    pub fn write(&self, out: &mut impl Write) -> fmt::Result {
        write!(
            out,
            "PCI\\VEN_{:04X}&DEV_{:04X}&SUBSYS_{:08X}&REV_{:02X}",
            self.vendor, self.device, self.subsys, self.revision
        )
    }
}

/// The hex digits after `tag` in `s`, up to `max` of them.
fn hex_after(s: &str, tag: &str, max: usize) -> Option<u32> {
    let at = s.find(tag)? + tag.len();
    let digits: &str = &s[at..];
    let n = digits.bytes().take(max).take_while(u8::is_ascii_hexdigit).count();
    if n == 0 {
        return None;
    }
    u32::from_str_radix(&digits[..n], 16).ok()
}

/// Parse a hardware id ([`HardwareId::write`]'s form, any case).
pub fn parse_hardware_id(s: &str) -> Option<HardwareId> {
    let s = s.trim();
    if !s.get(..4)?.eq_ignore_ascii_case("PCI\\") {
        return None;
    }
    let mut up = [0u8; 128];
    let b = s.as_bytes();
    if b.len() > up.len() {
        return None;
    }
    for (d, c) in up.iter_mut().zip(b) {
        *d = c.to_ascii_uppercase();
    }
    let s = core::str::from_utf8(&up[..b.len()]).ok()?;
    Some(HardwareId {
        vendor: hex_after(s, "VEN_", 4)? as u16,
        device: hex_after(s, "DEV_", 4)? as u16,
        subsys: hex_after(s, "SUBSYS_", 8).unwrap_or(0),
        revision: hex_after(s, "REV_", 2).unwrap_or(0) as u8,
    })
}

/// A PCI device's `LocationInformation`: `PCI bus 3, device 0, function 0`.
pub fn write_location(bus: u8, slot: u8, function: u8, out: &mut impl Write) -> fmt::Result {
    write!(out, "PCI bus {bus}, device {slot}, function {function}")
}

/// Parse a `LocationInformation` ([`write_location`]'s form).
pub fn parse_location(s: &str) -> Option<(u32, u32, u32)> {
    let mut nums = [0u32; 3];
    let mut it = s.trim().strip_prefix("PCI bus ")?.split(',');
    for (i, (part, tag)) in
        [(it.next()?, ""), (it.next()?, "device "), (it.next()?, "function ")].into_iter().enumerate()
    {
        nums[i] = part.trim().strip_prefix(tag)?.parse().ok()?;
    }
    it.next().is_none().then_some((nums[0], nums[1], nums[2]))
}

/// A fixed-size text buffer for `core::fmt` without an allocator (the
/// guest DLLs' formatting).
#[derive(Clone, Copy)]
pub struct Text<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> Default for Text<N> {
    fn default() -> Self {
        Text { bytes: [0; N], len: 0 }
    }
}

impl<const N: usize> fmt::Debug for Text<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl<const N: usize> Text<N> {
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl<const N: usize> Write for Text<N> {
    /// Fails, writing nothing of `s`, when it does not fit.
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.len.checked_add(s.len()).filter(|&e| e <= N).ok_or(fmt::Error)?;
        self.bytes[self.len..end].copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

pub mod kmt;

#[cfg(any(feature = "alloc", test))]
mod class;
#[cfg(any(feature = "alloc", test))]
pub use class::{Data, class_values};

#[cfg(test)]
mod tests;
