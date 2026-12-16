# D901. An image maps a section's raw bytes up to its VirtualSize rounded up to the SectionAlignment (amends D445)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** When minwine lays out an image (`pe::layout`, used by
`pe::map` for every module the loader maps and by `pe::section_image` for
`SEC_IMAGE` views, D445), each section with raw data gets
`min(SizeOfRawData, align_up(VirtualSize, SectionAlignment), SizeOfImage - VirtualAddress)`
bytes of the file at its RVA; the rest of the image is zero. A section
whose `VirtualSize` is 0 still stands for its raw size (as `parse` already
did), so all of its raw data is mapped. Images mapped flat
(`SectionAlignment` below the page size) are unchanged. `pe::file_offset`
uses the same length, so header facts read from the file agree with the
mapped bytes. This replaces the M0 rule `min(SizeOfRawData, VirtualSize)`
that D445's body states for image sections; that rule was never observed.

**Evidence.** Native run 49801712176 of
`tests/guest-progs/m11_section_tail_probe.c` on Windows Server 2025
(10.0.26100), filed at
`docs/m11-evidence/section-tail/run-49801712176/m11_section_tail_probe/`.
For both `LoadLibraryExW` and `NtCreateSection(SEC_IMAGE)` plus
`NtMapViewOfSection`:

- When `SizeOfRawData` is larger than `VirtualSize`, the file's bytes past
  `VirtualSize` are mapped up to `VirtualSize` rounded up to the page:
  cases `in-page` (0x100 / 0x400), `next-page` (0x1100 / 0x1400) and
  `game` (0x112e0 / 0x11400, code), lines `*-tail file`.
- `into-next` (0x100 / 0x1400, the next section at RVA 0x2000) loads; the
  page at 0x2000 holds the next section's own data (`*-over other@0x0`,
  `*-b file`), so the copy stops at the rounded `VirtualSize`.
- `vs-zero` (0 / 0x400) maps the raw size, as minwine already did.
- `past-page` (0x100 / 0x1400, the next section at 0x3000, so the raw
  data would reach a page no section covers): Windows refuses the image,
  `LoadLibraryExW` error 193 and `NtCreateSection` 0xC000007B.

The probe's images have `SectionAlignment` 0x1000, so the run shows page
rounding only. **Inferred, not observed:** that the rounding is to the
`SectionAlignment` for images with a larger one, and the clamp to
`SizeOfImage` (the image ends there in minwine's map buffer; no case had a
rounded `VirtualSize` past `SizeOfImage`).

**Why.** Clair Obscur: Expedition 33's SteamStub wrapper decrypts its
`.text` up to `SizeOfRawData` (0x11400 against a `VirtualSize` of
0x112e0). Under the old rule its last 0x120 bytes of ciphertext were zero,
the decrypt's length check failed, and the stub reported "Application load
error D:0000065432" (status D). A gdb trace of the stub found the check.

**Left out: the past-page refusal.** Only that one layout was observed,
not the rule Windows applies (whether it compares the raw data with the
next section, with the rounded `VirtualSize`, or with something else), so
minwine does not refuse such images; it loads them and maps one page of
the section's raw data, never the gap page. Implementing a refusal from a
single case would risk refusing images Windows loads. A later probe that
pins the rule can add it.

**Safety of the copy.** `parse` puts each section at or past the previous
section's `VirtualSize` rounded up to the `SectionAlignment` (otherwise
`SectionOverlap`), and every section's RVA is aligned, so the new length
never reaches the next section's bytes. Raw data is checked to lie in the
file (`SectionDataOutOfFile`), and the clamp keeps the copy inside
`SizeOfImage`. Tests: `crates/pe/src/tests.rs`
(`raw_bytes_past_virtual_size_are_mapped_to_the_page_end`,
`raw_bytes_stop_at_the_rounded_virtual_size`,
`raw_bytes_never_run_past_the_image`).
