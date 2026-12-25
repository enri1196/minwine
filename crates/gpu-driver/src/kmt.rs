//! gdi32's D3DKMT adapter answers (D849): `D3DKMTEnumAdapters`' and
//! `D3DKMTEnumAdapters2`' records and `D3DKMTQueryAdapterInfo`'s, built
//! from a display adapter's class key (D845) and the host card behind its
//! LUID (D825). Here so the host can test them; gdi32 copies the caller's
//! buffer in and the answer out.
//!
//! The layouts are `d3dkmthk.h`'s (Learn, "d3dkmthk.h"); the type numbers
//! Microsoft's own metadata's (win32metadata, as the `windows-sys` crate
//! lists them: Learn's enumeration page gives the names only). The values
//! marked inferred are minwine's reading, not observed in a native run.

use nt_types::abi::{
    AmdUmdPrivateIds, D3dkmtAdapterAddress, D3dkmtAdapterInfo, D3dkmtAdapterRegistryInfo, D3dkmtQueryDeviceIds,
    D3dkmtSegmentGroupSizeInfo, D3dkmtSegmentSizeInfo, Luid, Plain,
};

use crate::{AMD, HardwareId, NVIDIA, umd_file};

pub const SUCCESS: u32 = 0;
pub const INVALID_PARAMETER: u32 = 0xC000_000D;
pub const NOT_SUPPORTED: u32 = 0xC000_00BB;
pub const BUFFER_TOO_SMALL: u32 = 0xC000_0023;
pub const NO_MEMORY: u32 = 0xC000_0017;

/// `MAX_ENUM_ADAPTERS`: the length of `D3DKMT_ENUMADAPTERS.Adapters`.
pub const MAX_ENUM_ADAPTERS: usize = 16;

/// The `KMTQUERYADAPTERINFOTYPE` values minwine answers.
pub mod qai {
    /// The user-mode driver's private data (D1021): AMD's record only.
    pub const UMDRIVERPRIVATE: u32 = 0;
    /// `D3DKMT_UMDFILENAMEINFO` (D857).
    pub const UMDRIVERNAME: u32 = 1;
    /// `D3DKMT_SEGMENTSIZEINFO`.
    pub const GETSEGMENTSIZE: u32 = 3;
    /// `D3DKMT_ADAPTERADDRESS`.
    pub const ADAPTERADDRESS: u32 = 6;
    /// `D3DKMT_ADAPTERREGISTRYINFO`.
    pub const ADAPTERREGISTRYINFO: u32 = 8;
    /// A `D3DKMT_DRIVERVERSION` (`KMT_DRIVERVERSION_WDDM_*`).
    pub const DRIVERVERSION: u32 = 13;
    /// `D3DKMT_ADAPTERTYPE`.
    pub const ADAPTERTYPE: u32 = 15;
    /// `D3DKMT_UMD_DRIVER_VERSION`.
    pub const UMD_DRIVER_VERSION: u32 = 18;
    /// `D3DKMT_PHYSICAL_ADAPTER_COUNT`.
    pub const PHYSICALADAPTERCOUNT: u32 = 30;
    /// `D3DKMT_QUERY_DEVICE_IDS`.
    pub const PHYSICALADAPTERDEVICEIDS: u32 = 31;
    /// `D3DKMT_SEGMENTGROUPSIZEINFO`.
    pub const GETSEGMENTGROUPSIZE: u32 = 42;
    /// `D3DKMT_KMD_DRIVER_VERSION`.
    pub const KMD_DRIVER_VERSION: u32 = 49;
    /// `D3DKMT_WDDM_2_7_CAPS`: hardware-accelerated GPU scheduling, for an
    /// NVIDIA card only (D1269). Streamline reads `HwSchEnabled`.
    pub const WDDM_2_7_CAPS: u32 = 70;
}

/// `D3DKMT_WDDM_2_7_CAPS` bitfields (`d3dkmthk.h`).
pub mod wddm_2_7_caps {
    pub const HW_SCH_SUPPORTED: u32 = 1 << 0;
    pub const HW_SCH_ENABLED: u32 = 1 << 1;
    pub const HW_SCH_ENABLED_BY_DEFAULT: u32 = 1 << 2;
}

/// `KMT_DRIVERVERSION_WDDM_3_2`: the newest model Windows 11 24H2
/// (10.0.26100, minwine's version) defines, which a current AMD or NVIDIA
/// driver reports there (inferred, D849).
pub const WDDM: u32 = 3200;

