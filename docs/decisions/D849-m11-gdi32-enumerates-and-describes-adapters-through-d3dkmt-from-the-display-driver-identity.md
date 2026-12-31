# D849. M11: gdi32 enumerates and describes adapters through D3DKMT, from the display driver identity

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D857, D1269, D1468
- **Superseded by:** —

gdi32 exports `D3DKMTEnumAdapters`, `D3DKMTEnumAdapters2` and
`D3DKMTQueryAdapterInfo`. They answer from the same cards, in the same
order and with the same identity as the display class keys (D845): the
cards' LUIDs are D825's (`0x1000` plus the card's place in LUID order),
their PCI ids and driver version are the class key's. The adapter handles
they return are the handles `D3DKMTOpenAdapterFromLuid` returns, closed by
`D3DKMTCloseAdapter`.

## Why

A program that enumerates
adapters through the kernel thunks rather than DXGI must see the same
cards DXGI, the class keys, ADL and NVAPI (D846 to D848) describe.

## How

- **The runtime names the card per LUID.** A new window bridge operation,
  `ADAPTER` (119, the new `LAST`), takes an index in LUID order and writes a
  40-byte record: LUID, PCI bus, slot and function, vendor and device id,
  PCI class, a boot-VGA flag and the number of video sources (the monitor
  count for the display card, 0 for the others, as D825 ties the monitors to
  the primary display's card). It does not make the calling thread a GUI
  thread. Layout in `docs/abi.md` and `nt_types::window::AdapterRecord`; the
  D3DKMT structures are typed `nt_types::abi` structs (D688).
- **gdi32 lists the cards that have a class key.** It matches each record
  with a class key by PCI location and ids (`display-class`), so the class
  key number and the LUID order may differ. A card without a driver identity
  (an Intel card, an NVIDIA card under nouveau, D845) has no class key and
  is not listed. Microsoft Basic Render Driver is not listed either: minwine
  has no software adapter.
- **The answers are host-tested** in `gpu_driver::kmt` (layouts, sizes,
  statuses); gdi32 copies the program's buffer in and out.

## Enumeration

- `D3DKMTEnumAdapters2`: NULL argument is `STATUS_INVALID_PARAMETER`; a
  NULL `pAdapters` returns the count with `STATUS_SUCCESS` (Learn's remarks;
  its return table also lists `STATUS_INVALID_PARAMETER`, and the remarks'
  usage pattern is the one programs follow); fewer entries than adapters is
  `STATUS_BUFFER_TOO_SMALL` with the count; otherwise one new handle per
  adapter. Running out of handle slots closes the handles opened so far and
  returns `STATUS_NO_MEMORY`.
- `D3DKMTEnumAdapters`: the same list in the fixed 16-entry array
  (`MAX_ENUM_ADAPTERS`).
- Each entry: handle, LUID, `NumOfSources`, `bPrecisePresentRegionsPreferred`
  0.

## Query types answered

Numbers from Microsoft's win32metadata (`KMTQAITYPE`), layouts from Learn's
structure pages.

| type | number | answer |
|---|---|---|
| `GETSEGMENTSIZE` | 3 | dedicated video memory = the card's VRAM (0 if unknown), dedicated system 0, shared system = half the guest's physical memory |
| `ADAPTERADDRESS` | 6 | PCI bus, device, function |
| `ADAPTERREGISTRYINFO` | 8 | `AdapterString` = the class key's `DriverDesc`; the BIOS, DAC and chip strings empty |
| `DRIVERVERSION` | 13 | `KMT_DRIVERVERSION_WDDM_3_2` (3200) |
| `ADAPTERTYPE` | 15 | `RenderSupported`, `DisplaySupported` for a PCI display controller (class `0x03xx`), `PostDevice` for the boot VGA card |
| `UMD_DRIVER_VERSION` | 18 | the class key's `DriverVersion` as a 64-bit quad |
| `PHYSICALADAPTERCOUNT` | 30 | 1 |
| `PHYSICALADAPTERDEVICEIDS` | 31 | vendor, device, subsystem vendor and id, revision; `BusType` 0 |
| `GETSEGMENTGROUPSIZE` | 42 | local = VRAM, non-local = shared, as type 3 |
| `KMD_DRIVER_VERSION` | 49 | as type 18 |

- **Statuses.** A NULL argument or `pPrivateDriverData`, a bad handle, a
  `PrivateDriverDataSize` other than the structure's, and a physical adapter
  index other than 0 are `STATUS_INVALID_PARAMETER`. Any other type is
  `STATUS_NOT_SUPPORTED`.
- **Logged once per type** through the guest log (D66): answered, not
  supported or refused, with the status, so a game's run shows what it asks.

## Not answered

- `UMDRIVERNAME` (1): the layout is documented, but the value is the
  driver's own DriverStore path, which differs per driver package. Not
  invented; open.
- `WDDM_1_2_CAPS`, `WDDM_1_3_CAPS`, `WDDM_2_0_CAPS` and later caps: Learn
  marks their structures "Reserved for system use".
- `ADAPTERGUID`, `QUERYREGISTRY`, `DRIVER_DESCRIPTION` and the rest: not
  needed by a target yet.

## Documented, inferred, not observed

- **Documented:** the function signatures, structures and their sizes, the
  `KMTQAITYPE` numbers, the statuses named on Learn, that handles are closed
  with `D3DKMTCloseAdapter`.
- **Inferred:**
  - WDDM 3.2 as the driver model of a current AMD or NVIDIA driver on
    Windows 11 24H2;
  - shared system memory as half the physical memory (DXGI's usual
    `SharedSystemMemory`);
  - `BusType` 0;
  - `NumOfSources` as the monitor count of the display card;
  - the order (LUID order, as Learn's "same sequence as physical devices").
- **Not observed:** no native run on AMD or NVIDIA hardware.
