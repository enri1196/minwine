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
    D3dkmtAdapterAddress, D3dkmtAdapterInfo, D3dkmtAdapterRegistryInfo, D3dkmtQueryDeviceIds,
    D3dkmtSegmentGroupSizeInfo, D3dkmtSegmentSizeInfo, Luid, Plain,
};

use crate::HardwareId;

pub const SUCCESS: u32 = 0;
pub const INVALID_PARAMETER: u32 = 0xC000_000D;
pub const NOT_SUPPORTED: u32 = 0xC000_00BB;
pub const BUFFER_TOO_SMALL: u32 = 0xC000_0023;
pub const NO_MEMORY: u32 = 0xC000_0017;

/// `MAX_ENUM_ADAPTERS`: the length of `D3DKMT_ENUMADAPTERS.Adapters`.
pub const MAX_ENUM_ADAPTERS: usize = 16;

/// The `KMTQUERYADAPTERINFOTYPE` values minwine answers.
pub mod qai {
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
}

/// The size `D3DKMTQueryAdapterInfo`'s buffer must have for `ty`; `None`
/// for a type minwine does not answer.
pub fn size_of(ty: u32) -> Option<usize> {
    Some(match ty {
        qai::GETSEGMENTSIZE => D3dkmtSegmentSizeInfo::SIZE,
        qai::ADAPTERADDRESS => D3dkmtAdapterAddress::SIZE,
        qai::ADAPTERREGISTRYINFO => D3dkmtAdapterRegistryInfo::SIZE,
        qai::DRIVERVERSION | qai::ADAPTERTYPE | qai::PHYSICALADAPTERCOUNT => u32::SIZE,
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
pub fn query(a: &Adapter<'_>, ty: u32, data: &mut [u8]) -> u32 {
    let Some(size) = size_of(ty) else { return NOT_SUPPORTED };
    if data.len() != size {
        return INVALID_PARAMETER;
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
        }
    }

    fn ask(a: &Adapter<'_>, ty: u32, len: usize) -> (u32, [u8; 2100]) {
        let mut b = [0xAAu8; 2100];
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
        for (ty, size) in [(qai::ADAPTERADDRESS, 12), (qai::GETSEGMENTSIZE, 24), (qai::ADAPTERREGISTRYINFO, 2080)] {
            assert_eq!(size_of(ty), Some(size));
            assert_eq!(ask(&a, ty, size - 1).0, INVALID_PARAMETER, "type {ty} short");
            assert_eq!(ask(&a, ty, size + 1).0, INVALID_PARAMETER, "type {ty} long");
            assert_eq!(ask(&a, ty, 0).0, INVALID_PARAMETER, "type {ty} empty");
        }
        let one = D3dkmtQueryDeviceIds { physical_adapter_index: 1, ..D3dkmtQueryDeviceIds::default() };
        assert_eq!(answer_to(&a, qai::PHYSICALADAPTERDEVICEIDS, one).0, INVALID_PARAMETER, "physical adapter 1");
        let one = D3dkmtSegmentGroupSizeInfo { physical_adapter_index: 1, ..D3dkmtSegmentGroupSizeInfo::default() };
        assert_eq!(answer_to(&a, qai::GETSEGMENTGROUPSIZE, one).0, INVALID_PARAMETER);
        // UMDRIVERNAME (1), WDDM_2_0_CAPS (24), an unknown value.
        for ty in [0, 1, 4, 17, 24, 1000, u32::MAX] {
            assert_eq!(ask(&a, ty, 4).0, NOT_SUPPORTED, "type {ty}");
        }
        let unversioned = Adapter { driver_version: "26.11", ..card() };
        assert_eq!(ask(&unversioned, qai::UMD_DRIVER_VERSION, 8).0, NOT_SUPPORTED);
        let no_size = Adapter { memory: None, ..card() };
        assert_eq!(answer::<D3dkmtSegmentSizeInfo>(&no_size, qai::GETSEGMENTSIZE).dedicated_video_memory_size, 0);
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
