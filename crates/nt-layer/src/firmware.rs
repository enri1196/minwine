//! `NtQuerySystemInformation(SystemFirmwareTableInformation)` (M11, D797):
//! the firmware tables kernelbase's `GetSystemFirmwareTable` and
//! `EnumSystemFirmwareTables` read.
//!
//! The `'RSMB'` provider has one table, id 0 (Learn,
//! `EnumSystemFirmwareTables`): a synthesized SMBIOS 3.3 structure table,
//! with a `RawSMBIOSData` head (Learn). Nothing in it comes from the host
//! (no `/sys/class/dmi`, no hypervisor's values): it is a generic,
//! unbranded whitebox board's, with the AMI Aptio placeholder
//! "To be filled by O.E.M." where such a board leaves its strings unset,
//! and a system UUID that is random per prefix (registry `Store::
//! system_uuid`). Its structures: BIOS Information (0), System Information
//! (1), System Enclosure (3), System Boot Information (32) and End-of-Table
//! (127). DSP0134's other required structures (4, 7, 9, 16, 17, 19) would
//! describe the host's processor and memory, so they are left out (a
//! limit, D797).
//!
//! `'ACPI'` has no tables in minwine: an empty list, and
//! `STATUS_NOT_FOUND` for any id (`ERROR_NOT_FOUND`, as native run
//! 48735496584 showed for a missing ACPI table). `'FIRM'` and any other
//! provider are `STATUS_INVALID_DEVICE_REQUEST`: that run showed
//! `ERROR_INVALID_FUNCTION` for both, enumerated and got (D806; Learn:
//! `'FIRM'` is "not supported for UEFI systems"). Another action is
//! `STATUS_INVALID_PARAMETER`. The class's head and the statuses behind
//! the observed errors are inferred (phnt).

use guest_mem::{GuestPtr, Plain, to_bytes};
use nt_types::NtStatus;
use nt_types::abi::{
    RawSmbiosData, SmbiosBiosInformation, SmbiosHeader, SmbiosSystemBoot, SmbiosSystemEnclosure,
    SmbiosSystemInformation, SystemFirmwareTableInformation,
};
use nt_types::memory::{FIRMWARE_PROVIDER_ACPI, FIRMWARE_PROVIDER_RSMB, FIRMWARE_TABLE_ENUMERATE, FIRMWARE_TABLE_GET};

use crate::{NtLayer, NtReply, Output};

/// The SMBIOS version the table claims: 3.3, whose structures' layouts
/// these are.
const SMBIOS_MAJOR: u8 = 3;
const SMBIOS_MINOR: u8 = 3;

/// The placeholder AMI Aptio firmware ships in the strings a whitebox board's
/// maker did not fill in (D797).
const OEM_PLACEHOLDER: &str = "To be filled by O.E.M.";

/// The strings of one structure: string numbers from 1, 0 for none.
#[derive(Default)]
struct Strings<'a>(Vec<&'a str>);

impl<'a> Strings<'a> {
    fn add(&mut self, s: &'a str) -> u8 {
        if s.is_empty() {
            return 0;
        }
        self.0.push(s);
        self.0.len() as u8
    }

    /// The string set after a formatted area: each string NUL-terminated,
    /// then one more NUL; with no string, two NULs (DSP0134 6.1.3).
    fn append_to(&self, out: &mut Vec<u8>) {
        if self.0.is_empty() {
            out.push(0);
        }
        for s in &self.0 {
            out.extend_from_slice(s.as_bytes());
            out.push(0);
        }
        out.push(0);
    }
}

fn header(kind: u8, length: usize, handle: u16) -> SmbiosHeader {
    SmbiosHeader { kind, length: length as u8, handle }
}

/// `uuid` (RFC 4122 order) in SMBIOS 2.6+ order (DSP0134 7.2.1): the
/// first three fields little-endian.
fn smbios_uuid(uuid: [u8; 16]) -> [u8; 16] {
    let mut u = uuid;
    let (time_low, rest) = u.split_at_mut(4);
    let (time_mid, rest) = rest.split_at_mut(2);
    let (time_hi, _) = rest.split_at_mut(2);
    time_low.reverse();
    time_mid.reverse();
    time_hi.reverse();
    u
}

