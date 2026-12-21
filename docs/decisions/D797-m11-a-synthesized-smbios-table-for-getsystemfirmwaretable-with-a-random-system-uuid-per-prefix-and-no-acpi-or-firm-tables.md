# D797. M11: a synthesized SMBIOS table for GetSystemFirmwareTable, with a random system UUID per prefix, and no ACPI or FIRM tables

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M11
- **Amended by:** D806, D1030
- **Superseded by:** —

**Decision.** The user decided "option (b)": `GetSystemFirmwareTable` and
`EnumSystemFirmwareTables` give the `'RSMB'` provider a small SMBIOS
table that minwine builds itself. It holds:

- BIOS Information (type 0);
- System Information (type 1), whose UUID is random per prefix and kept
  with the prefix, as the user SID is (D794);
- the few other structures a well-formed table needs and that carry no
  host data;
- End-of-Table (type 127).

Nothing comes from the host. `/sys/class/dmi` and its like are never
read, and no hypervisor or VM value appears. The `'ACPI'` and `'FIRM'`
providers have no tables.

God of War Ragnarok's run s2 stopped at `kernel32!GetSystemFirmwareTable`
(not exported). The game asks for `'RSMB'` and reads the head. It
checks that `Length` is the size less 8, walks the structures to type 1,
and reads the UUID at type 1 + 8.

## How the table is reached

Windows' kernelbase is inferred (phnt; not documented, not observed) to
answer both functions with `NtQuerySystemInformation` class 76,
`SystemFirmwareTableInformation`. Its buffer is in and out:

- **The head.** A `SYSTEM_FIRMWARE_TABLE_INFORMATION` (`ProviderSignature`,
  `Action` 0 enumerate / 1 get, `TableID`, `TableBufferLength`) comes
  first, and the table follows at offset 16.
- **On input**, `TableBufferLength` is the room the head offers.
- **On output**, it is the table's length, or the length needed when
  that room is short (`STATUS_BUFFER_TOO_SMALL`).

That layout is phnt's (`ntexapi.h`) and is labelled inferred in
`crates/nt-types/src/abi/firmware.rs`. minwine does the same:

- **nt-abi** copies the head in for class 76. A buffer shorter than the
  head is `STATUS_INFO_LENGTH_MISMATCH` (inferred).
- **nt-layer** (`crates/nt-layer/src/firmware.rs`) builds the answer:
  - it writes the head back with the length;
  - the table follows when it fits both the head's room and the buffer;
  - `ReturnLength` is the head plus the table (inferred).
- **kernelbase** (`guest-dlls/kernelbase/src/firmware.rs`) allocates
  `BufferSize + 16` bytes from the process heap (`HeapBlock`, D682). It
  sends the query, then copies the table out. kernel32 forwards both
  functions to kernelbase.

No new syscall is needed.

## What Learn documents, and what is inferred

Documented (Learn, `GetSystemFirmwareTable` and `EnumSystemFirmwareTables`):

- the three providers;
- `RawSMBIOSData`'s head (`Used20CallingMethod`, `SMBIOSMajorVersion`,
  `SMBIOSMinorVersion`, `DmiRevision`, `DWORD Length`, then the data);
- `'RSMB'` lists one table id, 0;
- a NULL buffer gives the size needed;
- a buffer too small gives the size needed, which is greater than
  `BufferSize`;
- any other failure is 0, with `GetLastError`;
- `'FIRM'` is "not supported for UEFI systems".

Learn names no error code. Inferred, each to be settled by the probe
below:

