# D717. Typed memory for X3DAUDIO_HANDLE: its writers and readers

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The 20-byte `X3DAUDIO_HANDLE` that X3DAudioInitialize
writes and X3DAudioCalculate reads (D560 item 6) becomes one packed
`#[repr(C)]` struct, `nt_types::abi::X3dAudioHandle`, which the runtime
and xaudio2_9.dll both use (D688 rules 5, 6 and 8). No byte changes: the
struct has the size and offsets the runtime wrote and read by hand until
now, and every write still writes the same 20 bytes.

**The bytes** (little-endian; offsets in bytes). `x3daudio.h` declares the
handle as `BYTE[X3DAUDIO_HANDLE_BYTESIZE]`, 20 bytes with no structure a
program may rely on; its interior is the one native run r1 shows
(`x3d-init-*`, `docs/m9-evidence/task34-xaudio2-probe-r1-windows/`) and
FAudio's `F3DAudio.c` macros give:
- `speaker_mask` (`u32`) at 0: the mask X3DAudioInitialize was given;
- `channel_count` (`u32`) at 4: the mask's bit count, 1 for mask 0 (r1
  `x3d-init-mask-0`; F3DAudio writes 0, D560 item 6);
- `lfe_index` (`u32`) at 8: the low-frequency channel's index (3 with a
  front centre, 2 without), `0xFFFFFFFF` when the mask has none;
- `speed_of_sound` (`f32`) at 12;
- `speed_epsilon` (`f32`) at 16: the speed's bits minus one (r1
  `x3d-init-speed-0` shows `0xFFFFFFFF`, so a NaN's bits are kept as
  they are).

The struct is packed (`#[repr(C, packed)]`, alignment 1), as the byte
array it stands for, and `x3daudio.h`'s other structures are (D688 rule 6).
It has no hole.

**Writers.**
- `crates/runtime/src/xaudio2/fx.rs` `x3d_init` (operation 115's
  `X3D_INIT`): FAudio's `F3DAudioInitialize8` (`sys::faudio::x3d_initialize`)
  fills the 20 bytes, the runtime replaces `channel_count`, and one
  guarded write stores all 20 into the DLL's local.
- `guest-dlls/xaudio2_9/src/lib.rs` `X3DAudioInitialize`: copies the
  handle whole into the program's `X3DAUDIO_HANDLE` (a NULL handle faults
  there, as on Windows).

**Readers.**
- `X3DAudioCalculate` (the same file): reads the program's handle whole
  into a local, which it passes to the runtime.
- `fx.rs` `x3d_input` (`X3D_CALC`): one guarded copy of the 20 bytes;
  `speaker_mask` and `channel_count` are checked against F3DAudio's speaker
  configurations (`xaudio2::x3d::handle_ok`), and the 20 bytes go to
  `F3DAudioCalculate` (`sys::faudio::x3d_calculate`) as they came.
- The program holds the handle and may copy it; it reads nothing in it
  that the SDK documents.

**One process, no version.** The handle lives in the program's memory and
the DLL's stack; no other process maps it, so D688 rule 11 does not apply.

**Context.** `nt_types::abi::x3daudio` typed X3DAudio's structures and
left the handle a byte array, because only the host looks inside it. The
byte-offset rule (D716) then flagged the runtime's reads of the mask and
the count and its store of the count, at 0 and 4. D688 rule 8 asks for an
entry naming the readers and writers before the layout is typed; D560
item 6 decided what the handle holds and stays as decided.

**Rules out.** A second spelling of the handle (byte offsets in the
runtime, a bare byte array in the DLL), and a change of its size or
offsets: the program's buffer is 20 bytes, and r1 shows Windows' bytes.
Host tests may still spell the bytes by hand, as an independent check.