/// The structure table (no head) for the system UUID `uuid`.
fn structures(uuid: [u8; 16]) -> Vec<u8> {
    let mut out = Vec::new();
    // Type 0. The BIOS vendor, version and release date are left unset
    // (string 0): AMI's vendor string names a real company, and a version
    // or date would be invented. Characteristics: PCI, upgradeable
    // (flash), shadowing allowed, boot from CD, selectable boot (bits 7,
    // 11, 12, 15, 16); extension byte 1 ACPI and USB legacy, byte 2 BIOS
    // Boot Specification and UEFI (byte 2 bit 4, "describes a virtual
    // machine", clear). No real-mode segment (0, UEFI), a 16 MiB ROM given
    // in the extended size (rom_size FFh), no release numbers and no
    // embedded controller (FFh: "not supported").
    let s = Strings::default();
    let t0 = SmbiosBiosInformation {
        header: header(0, SmbiosBiosInformation::SIZE, 0),
        rom_size: 0xFF,
        characteristics: (1 << 7) | (1 << 11) | (1 << 12) | (1 << 15) | (1 << 16),
        characteristics_extension: [0x03, 0x09],
        system_bios_major_release: 0xFF,
        system_bios_minor_release: 0xFF,
        ec_firmware_major_release: 0xFF,
        ec_firmware_minor_release: 0xFF,
        extended_rom_size: 16,
        ..Default::default()
    };
    out.extend(to_bytes(&t0));
    s.append_to(&mut out);

    // Type 1: the placeholder in every string, the prefix's UUID, woken by
    // the power switch (06h).
    let mut s = Strings::default();
    let t1 = SmbiosSystemInformation {
        header: header(1, SmbiosSystemInformation::SIZE, 1),
        manufacturer: s.add(OEM_PLACEHOLDER),
        product_name: s.add(OEM_PLACEHOLDER),
        version: s.add(OEM_PLACEHOLDER),
        serial_number: s.add(OEM_PLACEHOLDER),
        uuid: smbios_uuid(uuid),
        wake_up_type: 0x06,
        sku_number: s.add(OEM_PLACEHOLDER),
        family: s.add(OEM_PLACEHOLDER),
    };
    out.extend(to_bytes(&t1));
    s.append_to(&mut out);

    // Type 3: a desktop (03h) in the safe state (03h), no security (03h),
    // height and power cords unspecified, no contained elements.
    let mut s = Strings::default();
    let t3 = SmbiosSystemEnclosure {
        header: header(3, SmbiosSystemEnclosure::SIZE, 2),
        manufacturer: s.add(OEM_PLACEHOLDER),
        kind: 0x03,
        version: s.add(OEM_PLACEHOLDER),
        serial_number: s.add(OEM_PLACEHOLDER),
        asset_tag: s.add(OEM_PLACEHOLDER),
        boot_up_state: 0x03,
        power_supply_state: 0x03,
        thermal_state: 0x03,
        security_status: 0x03,
        sku_number: s.add(OEM_PLACEHOLDER),
        ..Default::default()
    };
    out.extend(to_bytes(&t3));
    s.append_to(&mut out);

    // Type 32: no errors detected (0).
    out.extend(to_bytes(&SmbiosSystemBoot { header: header(32, SmbiosSystemBoot::SIZE, 3), ..Default::default() }));
    Strings::default().append_to(&mut out);

    // Type 127.
    out.extend(to_bytes(&header(127, SmbiosHeader::SIZE, 4)));
    Strings::default().append_to(&mut out);
    out
}

/// The `'RSMB'` table: `RawSMBIOSData`'s head, then the structures. Not
/// called through the SMBIOS 2.0 calling method (0); `DmiRevision` 0, as a
/// 3.x entry point has no DMI revision (inferred).
pub(crate) fn smbios_table(uuid: [u8; 16]) -> Vec<u8> {
    let table = structures(uuid);
    let head = RawSmbiosData {
        used20_calling_method: 0,
        smbios_major_version: SMBIOS_MAJOR,
        smbios_minor_version: SMBIOS_MINOR,
        dmi_revision: 0,
        length: table.len() as u32,
    };
    let mut out = to_bytes(&head);
    out.extend(table);
    out
}