- **Short or NULL buffer:** the size, with `ERROR_INSUFFICIENT_BUFFER`
  (`STATUS_BUFFER_TOO_SMALL`'s error).
- **Unknown provider or action:** 0, `ERROR_INVALID_PARAMETER`
  (`STATUS_INVALID_PARAMETER`).
- **An `'ACPI'` or `'FIRM'` id:** 0, `ERROR_NOT_FOUND` (`STATUS_NOT_FOUND`).
- **`'RSMB'` table id:** not checked; any id gives the one table.
- **Last error on success:** left as it was.
- **`DmiRevision`:** 0, since a 3.x entry point has no DMI revision.
- **`Used20CallingMethod`:** 0.

## The table

SMBIOS 3.3 (DMTF DSP0134). The head is 0, 3, 3, 0, then `Length`, and
`Length` equals the returned size less 8. Every structure has the same
shape:

- a type byte, a length byte and a handle word;
- the formatted area;
- the string set, ending in a double NUL (two NULs when it has no
  strings).

Each formatted area is an `abi_struct!` in `nt-types` (packed, the
specification's offsets). Handles run from 0 to 4.

| Type | Length | Contents |
|---|---|---|
| 0 BIOS Information | 1Ah (3.1+) | Vendor, version and release date unset (string 0). Starting segment 0 (the specification's value for UEFI). ROM size FFh, with the extended size 16 MiB. Characteristics bits 7, 11, 12, 15, 16 (PCI, flash-upgradeable, shadowing, boot from CD, selectable boot). Extension byte 1 = 03h (ACPI, USB legacy). Byte 2 = 09h (BIOS Boot Specification, UEFI): bit 4 ("the table describes a virtual machine") is clear. System BIOS and embedded-controller release FFh ("not supported"). |
| 1 System Information | 1Bh (2.4+) | Manufacturer, product, version, serial, SKU and family each "To be filled by O.E.M.". The UUID is the prefix's. Wake-up type 06h (power switch). |
| 3 System Enclosure | 16h (2.7+, no contained elements) | Manufacturer, version, serial, asset tag and SKU "To be filled by O.E.M.". Type 03h (desktop). Boot-up, power-supply and thermal state 03h (safe), security 03h (none). Height and power cords 0 (unspecified). |
| 32 System Boot Information | 0Bh | Boot status 0 (no errors detected). |
| 127 End-of-Table | 4 | — |

Why these values:

- **"To be filled by O.E.M."** is the placeholder AMI Aptio firmware ships
  in the strings that a whitebox (generic, unbranded) board's maker left
  unset. Newer boards use "Default string" the same way. Using one keeps
  minwine from naming a brand. Each field has its own string number, as
  AMI tables do. The serial number is the placeholder too: it is what
  such boards ship, and it identifies nothing.
- **The BIOS vendor is left unset.** "American Megatrends Inc." names a
  real company, and minwine does not imitate it. The BIOS version and
  date are also unset, since any value would be invented.
- **Wake-up type, enclosure type and states** are what a desktop reports.
  The characteristics are ones every UEFI PC has. Both are chosen
  minimally.
- **The structures.** DSP0134's conformance list makes types 0, 1, 3, 4,
  7, 9, 16, 17, 19 and 32 required, and type 2 is not. Types 3 and 32 are
  included because they carry no host data. Types 4, 7, 9, 16, 17 and 19
  are left out (`limit smbios-required-structures`). They would describe
  the processor, caches, slots and memory: either the host's (host data)
  or invented values that could contradict `SYSTEM_BASIC_INFORMATION`.
  Type 2 (baseboard) is left out as well. This is a choice to revisit if
  a program needs one.

## The system UUID

- **Where it lives.** `crates/registry/src/store.rs` `system_uuid` keeps
  16 bytes in `<prefix>/registry/system.uuid`, beside the hives, under the
  store lock.
- **When it is made.** It is created the first time a store of the prefix
  is opened without one. That covers a new prefix and older prefixes. A
  store that is created again (a creation that never finished) gets a new
  one, as it gets a new SID.
- **What it is.** An RFC 4122 random UUID, version 4 and variant 10b,
  from `/dev/urandom`. It is never derived from the host.
- **How it is read.** nt-layer reads it as `b.registry.system_uuid()`.
  It is written in the SMBIOS 2.6+ byte order: the first three fields
  little-endian (DSP0134 7.2.1), so the version nibble is byte 7's high
  nibble.

A copy of a prefix is a copy of the machine and keeps its UUID, as a
cloned disk does.

## 'ACPI' and 'FIRM'

Both providers are known, but minwine has none of their tables
(`limit firmware-acpi`):

- an enumeration succeeds with no ids (0);
- a get of any id is `ERROR_NOT_FOUND`.

A bare-metal machine has ACPI tables; synthesizing them is a larger
choice, left until a program needs one. `'FIRM'` with no ranges matches
Learn's "not supported for UEFI systems" in spirit; the native error is
the probe's to show.

## Scope

`api/scope.txt` gets a "M11 God of War firmware" block that plans both
functions at M11. It comes before the kernel won't-fix rules, whose
`*Firmware*` glob D60 aimed at firmware variables.

## Tests and the probe

- **`crates/registry` test
  `the_system_uuid_is_random_version_4_and_kept_with_the_store`:** version
  and variant bits, persisted, each prefix its own, made for an older
  prefix, renewed with a re-created store.
- **`nt_layer::firmware::tests`:** the table is well formed (types, lengths,
  double NULs, unique handles, `Length`); the UUID is in SMBIOS order;
  bit 4 of byte 2 is clear.
- **`nt_layer::tests::firmware_table_lists_and_refusals`:** the class's
  lists, room rules and statuses.
- **`conformance:m11_firmware`** (self-checking, oracle no): the whole
  path through kernelbase and every value above. The UUID is checked,
  never printed.
- **`conformance:m11_firmware_probe`** (observation only, exit 0; runs
  cleanly under minwine): for the next native run. It prints relations
  only:
  - the enumeration sizes, id counts and errors of `'RSMB'`, `'ACPI'`
    (and which of ten standard ACPI tables appear), `'FIRM'` and a bad
    provider;
  - the size (to the KiB);
  - the get errors: NULL, too small by 8 and by one, a zero-size buffer,
    table ids 1 and `'RSMB'`, a bad provider, a missing ACPI id, FACP, a
    FIRM id;
  - the head fields and whether `Length` is the size less 8;
  - one line per structure (type, formatted length, string count);
  - for types 0 to 3, each string field as unset/oem/default/blank/other;
  - type 0's characteristics and sizes, type 3's type and states;
  - the UUID's class (zero, ff, other), whether its version nibble read
    either way is 4, its variant bits, and the wake-up type.

  The last error is preset to 0xdead (57005), so an untouched error
  shows. No UUID, serial or vendor string is printed.

## How far the game gets

In runs s3 and s4, God of War Ragnarok gets past `GetSystemFirmwareTable`
with this table: no stop there, and its window is created. It then stops
at the PlayStation PC SDK Runtime check, which is D800's.
