# D695. Typed guest memory for the font enumeration record: its writers and readers

- **Status:** active
- **Recorded:** 2026-12-04
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The record the host writes for `nt_types::window::gdi_text::ENUM`
(D433) is an `ENUMLOGFONTEXW` (348 bytes) at 0 followed by a
`NEWTEXTMETRICEXW` (100 bytes) at `ENUM_METRICS` (348), with no gap; records
follow each other every `ENUM_RECORD` (448) bytes. Both SDK structures are
`#[repr(C)]` structs in `nt_types::abi::gdi` (`EnumLogFontExW`,
`NewTextMetricExW`, with `NewTextMetricW`, `FontSignature` and the A forms
EnumFontFamiliesA builds), the one definition of these layouts (D688 rules 5
and 8). `gdi.rs` asserts that their sizes are `ENUM_METRICS` and
`ENUM_RECORD`. No byte changes: this is the step 7 audit's §A unit 10.

**Writers.**
- Runtime `text.rs` `enum_fonts` writes each record whole into the buffer
  gdi32 passes, from `text::Enumerated::logfont_w` (LOGFONTW at 0, the full
  name at 92, the style at 220, the script at 284, every byte written, unused
  units zero) and `metrics_w` (TEXTMETRICW at 0, the ntm fields from 60,
  FONTSIGNATURE from 76).
- They stay byte arrays until part 2's §G unit 21 moves `text` onto these
  structs (the `text` crate does not depend on `nt-types` yet). Until then
  the size asserts above and this entry tie the two sides.

**Readers.**
- gdi32 `text.rs` `fonts` allocates the buffer (`n * ENUM_RECORD` bytes in the
  process heap) and `each_font` walks it by `ENUM_RECORD`.
- EnumFontFamiliesW and EnumFontFamiliesExW pass the record's address and
  `record + ENUM_METRICS` to the program's procedure, which reads them as
  ENUMLOGFONT(EX)W and NEWTEXTMETRIC(EX)W.
- EnumFontFamiliesA reads them through `GuestPtr<EnumLogFontExW>` and
  `GuestPtr<NewTextMetricExW>` and builds `EnumLogFontExA` (188) and
  `NewTextMetricExA` (96) locals for the procedure: the names narrowed in
  the ANSI code page, the four TEXTMETRIC characters as bytes (above 0xFF:
  0xFF), the padding zero.
- Runtime's dispatch test (`dispatch/tests/windows.rs`) reads lfHeight,
  the face, elfScript and tmHeight at their offsets.

**What this rules out.** A second definition of the record's parts, or a
change of their order, size or stride, without changing both sides and this
entry.