/// `D3DKMT_ADAPTERTYPE`'s bits.
pub mod adapter_type {
    pub const RENDER_SUPPORTED: u32 = 1;
    pub const DISPLAY_SUPPORTED: u32 = 2;
    pub const POST_DEVICE: u32 = 8;
}

/// What a display adapter's answers come from.
#[derive(Clone, Copy, Debug)]
pub struct Adapter<'a> {
    /// The class key's first `HardwareID` (D845).
    pub id: HardwareId,
    /// Its PCI bus, device and function.
    pub bus: u32,
    pub slot: u32,
    pub function: u32,
    /// The card's PCI class code (`0x030000`).
    pub pci_class: u32,
    /// The firmware's boot display card (sysfs `boot_vga`).
    pub boot_vga: bool,
    /// The class key's `DriverDesc` and `DriverVersion`.
    pub name: &'a str,
    pub driver_version: &'a str,
    /// The class key's `HardwareInformation.qwMemorySize`, when present.
    pub memory: Option<u64>,
    /// The system memory it may share, in bytes.
    pub shared_memory: u64,
    /// The Windows directory (`KUSER_SHARED_DATA.NtSystemRoot`, UTF-16
    /// without its NUL): the user-mode driver's path starts with it (D857).
    pub system_root: &'a [u16],
    /// An AMD card's GPU family and external revision from the host's
    /// amdgpu driver (D1021); 0 when not known.
    pub amd_family: u32,
    pub amd_revision: u32,
}

/// `MAX_PATH`: the length of `D3DKMT_UMDFILENAMEINFO.UmdFileName`.
const MAX_PATH: usize = 260;

/// `D3DKMT_UMDFILENAMEINFO`: `KMTUMDVERSION Version` (in), then `WCHAR
/// UmdFileName[MAX_PATH]` (out).
pub const UMD_FILE_NAME_INFO_SIZE: usize = 4 + 2 * MAX_PATH;

/// `KMTQAITYPE_UMDRIVERPRIVATE`'s record on an AMD card (D1021): its size,
/// and the offset of the card's [`AmdUmdPrivateIds`] (the GPU family at
/// 0xa04, the external revision at 0xa08). Inferred, not observed: from
/// the reverse engineering in GloriousEggroll's Proton patches, read for
/// behaviour only. The rest of the record is zero.
pub const AMD_UMD_PRIVATE_SIZE: usize = 0x4360;
pub const AMD_UMD_PRIVATE_IDS: usize = 0xA04;

/// The size `D3DKMTQueryAdapterInfo`'s buffer must have for `ty`; `None`
/// for a type minwine does not answer. `KMTQAITYPE_UMDRIVERPRIVATE`'s is
/// AMD's (the only vendor minwine answers it for).
pub fn size_of(ty: u32) -> Option<usize> {
    Some(match ty {
        qai::UMDRIVERPRIVATE => AMD_UMD_PRIVATE_SIZE,
        qai::UMDRIVERNAME => UMD_FILE_NAME_INFO_SIZE,
        qai::GETSEGMENTSIZE => D3dkmtSegmentSizeInfo::SIZE,
        qai::ADAPTERADDRESS => D3dkmtAdapterAddress::SIZE,
        qai::ADAPTERREGISTRYINFO => D3dkmtAdapterRegistryInfo::SIZE,
        qai::DRIVERVERSION | qai::ADAPTERTYPE | qai::PHYSICALADAPTERCOUNT | qai::WDDM_2_7_CAPS => u32::SIZE,
        qai::UMD_DRIVER_VERSION | qai::KMD_DRIVER_VERSION => u64::SIZE,
        qai::PHYSICALADAPTERDEVICEIDS => D3dkmtQueryDeviceIds::SIZE,
        qai::GETSEGMENTGROUPSIZE => D3dkmtSegmentGroupSizeInfo::SIZE,
        _ => return None,
    })
}

/// A file version `a.b.c.d` as Windows packs it in 64 bits (each part 16
/// bits, `a` highest): the class key's `DriverVersion`
/// (`32.0.32029.2010`) as `D3DKMT_UMD_DRIVER_VERSION` holds it
/// (inferred).
pub fn version_quad(s: &str) -> Option<u64> {
    let mut v = 0u64;
    let mut n = 0;
    for part in s.trim().split('.') {
        let p: u16 = part.parse().ok()?;
        v = v << 16 | u64::from(p);
        n += 1;
    }
    (n == 4).then_some(v)
}

