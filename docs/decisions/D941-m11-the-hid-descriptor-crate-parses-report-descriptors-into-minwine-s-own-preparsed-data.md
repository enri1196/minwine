# D941. M11: the hid-descriptor crate parses report descriptors into minwine's own preparsed data

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1361
- **Superseded by:** —

A new workspace crate, `crates/hid-descriptor`, parses a HID report
descriptor (the USB HID 1.11 item grammar) into its top-level collections.
For each collection it builds Windows' `HIDP_CAPS`, `HIDP_BUTTON_CAPS`,
`HIDP_VALUE_CAPS` and `HIDP_LINK_COLLECTION_NODE` records and the report
lengths. It stores them in a blob of minwine's own layout: magic
`MWHIDPD\0`, version 1, the size, the caps, the link nodes, then one record
per cap. The blob is what `IOCTL_HID_GET_COLLECTION_DESCRIPTOR` returns and
what hid.dll's `HidD_GetPreparsedData` hands out.

The crate is `no_std`; its `alloc` feature (parsing) is used by the NT
layer. hid.dll uses it without `alloc` to read blobs: `HidP_GetCaps`, the
cap functions, `HidP_GetUsages(Ex)`, `HidP_GetUsageValue`,
`HidP_GetScaledUsageValue`, `HidP_MaxUsageListLength` and
`HidP_GetLinkCollectionNodes`. It is a workspace crate with no external
dependency, so no dependency decision is needed. It depends on `nt-types`
only, whose `abi_struct!` declares the `hidpi.h` records and the blob's
header, counts and per-cap extension once with their layouts, so the
bytes are written and read through `Plain` rather than as offsets (D688
rule 13); the structs are public as `hid_descriptor::layout`.

## Why its own layout

Learn documents `PHIDP_PREPARSED_DATA` as opaque: callers only pass it to
the `HidP_` functions. Windows' internal layout is not documented, and
copying it from Wine or ReactOS is ruled out (D1). A blob of minwine's own
is enough for every documented use. hid.dll checks its header, so other
data is `HIDP_STATUS_INVALID_PREPARSED_DATA`, as Learn gives.

## Documented and inferred

- From Learn and the public headers (`hidpi.h`): the record layouts (caps
  64 bytes, button and value caps 72, link nodes 24), the report type
  numbers, the `HIDP_STATUS_*` codes and when the report functions return
  them, the scaling rule of `HidP_GetScaledUsageValue`, and the
  `BUFFER_TOO_SMALL` answers that give the count.
- Inferred: how a main item's usages split into caps (one cap per usage,
  ranges as one cap), the link collection numbering, the value of an
  array's first element for `HidP_GetUsageValue`,
  `HIDP_STATUS_BUFFER_TOO_SMALL` for a specific-caps call with more matches
  than room, and 0 from `HidP_MaxUsageListLength` for bad data. No native
  run has compared them yet.

## Tests

The crate's unit tests cover a captured DualSense Bluetooth descriptor
(`crates/hid-descriptor/tests/data/dualsense-bt.bin`, the report descriptor only: no address
or serial), collections, report lengths and the report functions. Case
`m11_hid_scripted` checks hid.dll end to end.
