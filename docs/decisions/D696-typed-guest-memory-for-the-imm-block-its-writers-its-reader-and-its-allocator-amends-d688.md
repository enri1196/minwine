# D696. Typed guest memory for the IMM block: its writers, its reader and its allocator (amends D688)

- **Status:** active
- **Recorded:** 2026-12-04
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** ImmLockIMC's locked block (D417) is
`nt_types::window::imm::LockedImc`, 608 bytes: an `INPUTCONTEXT` (352, x64)
at 0, then four 64-byte sub-blocks (`ImcSubBlock`) at 352, 416, 480 and 544.
`INPUTCONTEXT`, `COMPOSITIONFORM` (28) and `CANDIDATEFORM` (32) are
`#[repr(C)]` structs in `nt_types::abi` (`InputContext`, `CompositionForm`,
`CandidateForm`; `abi/imm.rs`), with `LOGFONTW` (`LogFontW`, D695's
`abi/gdi.rs`) inside. They are the one definition of these layouts on every
side (D688 rules 5 and 8): nt-layer's `INPUT_CONTEXT_SIZE`, `SUB_BLOCK`,
`BLOCK_SIZE`, `LOGFONT_SIZE`, `COMPFORM_SIZE` and `CANDFORM_SIZE`, and imm32's
`BLOCK_SIZE` and `LOGFONTW`, go. No byte changes: this is the step 7 audit's
§A unit 11 together with part 2's §H unit 3.

**Amends D688 rule 8,** which named "imm32 and the program" as the block's
readers. imm32 never reads it: it allocates it and frees it. The program is
the only reader.

**The layout.** `INPUTCONTEXT` as `immdev.h` declares it (the toolchain lacks
`immdev.h`; mingw-w64's `dimm.h` declares the same structure, with no
`#pragma pack`), natural alignment on x64: `hWnd` 0, `fOpen` 8,
`ptStatusWndPos` 12, `ptSoftKbdPos` 20, `fdwConversion` 28, `fdwSentence` 32,
`lfFont` 36 (the `LOGFONTA`/`LOGFONTW` union; minwine writes the W form),
`cfCompForm` 128, `cfCandForm[4]` 156 (32 each), a 4-byte hole at 284,
`hCompStr`, `hCandInfo`, `hGuideLine`, `hPrivate` 288 to 312, `dwNumMsgBuf`
320, a 4-byte hole at 324, `hMsgBuf` 328, `fdwInit` 336, `dwReserve[3]` 340.
The holes are named zero fields. These are the offsets nt-layer's
`Context::input_context` wrote by literal, and those `user32_selfcheck` and
`m9_keyboard_probe` assert in C.

**Allocator.** imm32 `ImmLockIMC` allocates a zeroed block of
`size_of::<LockedImc>()` (608) bytes in the process heap for each lock and
offers it to the host (`LOCK`); it keeps the block when the host answers its
address and frees it otherwise. It frees the block the host hands back at the
last `ImmUnlockIMC` and at `ImmDestroyContext` (`free_locked`). A block's
size stays 608: a program can observe it (D688 rule 3).

**Writers.** The host, in the program's process:
- nt-layer `imm.rs` `Context::input_context` builds the `InputContext`:
  `hWnd`, `fOpen`, the status window position, the conversion and sentence
  modes, the font, the composition form if one was set (else zero), each
  candidate form as set or, never set, `dwIndex` 0xFFFFFFFF and the rest
  zero (D417), `hCompStr` to `hPrivate` as the addresses of the four
  sub-blocks in this block (not HIMCC handles, as today), and `fdwInit`.
  Every other byte is zero (`ptSoftKbdPos`, `dwNumMsgBuf`, `hMsgBuf`,
  `dwReserve`, the holes).
- runtime `imm.rs` `write_block` writes it whole (352 bytes) at the first
  lock and after every setter while a lock lasts. At the first lock it then
  writes each sub-block in order: `dwSize` 64 (a `u32`) and 60 zero bytes.
- The forms and the font are stored as given and given back as stored:
  runtime `imm.rs` reads `COMPOSITIONFORM`, `CANDIDATEFORM` and `LOGFONTW`
  whole from the program's buffer (the setters) and writes them whole into
  the program's buffer (the getters); `area` reads their fields. user32
  `keyboard.rs` `ime_caret` passes a `CompositionForm` it builds on its
  stack; imm32's A font functions convert between `LogFontW` and
  `LogFontA`.

**Reader.** The program, through the pointer ImmLockIMC returns, while it
holds a lock. Nothing in minwine reads the block back.

**What this rules out.** A second definition of these layouts, or a change of
the block's size, offsets or sub-block headers, without changing every side
and this entry.