/// `D3DKMTQueryAdapterInfo` of type `ty` for `a`, in the caller's buffer
/// `data` (its input fields already there): the NTSTATUS.
///
/// - A type minwine does not answer: `STATUS_NOT_SUPPORTED`.
/// - A buffer not of the type's size, or a physical adapter index other
///   than 0 (each adapter is one physical adapter):
///   `STATUS_INVALID_PARAMETER` (inferred).
/// - `KMTQAITYPE_UMDRIVERNAME` for a user-mode driver minwine does not
///   have (any but an AMD card's D3D12 one, and that one in a 32-bit
///   program, D1171): `STATUS_NOT_SUPPORTED` (D857).
/// - `KMTQAITYPE_UMDRIVERPRIVATE`: see [`umd_private`].
/// - `KMTQAITYPE_WDDM_2_7_CAPS` for any card but an NVIDIA one:
///   `STATUS_NOT_SUPPORTED` (D1269).
pub fn query(a: &Adapter<'_>, ty: u32, data: &mut [u8]) -> u32 {
    if ty == qai::UMDRIVERPRIVATE {
        return match umd_private(a, data.len()) {
            Ok(ids) => {
                data.fill(0);
                ids.write_to(&mut data[AMD_UMD_PRIVATE_IDS..]);
                SUCCESS
            }
            Err(st) => st,
        };
    }
    let Some(size) = size_of(ty) else { return NOT_SUPPORTED };
    if data.len() != size {
        return INVALID_PARAMETER;
    }
    if ty == qai::UMDRIVERNAME {
        return umd_file_name(a, data);
    }
    let dedicated = a.memory.unwrap_or(0);
    // DedicatedSystemMemorySize 0: no carve-out is known.
    let sizes = D3dkmtSegmentSizeInfo {
        dedicated_video_memory_size: dedicated,
        dedicated_system_memory_size: 0,
        shared_system_memory_size: a.shared_memory,
    };
    match ty {
        qai::GETSEGMENTSIZE => sizes.write_to(data),
        qai::ADAPTERADDRESS => {
            D3dkmtAdapterAddress { bus_number: a.bus, device_number: a.slot, function_number: a.function }
                .write_to(data)
        }
        qai::ADAPTERREGISTRYINFO => {
            // AdapterString is the class key's name; BiosString, DacType
            // and ChipType are the miniport's own, which minwine has not.
            let mut r = D3dkmtAdapterRegistryInfo::default();
            let room = r.adapter_string.len() - 1;
            for (d, u) in r.adapter_string.iter_mut().zip(a.name.encode_utf16().take(room)) {
                *d = u;
            }
            r.write_to(data);
        }
        qai::DRIVERVERSION => WDDM.write_to(data),
        qai::ADAPTERTYPE => {
            // Every card renders; a VGA-compatible one (PCI class 0x0300)
            // has outputs, a 3D controller (0x0302) none; the boot display
            // card is the POST device (inferred).
            let mut v = adapter_type::RENDER_SUPPORTED;
            if a.pci_class >> 8 == 0x0300 {
                v |= adapter_type::DISPLAY_SUPPORTED;
            }
            if a.boot_vga {
                v |= adapter_type::POST_DEVICE;
            }
            v.write_to(data);
        }
        qai::UMD_DRIVER_VERSION | qai::KMD_DRIVER_VERSION => {
            let Some(v) = version_quad(a.driver_version) else { return NOT_SUPPORTED };
            v.write_to(data);
        }
        qai::PHYSICALADAPTERCOUNT => 1u32.write_to(data),
        // A listed NVIDIA card runs under NVIDIA's own driver (D845).
        qai::WDDM_2_7_CAPS if a.id.vendor == NVIDIA => {
            (wddm_2_7_caps::HW_SCH_SUPPORTED
                | wddm_2_7_caps::HW_SCH_ENABLED
                | wddm_2_7_caps::HW_SCH_ENABLED_BY_DEFAULT)
                .write_to(data);
        }
        qai::PHYSICALADAPTERDEVICEIDS => {
            let Some(q) = D3dkmtQueryDeviceIds::read_from(data) else { return INVALID_PARAMETER };
            if q.physical_adapter_index != 0 {
                return INVALID_PARAMETER;
            }
            // BusType is not known: 0.
            D3dkmtQueryDeviceIds {
                physical_adapter_index: 0,
                vendor_id: u32::from(a.id.vendor),
                device_id: u32::from(a.id.device),
                sub_vendor_id: a.id.subsys & 0xFFFF,
                sub_system_id: a.id.subsys >> 16,
                revision_id: u32::from(a.id.revision),
                bus_type: 0,
            }
            .write_to(data);
        }
        qai::GETSEGMENTGROUPSIZE => {
            let Some(q) = D3dkmtSegmentGroupSizeInfo::read_from(data) else { return INVALID_PARAMETER };
            if q.physical_adapter_index != 0 {
                return INVALID_PARAMETER;
            }
            D3dkmtSegmentGroupSizeInfo {
                legacy_info: sizes,
                local_memory: dedicated,
                non_local_memory: a.shared_memory,
                ..D3dkmtSegmentGroupSizeInfo::default()
            }
            .write_to(data);
        }
        _ => return NOT_SUPPORTED,
    }
    SUCCESS
}

