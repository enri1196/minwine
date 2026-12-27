# D1361. M11: hid is typed, and its report functions read arrays and wide values

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** hid.dll is converted as gameux was (D1360): its exports, its imports and its own functions say in their types what a pointer, a handle, a status or a usage is, where they took a `u64` or a `u16`. The report functions of `hid-descriptor`, which hid.dll answers with, have the same types. The user approved the conversion on 2026-12-27. It amends D941, whose layout of the preparsed data stays version 1.

**Types.**
- `Device` is a handle that is to be a HID collection's. Its methods send the `IOCTL_HID_*` codes.
- `GuestPtr<PreparsedData>` is the program's `PHIDP_PREPARSED_DATA`. `PreparsedData::at` is the one way to the data in it, and checks it.
- `UsagePage`, `Usage` and `LinkCollection` are the three `USHORT`s that stand side by side in most `HidP_` functions. `LinkCollection::finds` says what 0 and `HIDP_LINK_COLLECTION_ROOT` mean, in one place.
- `ReportType` is one of the three kinds of report, and `Status` a `HIDP_STATUS_*` value.
- `ButtonCaps` and `ValueCaps` are records of the same size that no longer pass for each other.

**What was wrong.** Seen with the old DLL:
- **Media keys.** An array field holds the number of the usage that is on. Where a descriptor lists its usages one by one, each was a cap that counted from the first number. A field with number 1 gave every listed usage, and one with number 2 gave none. Now each cap has the numbers of its own usages (HID 1.11, 6.2.2.5).
- **Key codes over 127.** An array field was always read as a signed number, so 0x80 to 0xFF in 8 bits were negative and left out. It is signed only if the logical minimum is negative, as `HidP_GetScaledUsageValue` had it.
- **32-bit values.** `HidP_GetScaledUsageValue` overflowed when both ranges have 32 bits, and gave 0 for 1. The product is unsigned now, where it fits.
- **The root collection.** `HidP_GetSpecificButtonCaps` and `HidP_GetSpecificValueCaps` found nothing for `HIDP_LINK_COLLECTION_ROOT`, which the report functions knew. They give what is in no inner collection now (inferred).
- **Usages without a field.** If a range names more usages than the item has fields, `HidP_GetUsageValue` read the bits that follow for the last ones, which are another control's. They are `HIDP_STATUS_USAGE_NOT_FOUND` now (inferred).

**What stays the same.** Every other answer, the last errors, and the order of the checks. hid.dll has no state of its own, so there is no race in it. The NT layer runs a collection's codes on the calling thread, a handle for overlapped I/O too, so nothing writes to a buffer after its function has returned.

**What is left.**
- `HidP_MaxUsageListLength` counts the fields of an array once for each usage or range that is listed. It is never too small.
- A descriptor whose logical maximum is one byte, 0xFF, says -1. It is taken as it stands.

**What it rules out.** Report type, page, link collection and usage as bare numbers in `hid-descriptor`'s report functions.

**Checks.**
- Cases `m11_hid_edges` and `m11_wow64_hid_edges` have 47 checks each. With the old DLL 11 fail in each width. `hid-descriptor` has six new unit tests.
- A throwaway program made 200,000 random calls in each of four runs over the devices of `m11_hid_scripted`. Every answer is the old DLL's. A search for the root was left out.
- `HidP_GetUsages` takes 42 ns (46 before) and `HidD_GetAttributes` 280 ns (359) in a 64-bit program. A 32-bit one is no slower.
- Nothing was run on Windows.
