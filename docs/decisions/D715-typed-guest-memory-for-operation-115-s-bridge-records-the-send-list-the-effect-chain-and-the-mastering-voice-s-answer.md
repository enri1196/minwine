# D715. Typed guest memory for operation 115's bridge records: the send list, the effect chain and the mastering voice's answer

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The three records xaudio2_9.dll and the runtime pass each
other through window-bridge operation 115 (`XAUDIO2`, D550 item 5) become
`#[repr(C)]` structs in `nt_types::window::xaudio2`, one definition the
writer and the reader both use (D688 rules 5 and 8): `SendEntry` (16),
`ChainEntry` (24) and `MasterAnswer` (8). No byte changes: each keeps the
size and offsets `docs/abi.md` ("M9 XAudio2", selectors 6, 7, 22, 23 and
39) gives, which both sides wrote and read by hand until now. This is the
step 7 audit's part 2 §I unit 16 for its xaudio2 records.

**The records** (little-endian; offsets in bytes).
- **`SendEntry`, 16 bytes:** one entry of a send list, `voice` (`u64`, the
  target's operation 115 voice id) at 0 and `flags` (`u64`, the send's
  `XAUDIO2_SEND_*` flags) at 8. A list is `count` entries back to back; the
  count `SENDS_DEFAULT` (`u64::MAX`) stands for a NULL list and has none.
- **`ChainEntry`, 24 bytes:** one effect of an effect chain, `effect`
  (`u64`, the operation 115 effect id) at 0, `initial_state` (`u64`, the
  descriptor's `InitialState` BOOL) at 8 and `output_channels` (`u64`) at
  16. A chain is `count` entries back to back, 0 for none.
- **`MasterAnswer`, 8 bytes:** what MASTER_CREATE writes to its `out*`:
  `voice` (`u32`, the mastering voice's id) at 0 and `quantum` (`u32`, the
  engine's quantum in frames) at 4.

None has a hole: each is written whole, with no padding byte, and each
asserts that its fields fill its size (D688 rule 10).

**Writers and readers.**
- **Send lists:** xaudio2_9 writes them (`guest-dlls/xaudio2_9/src/voice.rs`
  `send_ids`, into a process-heap `Vec` it owns for the call, from the
  program's `XAUDIO2_VOICE_SENDS`), for `create_source`, `create_submix`
  and `set_output_voices`. The runtime reads them
  (`crates/runtime/src/xaudio2.rs` `read_sends`, one guarded copy of
  `16 * count` bytes) for SOURCE_CREATE, SUBMIX_CREATE and OUTPUT_VOICES.
- **Effect chains:** xaudio2_9 writes them (`voice.rs` `chain_ids`, into a
  process-heap `Vec`, from the program's `XAUDIO2_EFFECT_CHAIN`), for
  `create_source`, `create_submix`, `set_effect_chain` and `engine.rs`
  `create_mastering_voice`. The runtime reads them
  (`crates/runtime/src/xaudio2/fx.rs` `read_chain`, one guarded copy of
  `24 * count` bytes) for SOURCE_CREATE, SUBMIX_CREATE and CHAIN.
- **The mastering voice's answer:** the runtime writes it
  (`xaudio2.rs` `master_create`, one guarded write of 8 bytes, before the
  voice enters the tables). xaudio2_9 reads it (`engine.rs`
  `cmd_master_create`, a `MasterAnswer` on the engine thread's stack) and
  takes the quantum from it; the voice id it uses is the answer's high
  half, the same value.

No program reads these records: every buffer they travel through is the
DLL's own (its heap `Vec`s and its stack), so their sizes are free in
principle (D688 rule 3), and they stay as they are.

**One process, no version.** Both sides run in the program's process and
are built together; the records travel through guest memory the DLL gives,
never through a region another process maps. D688 rule 11's `VERSION` does
not apply and none is added.

**Context.** D688 rule 8 asks for an entry naming the readers and writers
of each layout minwine shares across the guest and the host before it is
typed. The step 7 audit's part 2 §I lists these three among operation
115's shared records (`read_sends`, `master_create`, `read_chain`), until
now spelled `[u64; 2]`, `[u64; 3]` and `[u32; 2]` on the DLL's side and
by byte offsets on the runtime's. D550 item 5 and `docs/abi.md` give the
layouts; they stay as decided. The SDK structures the same calls carry
(`XAUDIO2_VOICE_SENDS`, `XAUDIO2_EFFECT_CHAIN` and their descriptors) are
the program's, not minwine's, and live in `nt_types::abi` (D688 rule 5).

**Rules out.** A second definition of these records (no host byte offsets
and no DLL arrays standing for them), and a change of their sizes, offsets
or written ranges without changing both sides, `docs/abi.md` and a new
entry. Host tests may still spell the bytes by hand, as an independent
check.