/// `KMTQAITYPE_UMDRIVERPRIVATE` (D1021) of a buffer of `len` bytes: the
/// card's ids to write at [`AMD_UMD_PRIVATE_IDS`] of a record otherwise
/// zero, or the status.
///
/// - Any card but an AMD one: `STATUS_NOT_SUPPORTED` (minwine has no other
///   vendor's driver).
/// - A buffer not of [`AMD_UMD_PRIVATE_SIZE`]: `STATUS_INVALID_PARAMETER`
///   (inferred).
/// - An AMD card whose family the host did not tell: `STATUS_NOT_SUPPORTED`
///   (the values are the card's own or none).
pub fn umd_private(a: &Adapter<'_>, len: usize) -> Result<AmdUmdPrivateIds, u32> {
    if a.id.vendor != AMD {
        return Err(NOT_SUPPORTED);
    }
    if len != AMD_UMD_PRIVATE_SIZE {
        return Err(INVALID_PARAMETER);
    }
    if a.amd_family == 0 {
        return Err(NOT_SUPPORTED);
    }
    Ok(AmdUmdPrivateIds { family: a.amd_family, revision: a.amd_revision })
}

/// `KMTQAITYPE_UMDRIVERNAME` (D857): the full path of the user-mode driver
/// of the `Version` in `data`, `<NtSystemRoot>\System32\<file>`, with its
/// NUL; the rest of `UmdFileName` is zeroed and `Version` kept. Windows
/// answers its driver store's path (`DriverStore\FileRepository\...`,
/// inferred); minwine's driver DLLs are in `System32`. Only AMD's D3D12
/// driver is minwine's: any other is `STATUS_NOT_SUPPORTED`, as is a path
/// longer than `MAX_PATH`.
fn umd_file_name(a: &Adapter<'_>, data: &mut [u8]) -> u32 {
    let version = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    let Some(file) = umd_file(a.id.vendor, version) else { return NOT_SUPPORTED };
    let mut name = [0u16; MAX_PATH];
    let parts = a.system_root.iter().copied().chain("\\System32\\".encode_utf16()).chain(file.encode_utf16());
    for (n, u) in parts.enumerate() {
        // One unit is left for the NUL.
        if n == MAX_PATH - 1 {
            return NOT_SUPPORTED;
        }
        name[n] = u;
    }
    for (d, u) in data[4..].as_chunks_mut::<2>().0.iter_mut().zip(name) {
        *d = u.to_le_bytes();
    }
    SUCCESS
}

