# D707. Typed guest memory for the platform request, its completion and the callback frame: their writers and readers

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The three layouts of the private platform and callback
bridges (D230, D231; `docs/abi.md`, "M9 original-main service and callback
bridge") become `#[repr(C)]` structs in `nt_types::platform`, the one
definition the host uses, and the C guest programs that build them assert
the same offsets (D688 rules 5 and 8). This entry names each layout's
writers and readers. No byte changes: the sizes, offsets and checks stay
as `docs/abi.md` describes them. This is the step 7 audit's part 2 §I unit
13.

**The request header: `PlatformRequest`, 32 bytes.** `version` (`u32`, 1)
at 0, `operation` at 4, `length` (the payload's bytes) at 8, `timeout_ms`
at 12, `generation` (`u64`) at 16, `request_id` at 24; the payload follows
at 32.
- **Writers:** the C programs `tests/guest-progs/m9_callback_abi.c` and
  `m9_platform_video.c` (which includes it), as their `Request`, on the
  stack. guest-common `platform.rs` `request` passes an envelope's bytes
  through without reading them and has no caller.
- **Reader:** nt-abi `platform.rs` `decode` copies the header and payload
  once (32 to 4128 bytes, exactly the length given) and checks the
  version, the operation, the length, the timeout and the completion's
  capacity before anything runs.

**The completion header: `PlatformCompletion`, 64 bytes.** `version`
(`u32`, 1) at 0, `status` (0) at 4, `length` (the payload's bytes) at 8, a
zero `u32` at 12, `generation` (`u64`) at 16, `sequence` at 24,
`request_id` at 32, `owner_tid` (`u32`, the SDL owner's Linux thread) at
40, `guest_tid` (the calling Windows thread) at 44, `pumps` (`u64`) at 48,
`worker_tid` (`u32`, the calling Linux thread) at 56 and a zero `u32` at
60; the payload follows at 64.
- **Writer:** runtime `platform.rs` `platform_request`. It first reads the
  whole capacity and writes it back unchanged (the probe before any side
  effect), then writes the header and the payload in one output, every
  header byte written (`status` and the two reserved words as 0).
- **Readers:** the C programs' `Answer`.

**The callback frame: `CallbackFrame`, 16 to 144 bytes.** `version`
(`u32`, 1) at 0, `count` (0 to 16) at 4, `float_mask` at 8, a zero `u32`
at 12, then `count` `u64` argument slots from 16 (`args: [u64; 16]`; only
the first `count` are sent).
- **Writer:** `m9_callback_abi.c`'s `Frame`, on the stack; the call passes
  `16 + 8 * count` as the length.
- **Reader:** nt-abi `platform.rs` `decode_callback` copies exactly that
  length once and checks the version, the count against the length, the
  reserved word and the mask. Runtime `callbacks.rs` `callback_request`
  takes the decoded arguments; it does not read the frame.

**What the struct sizes replace.** `nt_types::platform::{HEADER_SIZE,
COMPLETION_SIZE, CALLBACK_HEADER}` go: the struct sizes and the offset of
`CallbackFrame::args` replace them. `MAX_PAYLOAD`, `MAX_COMPLETION` and
`MAX_CALLBACK_ARGS` stay, the last two from the structs.

**The C side.** The programs keep their own `typedef`s (C cannot use the
Rust ones) with `_Static_assert`s of each offset and size against the same
literals, so a change on either side fails a build.

**Rules out.** A change to these layouts' sizes or offsets without a new
entry, a host byte offset for them outside a test, and a completion that
leaves a header byte unwritten.
