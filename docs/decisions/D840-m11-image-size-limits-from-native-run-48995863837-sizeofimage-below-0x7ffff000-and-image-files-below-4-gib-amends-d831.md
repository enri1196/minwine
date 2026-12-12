# D840. M11: image size limits from native run 48995863837: SizeOfImage below 0x7FFFF000 and image files below 4 GiB (amends D831)

- **Status:** active
- **Recorded:** 2026-12-12
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Native run 48995863837 of m11-three-games-windows ran the probe D831
asked for (`docs/m11-evidence/three-games/run-48995863837/m11_large_image_probe-stdout.txt`).
minwine now refuses what Windows refused there:
- **SizeOfImage.** 0x7FFFF000, 0x80000000, 0x80001000 and 0xF0000000, with
  a small section and with a large BSS (`gap-*`, `bss-*` lines), fail
  `LoadLibraryExW` and `CreateProcessW` with 193 and `NtCreateSection
  (SEC_IMAGE)` with `STATUS_INVALID_IMAGE_FORMAT`, while SizeOfImage
  0x10012000 loads (`big`, `ver-*`). `pe::MAX_IMAGE_SIZE` is now
  0x7FFF_E000 (it was 2 GiB): every refused size is refused, and so is any
  size that rounds up to 0x7FFFF000. That 0x7FFFE000 itself loads, and
  where between 0x10012000 and 0x7FFFF000 Windows' limit lies, is not
  observed.
- **Image files of 4 GiB or more.** A valid image with an overlay taking
  the file past 4 GiB (`overlay-4g`) fails `NtCreateSection(SEC_IMAGE)`
  with `STATUS_INVALID_FILE_FOR_SECTION` and the load and the process with
  193; its version resource still reads (D834). minwine refuses a file
  longer than 0xFFFFFFFF bytes in both places, without reading it: the
  loader's reader (`Client::read_image`, `MAX_IMAGE_FILE`;
  `STATUS_INVALID_FILE_FOR_SECTION`, which `RtlNtStatusToDosError` maps to
  193) and image sections (`sections::image_core`). D831 read the first
  4 GiB of such a file and loaded it. The exact boundary (4 GiB less one
  byte loads) is inferred.
- A 256 MiB overlay loads (`overlay-256m`), as before.

**Changes to D831.** Its "Not observed" list is answered by this run; its
"Why 4 GiB and 2 GiB" bounds are replaced by these. The rest stands.

**Tests.** `runtime::modules::tests::an_image_past_the_size_limit_is_an_invalid_image`
(the run's four sizes and `MAX_IMAGE_SIZE + 1`),
`client::tests::images_past_256_mib_are_read_whole` (a 4 GiB file refused,
the length rule), `nt_layer::tests::sections::image_section_statuses_follow_the_memory_manager`
(a 4 GiB file), and conformance `m11_large_image`, which now also writes
SizeOfImage 0x7FFFF000 and 0xF0000000 and a 4 GiB file and expects 193
from `LoadLibraryA` and `CreateProcessA`. `cargo fuzz run pe_parse` ran
600 s (2,102,847 runs, no failure).