/// A `D3DKMT_ADAPTERINFO` record: no precise present regions preferred
/// (inferred).
pub fn adapter_info(handle: u32, luid: u64, sources: u32) -> D3dkmtAdapterInfo {
    D3dkmtAdapterInfo {
        h_adapter: handle,
        adapter_luid: Luid::from_u64(luid),
        num_of_sources: sources,
        precise_present_regions_preferred: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `C:\Windows`, as `NtSystemRoot` holds it.
    const ROOT: [u16; 10] = [0x43, 0x3A, 0x5C, 0x57, 0x69, 0x6E, 0x64, 0x6F, 0x77, 0x73];

    fn card() -> Adapter<'static> {
        Adapter {
            id: HardwareId { vendor: 0x1002, device: 0x7A11, subsys: 0x0B36_1002, revision: 0xC1 },
            bus: 10,
            slot: 0,
            function: 0,
            pci_class: 0x03_0000,
            boot_vga: true,
            name: "AMD Radeon Test GPU",
            driver_version: "32.0.32029.2010",
            memory: Some(12_868_124_672),
            shared_memory: 8 << 30,
            system_root: &ROOT,
            amd_family: 0x98,
            amd_revision: 0x51,
        }
    }

    fn ask(a: &Adapter<'_>, ty: u32, len: usize) -> (u32, [u8; AMD_UMD_PRIVATE_SIZE + 16]) {
        let mut b = [0xAAu8; AMD_UMD_PRIVATE_SIZE + 16];
        let st = query(a, ty, &mut b[..len]);
        (st, b)
    }

    /// The answer to `ty`, of the type's own layout.
    fn answer<T: Plain>(a: &Adapter<'_>, ty: u32) -> T {
        let (st, b) = ask(a, ty, T::SIZE);
        assert_eq!(st, SUCCESS, "type {ty}");
        T::read_from(&b).unwrap()
    }

    /// The answer to `ty` given `input` (a physical adapter index).
    fn answer_to<T: Plain>(a: &Adapter<'_>, ty: u32, input: T) -> (u32, T) {
        let mut b = [0xAAu8; 64];
        input.write_to(&mut b);
        let st = query(a, ty, &mut b[..T::SIZE]);
        (st, T::read_from(&b).unwrap())
    }

    #[test]
    fn the_answered_types_have_their_layouts() {
        let a = card();
        let address: D3dkmtAdapterAddress = answer(&a, qai::ADAPTERADDRESS);
        assert_eq!(address, D3dkmtAdapterAddress { bus_number: 10, device_number: 0, function_number: 0 });
        let sizes: D3dkmtSegmentSizeInfo = answer(&a, qai::GETSEGMENTSIZE);
        let expected = D3dkmtSegmentSizeInfo {
            dedicated_video_memory_size: 12_868_124_672,
            dedicated_system_memory_size: 0,
            shared_system_memory_size: 8 << 30,
        };
        assert_eq!(sizes, expected);
        assert_eq!(answer::<u32>(&a, qai::DRIVERVERSION), 3200);
        assert_eq!(answer::<u32>(&a, qai::ADAPTERTYPE), 0b1011, "render, display, POST");
        let three_d = Adapter { pci_class: 0x03_0200, boot_vga: false, ..card() };
        assert_eq!(answer::<u32>(&three_d, qai::ADAPTERTYPE), 1, "a 3D controller renders only");
        assert_eq!(answer::<u64>(&a, qai::UMD_DRIVER_VERSION), 0x0020_0000_7D1D_07DA);
        assert_eq!(answer::<u64>(&a, qai::KMD_DRIVER_VERSION), 0x0020_0000_7D1D_07DA);
        assert_eq!(answer::<u32>(&a, qai::PHYSICALADAPTERCOUNT), 1);
        let (st, ids) = answer_to(&a, qai::PHYSICALADAPTERDEVICEIDS, D3dkmtQueryDeviceIds::default());
        let want = D3dkmtQueryDeviceIds {
            physical_adapter_index: 0,
            vendor_id: 0x1002,
            device_id: 0x7A11,
            sub_vendor_id: 0x1002,
            sub_system_id: 0x0B36,
            revision_id: 0xC1,
            bus_type: 0,
        };
        assert_eq!((st, ids), (SUCCESS, want));
        let (st, g) = answer_to(&a, qai::GETSEGMENTGROUPSIZE, D3dkmtSegmentGroupSizeInfo::default());
        let want = D3dkmtSegmentGroupSizeInfo {
            legacy_info: expected,
            local_memory: 12_868_124_672,
            non_local_memory: 8 << 30,
            ..D3dkmtSegmentGroupSizeInfo::default()
        };
        assert_eq!((st, g), (SUCCESS, want));
        let r: D3dkmtAdapterRegistryInfo = answer(&a, qai::ADAPTERREGISTRYINFO);
        let name: alloc::vec::Vec<u16> = r.adapter_string.iter().copied().take_while(|&u| u != 0).collect();
        assert_eq!(alloc::string::String::from_utf16(&name).unwrap(), "AMD Radeon Test GPU");
        let empty = [r.bios_string, r.dac_type, r.chip_type];
        assert!(empty.iter().flatten().all(|&u| u == 0), "BIOS, DAC and chip strings empty");
    }

    #[test]
    fn bad_sizes_indexes_and_types_are_refused() {
        let a = card();
        for (ty, size) in [
            (qai::ADAPTERADDRESS, 12),
            (qai::GETSEGMENTSIZE, 24),
            (qai::ADAPTERREGISTRYINFO, 2080),
            (qai::UMDRIVERNAME, 524),
        ] {
            assert_eq!(size_of(ty), Some(size));
            assert_eq!(ask(&a, ty, size - 1).0, INVALID_PARAMETER, "type {ty} short");
            assert_eq!(ask(&a, ty, size + 1).0, INVALID_PARAMETER, "type {ty} long");
            assert_eq!(ask(&a, ty, 0).0, INVALID_PARAMETER, "type {ty} empty");
        }
        let one = D3dkmtQueryDeviceIds { physical_adapter_index: 1, ..D3dkmtQueryDeviceIds::default() };
        assert_eq!(answer_to(&a, qai::PHYSICALADAPTERDEVICEIDS, one).0, INVALID_PARAMETER, "physical adapter 1");
        let one = D3dkmtSegmentGroupSizeInfo { physical_adapter_index: 1, ..D3dkmtSegmentGroupSizeInfo::default() };
        assert_eq!(answer_to(&a, qai::GETSEGMENTGROUPSIZE, one).0, INVALID_PARAMETER);
        // WDDM_2_0_CAPS (24), an unknown value.
        for ty in [4, 17, 24, 1000, u32::MAX] {
            assert_eq!(ask(&a, ty, 4).0, NOT_SUPPORTED, "type {ty}");
        }
        // UMDRIVERPRIVATE (0): AMD's size only, D1021.
        assert_eq!(size_of(qai::UMDRIVERPRIVATE), Some(0x4360));
        for len in [0, 4, 0x4360 - 1, 0x4360 + 1] {
            assert_eq!(ask(&a, qai::UMDRIVERPRIVATE, len).0, INVALID_PARAMETER, "{len} bytes");
        }
        let unversioned = Adapter { driver_version: "26.11", ..card() };
        assert_eq!(ask(&unversioned, qai::UMD_DRIVER_VERSION, 8).0, NOT_SUPPORTED);
        let no_size = Adapter { memory: None, ..card() };
        assert_eq!(answer::<D3dkmtSegmentSizeInfo>(&no_size, qai::GETSEGMENTSIZE).dedicated_video_memory_size, 0);
    }

    /// `KMTQAITYPE_UMDRIVERNAME` for UMD `version`: the status, the
    /// `Version` field after the call, the name up to its NUL, and whether
    /// every unit after the NUL is 0.
    fn umd(a: &Adapter<'_>, version: u32) -> (u32, u32, alloc::string::String, bool) {
        let mut b = [0xAAu8; UMD_FILE_NAME_INFO_SIZE];
        b[..4].copy_from_slice(&version.to_le_bytes());
        let st = query(a, qai::UMDRIVERNAME, &mut b);
        let units: alloc::vec::Vec<u16> = b[4..].as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
        let n = units.iter().position(|&u| u == 0).unwrap_or(units.len());
        let rest_zero = units[n..].iter().all(|&u| u == 0);
        let v = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        (st, v, alloc::string::String::from_utf16_lossy(&units[..n]), rest_zero)
    }

    /// D857: an AMD card's D3D12 user-mode driver is minwine's
    /// `System32\amdxc64.dll`; its other versions and other vendors' are
    /// not supported, the buffer left as it was.
    #[test]
    fn the_umd_name_is_amds_d3d12_driver_in_system32() {
        let a = card();
        let (st, v, name, rest_zero) = umd(&a, crate::UMD_VERSION_DX12);
        assert_eq!((st, v, name.as_str(), rest_zero), (SUCCESS, 3, "C:\\Windows\\System32\\amdxc64.dll", true));
        for version in [0, 1, 2, 4, u32::MAX] {
            let (st, v, name, _) = umd(&a, version);
            assert_eq!((st, v), (NOT_SUPPORTED, version), "version {version}");
            assert!(name.chars().all(|c| c == '\u{AAAA}'), "the buffer is untouched");
        }
        for vendor in [0x10DE, 0x8086] {
            let other = Adapter { id: HardwareId { vendor, ..card().id }, ..card() };
            assert_eq!(umd(&other, 3).0, NOT_SUPPORTED, "vendor {vendor:#x}");
        }
        // A Windows directory too long for MAX_PATH with the file's name.
        let long = [0x41u16; 240];
        assert_eq!(umd(&Adapter { system_root: &long, ..card() }, 3).0, NOT_SUPPORTED);
        let fits = [0x41u16; 259 - 21];
        assert_eq!(umd(&Adapter { system_root: &fits, ..card() }, 3).0, SUCCESS, "259 units and the NUL");
    }

    /// D1021: KMTQAITYPE_UMDRIVERPRIVATE of an AMD card is AMD's record,
    /// zero but for amdgpu's family and external revision; another
    /// vendor's card, or an AMD card the host told nothing of, is not
    /// supported, the buffer left as it was.
    #[test]
    fn the_umd_private_data_is_amd_s_record() {
        let (st, b) = ask(&card(), qai::UMDRIVERPRIVATE, AMD_UMD_PRIVATE_SIZE);
        assert_eq!(st, SUCCESS);
        let word = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        assert_eq!((word(0xA04), word(0xA08)), (0x98, 0x51));
        let others = b[..AMD_UMD_PRIVATE_SIZE].iter().enumerate().filter(|(i, _)| !(0xA04..0xA0C).contains(i));
        assert!(others.clone().all(|(_, &v)| v == 0), "the rest is zero");
        assert!(b[AMD_UMD_PRIVATE_SIZE..].iter().all(|&v| v == 0xAA), "nothing past the buffer");
        for vendor in [0x10DE, 0x8086] {
            let other = Adapter { id: HardwareId { vendor, ..card().id }, ..card() };
            for len in [4, AMD_UMD_PRIVATE_SIZE] {
                let (st, b) = ask(&other, qai::UMDRIVERPRIVATE, len);
                assert_eq!(st, NOT_SUPPORTED, "vendor {vendor:#x}, {len} bytes");
                assert!(b.iter().all(|&v| v == 0xAA));
            }
        }
        let unknown = Adapter { amd_family: 0, amd_revision: 0, ..card() };
        assert_eq!(ask(&unknown, qai::UMDRIVERPRIVATE, AMD_UMD_PRIVATE_SIZE).0, NOT_SUPPORTED);
        assert_eq!(umd_private(&card(), AMD_UMD_PRIVATE_SIZE), Ok(AmdUmdPrivateIds { family: 0x98, revision: 0x51 }));
    }

    /// D1269: hardware scheduling is supported and enabled on an NVIDIA
    /// card; another vendor's is not supported, the buffer left as it was.
    #[test]
    fn hardware_scheduling_is_nvidia_s_only() {
        let nvidia = Adapter { id: HardwareId { vendor: 0x10DE, ..card().id }, ..card() };
        assert_eq!(answer::<u32>(&nvidia, qai::WDDM_2_7_CAPS), 0b111);
        for len in [0, 3, 5] {
            assert_eq!(ask(&nvidia, qai::WDDM_2_7_CAPS, len).0, INVALID_PARAMETER, "{len} bytes");
        }
        for vendor in [0x1002, 0x8086] {
            let other = Adapter { id: HardwareId { vendor, ..card().id }, ..card() };
            let (st, b) = ask(&other, qai::WDDM_2_7_CAPS, 4);
            assert_eq!(st, NOT_SUPPORTED, "vendor {vendor:#x}");
            assert!(b.iter().all(|&v| v == 0xAA));
        }
    }

    #[test]
    fn records_and_versions() {
        let r = adapter_info(0x4000_0040, 0x1001, 2);
        let want = D3dkmtAdapterInfo {
            h_adapter: 0x4000_0040,
            adapter_luid: Luid { low_part: 0x1001, high_part: 0 },
            num_of_sources: 2,
            precise_present_regions_preferred: 0,
        };
        assert_eq!(r, want);
        assert_eq!(version_quad("32.0.15.6577"), Some(0x0020_0000_000F_19B1));
        for bad in ["", "32.0.15", "32.0.15.6577.1", "32.0.x.1", "32.0.15.70000"] {
            assert_eq!(version_quad(bad), None, "{bad:?}");
        }
    }
}
