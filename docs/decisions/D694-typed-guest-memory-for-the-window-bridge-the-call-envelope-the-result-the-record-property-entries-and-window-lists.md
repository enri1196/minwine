# D694. Typed guest memory for the window bridge: the call envelope, the result, the record, property entries and window lists

- **Status:** active
- **Recorded:** 2026-12-04
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The layouts that cross the private window bridge
(`MinwineWindow`, Local call 83, D233) between the guest DLLs and the host
become `#[repr(C)]` structs in `nt_types::window`, with one definition
that both sides use (D688 rules 5 and 8). This entry names each layout's
bytes, writers and readers. No byte changes: every block keeps today's
size and offsets, and every write its bytes. This is the step 7 audit's
§A unit 8 together with part 2's §I unit 5.

The commit that lands with this entry types the call envelope, the result,
the property entries and the window lists on both sides. The record is
described here but stays as it is (`[u64; 8]` slots and
`nt_types::window::record`'s offsets) until a later commit types it: its
arms give the same eight slots different meanings per operation, which
needs its own design (see "The record").

**The call envelope: `WindowCall`, 96 bytes.** Twelve little-endian `u64`
slots, `args` at 0, as `docs/abi.md` ("M9 user32 window bridge")
describes them. The slots an operation does not use are zero.
- **Writers:** each guest wrapper builds it on its stack and passes its
  address as the call's second argument:
  - user32 `lib.rs` `call_e`, gdi32 `lib.rs` `call_e` and shcore `lib.rs`
    `call_e`: the arguments from slot 0;
  - imm32 `lib.rs` `bridge` and xaudio2_9 `base.rs` `x`: the selector in
    slot 0, the arguments from slot 1;
  - kernelbase `power.rs` `call`: the selector and one argument;
  - xinput1_4 `lib.rs` `call`, dinput-core `base.rs` `call` and mmdevapi
    `base.rs` `call`: the arguments from slot 0, any past the twelfth
    dropped.
- **Reader:** nt-abi `window.rs` `decode` copies the 96 bytes once. An
  address whose end overflows is `STATUS_ACCESS_VIOLATION`, as is an
  unreadable one; there is no alignment check.
- `nt_types::window::{ARG_BYTES, RESULT_BYTES}` go: the structs' sizes
  replace them.

**The result: `WindowResult`, 16 bytes.** `value` (`u64`) at 0, `error`
(`u32`, a Win32 error, 0 for none) at 8 and `reserved` (`u32`, zero) at
12.
- **Writer:** runtime `windows.rs` `window_request`. It first reads the 16
  bytes and writes them back unchanged (the output is validated before
  any operation runs), then writes all 16 bytes, `reserved` as 0. A
  failed `GET` answers `u64::MAX`, any other failure 0.
- **Checks on the way in:** nt-abi `decode` rejects a NULL result
  (`STATUS_ACCESS_VIOLATION`), one not 8-aligned
  (`STATUS_DATATYPE_MISALIGNMENT`) and one whose end overflows.
- **Readers:** the nine wrappers above. A status other than
  `STATUS_SUCCESS` means the result was not written, and each wrapper
  answers its own failure. mmdevapi and xaudio2_9 test the whole second
  `u64` (`error` and `reserved`) for zero, the others `error` alone; as
  the host always writes `reserved` as 0, both read the same.

**The property entries: `PropEntry`, 16 bytes each.** `atom` (`u64`, the
property's `ATOM` zero-extended) at 0, `value` (`u64`) at 8. The entries
are consecutive, newest first.
- **Writer:** runtime `focus.rs` `prop_op`, selector `prop::LIST`. It
  writes the first `min(count, capacity)` entries and nothing at all when
  that is 0, and answers the property count.
- **Reader:** user32 `props.rs` `enum_props` (EnumProps and EnumPropsEx,
  A and W). It asks for the count, allocates `16 * count` bytes of
  process heap, asks again with that capacity and reads
  `min(answer, count)` entries.

**The window lists: `u64` handles, no struct.** The relation selectors
`relation::TOP_LEVEL`, `CHILDREN` and `OWNED` write consecutive `u64`
window handles, in z-order. A list is an array of the element type, so
no struct is added: the guest reads it as a `GuestSlice<u64>`, and the
host writes each handle with the same little-endian codec.
- **Writer:** runtime `focus.rs` `relation_op`. It writes the first
  `min(count, capacity)` handles and nothing when that is 0, and answers
  the count (`TOP_LEVEL` also counts other processes' top-level windows,
  D538).
- **Readers:** user32, each into a process-heap block of
  `8 * max(count, 1)` bytes:
  - `lib.rs` `listed` (`CHILDREN`, `OWNED`), for DestroyWindow,
    `destroy_pre` and `ncdestroy_post`, and for `geometry.rs`
    `owned_hide` and `owned_show`;
  - `focus.rs` `snapshot` (`TOP_LEVEL`, `CHILDREN`) and `each`, for
    EnumWindows, EnumThreadWindows and EnumChildWindows.

**The record, 64 bytes (not typed yet).** Eight `u64` slots in a zeroed
local of user32, whose address an operation takes as one of its
arguments. Its arms:
- **The message record** (`nt_types::window::record`: `KIND` 0, `HWND` 8,
  `MESSAGE` 16, `WPARAM` 24, `LPARAM` 32, `PROC` 40, `FLAGS` 48, `EXTRA`
  56):
  - written whole by runtime `windows.rs` `write_record` for `PEEK` and
    `GET`, `SEND`, `SEND_WAIT`, `DISPATCH`, `PROC` and `CALL_PROC`, and
    by runtime `hooks.rs` for `hook::FORWARD`'s pending record;
  - read by user32 `lib.rs` (`serve`, `unicode_of`, `ansi_source`,
    `same_dpi`, `proc_of`, message retrieval, the sends, DispatchMessage,
    CallWindowProc) and `hooks.rs` (`forward`, `input_blocked`).
- **The hook step:** the hook's procedure, handle, owner thread, sequence,
  global flag, type and whether a frame was pushed, then a zero slot.
  Runtime `hooks.rs` `step_record` and `write_step` write it whole for
  `hook::BEGIN`, `BEGIN_AT` and `NEXT`; user32 `hooks.rs` `run` and
  `forward` read it.
- **The focus plan step:** runtime `focus.rs` writes it whole for
  `focus::NEXT`; user32 `focus.rs` `send_steps` reads it.
- **Painting:** runtime `paint.rs` writes all 64 bytes for `BEGIN_PAINT`
  (slots 1, 2 and 7 set, the rest zero) and `ERASE_NOW` (slots 1 and 5
  set); user32 `lib.rs` BeginPaint and `erase_now` read them.
- **Shorter answers:** runtime `geometry.rs` `write_slots` writes fewer
  slots for `ADJUST`, `POS_DEFAULT`, `SHOW_PLAN`, `DPI_CHANGE` and
  `CREATE_GEOMETRY`'s step 2. `SHOW_PLAN`'s second call also reads slot
  6, the `MINMAXINFO` address user32 `geometry.rs` `show_window` wrote
  there. user32 `geometry.rs` (`adjust`, `default_poschanged`,
  `show_window`, `serve_private`) and `lib.rs` (window creation) read
  them. `CREATE_GEOMETRY`'s step 0 takes a separate two-slot local
  (`RECT` and `MINMAXINFO` addresses), not the record.

Typing the record means a struct for the message arm and, for each other
arm, either its own struct or the slots kept as they are. That is a
separate commit, which names its choice; this entry already names the
record's writers and readers for it (rule 8).

**Context.** D233 and `docs/abi.md` describe the envelope's bytes and
D366 the property and relation selectors; none of them names the code on
each side, and D688 rule 8 lists these layouts as shared ones still
without such an entry. Those entries stay as decided.

**Rules out.**
- A second definition of the envelope, the result or the property entry
  on either side: no wrapper's own `[u64; 12]` or `[u64; 2]`, no host
  byte offsets for them. Host tests may still spell the bytes by hand, as
  an independent check of the wire.
- A size or offset change to any of these blocks without a new entry, and
  any write of the result that leaves `reserved` other than 0.