/// What the provider and action of `head` give, or the status.
fn answer(b: &mut NtLayer, head: &SystemFirmwareTableInformation) -> Result<Vec<u8>, NtStatus> {
    let provider = head.provider_signature;
    // 'FIRM' answers as an unknown provider does (D806). The status is
    // provider 0's in run 52788880156 (D1645), and it gives the
    // ERROR_INVALID_FUNCTION that D806 saw.
    let known = matches!(provider, FIRMWARE_PROVIDER_RSMB | FIRMWARE_PROVIDER_ACPI);
    if !known {
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    match (head.action, provider) {
        // The one table id, 0 (Learn).
        (FIRMWARE_TABLE_ENUMERATE, FIRMWARE_PROVIDER_RSMB) => Ok(0u32.to_le_bytes().to_vec()),
        (FIRMWARE_TABLE_ENUMERATE, _) => Ok(Vec::new()),
        // The id is not checked: Learn gives the provider one table
        // (inferred).
        (FIRMWARE_TABLE_GET, FIRMWARE_PROVIDER_RSMB) => {
            let uuid = b.registry.system_uuid()?;
            Ok(smbios_table(uuid))
        }
        (FIRMWARE_TABLE_GET, _) => Err(NtStatus::NOT_FOUND),
        _ => Err(NtStatus::INVALID_PARAMETER),
    }
}

/// The class's answer: the head written back with `TableBufferLength` the
/// table's length, and the table after it when it fits in the buffer after
/// the head, else `STATUS_BUFFER_TOO_SMALL`. The head's own
/// `TableBufferLength` is not read (D1030): Hogwarts Legacy leaves it, and
/// `TableID`, uninitialized. `ReturnLength` is the head and the table.
pub(crate) fn query(
    b: &mut NtLayer,
    head: SystemFirmwareTableInformation,
    buffer: GuestPtr<u8>,
    length: u32,
    return_length: Option<GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let data = match answer(b, &head) {
        Ok(data) => data,
        Err(status @ NtStatus::NOT_IMPLEMENTED) => {
            let outputs = return_length.map(|rl| Output::u32(rl, 0)).into_iter().collect();
            return Ok(NtReply::Out { status, outputs });
        }
        Err(status) => return Err(status),
    };
    let room = length as usize - SystemFirmwareTableInformation::SIZE;
    let needed = data.len();
    let out_head = SystemFirmwareTableInformation { table_buffer_length: needed as u32, ..head };
    let mut outputs = vec![Output::new(buffer.addr(), to_bytes(&out_head))];
    if let Some(rl) = return_length {
        outputs.push(Output::u32(rl, (SystemFirmwareTableInformation::SIZE + needed) as u32));
    }
    if needed > room {
        return Ok(NtReply::Out { status: NtStatus::BUFFER_TOO_SMALL, outputs });
    }
    if needed != 0 {
        outputs.push(Output::new(buffer.addr() + SystemFirmwareTableInformation::SIZE as u64, data));
    }
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
}

#[cfg(test)]
mod tests {
    use super::*;

    const UUID: [u8; 16] = [0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0x4d, 0xef, 0x81, 1, 2, 3, 4, 5, 6, 7];

    /// The structures of a table: (type, formatted area, strings).
    fn walk(t: &[u8]) -> Vec<(u8, Vec<u8>, Vec<String>)> {
        let mut v = Vec::new();
        let mut rest = t;
        while !rest.is_empty() {
            let h = SmbiosHeader::read_from(rest).expect("a header");
            let (formatted, after) = rest.split_at(usize::from(h.length));
            let end = after.windows(2).position(|w| w == [0, 0]).expect("a double NUL");
            let strings = after.split_at(end).0;
            let strings = if strings.is_empty() {
                Vec::new()
            } else {
                strings.split(|&c| c == 0).map(|s| String::from_utf8(s.to_vec()).unwrap()).collect()
            };
            v.push((h.kind, formatted.to_vec(), strings));
            rest = after.split_at(end + 2).1;
        }
        v
    }

    #[test]
    fn the_table_is_well_formed_and_ends_with_type_127() {
        let t = smbios_table(UUID);
        let head = RawSmbiosData::read_from(&t).unwrap();
        assert_eq!((head.used20_calling_method, head.smbios_major_version, head.smbios_minor_version), (0, 3, 3));
        assert_eq!(head.length as usize, t.len() - RawSmbiosData::SIZE, "Length is the size less the head");
        let (_, table) = t.split_at(RawSmbiosData::SIZE);
        let s = walk(table);
        let kinds: Vec<u8> = s.iter().map(|x| x.0).collect();
        assert_eq!(kinds, [0, 1, 3, 32, 127]);
        let lengths: Vec<usize> = s.iter().map(|x| x.1.len()).collect();
        assert_eq!(lengths, [0x1A, 0x1B, 0x16, 0x0B, 4]);
        assert!(s.first().unwrap().2.is_empty(), "the BIOS strings are unset");
        assert_eq!(s.get(1).unwrap().2, vec![OEM_PLACEHOLDER; 6]);
        assert_eq!(s.get(2).unwrap().2, vec![OEM_PLACEHOLDER; 5]);
        assert!(s.iter().all(|x| x.2.iter().all(|st| !st.is_empty())), "no empty string in a set");
        // Handles are unique.
        let handles: std::collections::BTreeSet<u16> =
            s.iter().map(|x| SmbiosHeader::read_from(&x.1).unwrap().handle).collect();
        assert_eq!(handles.len(), s.len());
    }

    #[test]
    fn the_uuid_is_in_smbios_order_and_no_virtual_machine_is_claimed() {
        let t = smbios_table(UUID);
        let (_, table) = t.split_at(RawSmbiosData::SIZE);
        let s = walk(table);
        let t1 = SmbiosSystemInformation::read_from(&s.get(1).unwrap().1).unwrap();
        assert_eq!(t1.uuid, [0x78, 0x56, 0x34, 0x12, 0xbc, 0x9a, 0xef, 0x4d, 0x81, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(t1.uuid[7] >> 4, 4, "the version nibble, little-endian time_hi's high byte");
        let t0 = SmbiosBiosInformation::read_from(&s.first().unwrap().1).unwrap();
        let ext = t0.characteristics_extension;
        assert_eq!(ext[1] & 0x10, 0, "byte 2 bit 4: not a virtual machine");
        assert_eq!(ext[1] & 0x08, 0x08, "UEFI");
    }
}
