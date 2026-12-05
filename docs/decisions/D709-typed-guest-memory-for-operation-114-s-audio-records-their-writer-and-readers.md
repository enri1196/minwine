# D709. Typed guest memory for operation 114's audio records: their writer and readers

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The records window-bridge operation 114 (`AUDIO`, D469 as
amended by D475) writes into the audio DLLs' memory become `#[repr(C)]`
structs in `nt_types::window::audio`, one definition the host writer and
the guest-side readers both use (D688 rules 5 and 8): `EndpointsHeader`
(16), `EndpointRecord` (560), `NotificationRecord` (48), `OpenRecord` (24)
and `StatusRecord` (136), with SDL's device format inside the endpoint,
notification and STATUS records as `DeviceFormat` (16). No byte changes:
every record keeps the size and offsets `docs/abi.md` ("M9 audio service",
**Records**) gives, which are the offsets the runtime wrote and wasapi read
by literal until now. This is the step 7 audit's part 2 §J unit 7 (§I unit
14).

**The records** (little-endian; offsets in bytes).
- **`EndpointsHeader`, 16 bytes:** `generation` (`u64`) at 0, `total`
  (`u32`, the endpoints in the table) at 8, `written` (`u32`, the records
  after this header) at 12.
- **`DeviceFormat`, 16 bytes:** SDL's choice of format for a device
  (D467): `sdl_format` (`SDL_AudioFormat`) at 0, `channels` at 4, `rate`
  at 8, `buffer_frames` at 12, each a `u32`.
- **`EndpointRecord`, 560 bytes:** `guid` (a Windows `GUID`,
  `nt_types::abi::Guid`) at 0, `direction` at 16, `state` (0 active, 1
  absent) at 20, `default` at 24, `name_len` (the full name's UTF-16
  units) at 28, `format` (`DeviceFormat`) at 32, `name` (`[u16; 256]`,
  NUL-terminated, cut at 255 units and never inside a surrogate pair) at
  48 (D475 item 5).
- **`NotificationRecord`, 48 bytes:** `generation` (`u64`) at 0,
  `direction` at 8, `kind` (`KIND_*`) at 12, `guid` at 16 (zero for "no
  default"), `format` (`DeviceFormat`) at 32, zero unless `kind` is
  `KIND_FORMAT_CHANGED` (D475 item 6).
- **`OpenRecord`, 24 bytes:** `id` (`u64`) at 0, `capacity` at 8, `min` at
  12 and `max` at 16 (non-zero only with `STATUS_INVALID_BUFFER_SIZE`),
  then a zero `u32` at 20, named `_reserved`.
- **`StatusRecord`, 136 bytes:** `direction` at 0, `state` at 4, `epoch`
  (`u64`) at 8, `capacity` at 16, `padding` at 20, `written`, `consumed`,
  `delivered` and `captured` (`u64`) at 24 to 48, `device_buffer_frames`
  at 56, `flags` (bit 0: `format` is known) at 60, `format`
  (`DeviceFormat`) at 64, `last_callback` and `query_time` (`u64`,
  performance-counter units, D475 item 9) at 80 and 88, then
  `underflows`, `silent_frames`, `overflows`, `discontinuities` and
  `reroutes` (`u64`) at 96 to 128.

None has a hole, so each is written whole with no padding byte a program
could see (D688 rule 10), and each asserts that its fields fill its size.

**Writer.** The runtime, in the program's process: `crates/runtime/src/audio.rs`.
- `endpoints` (ENDPOINTS) writes the header and then `written` endpoint
  records (`endpoint_record`), one contiguous write to `out*`.
- `notifications` (NOTIFICATIONS) writes the records it drains
  (`notification_record`), one contiguous write; a record leaves the queue
  only once it was copied.
- `open` (OPEN) writes `open_record`'s 24 bytes to `out*`: on success the
  id and capacity with `min` and `max` 0; on a refused capacity, id 0,
  the capacity asked for, `min` and `max`.
- `stream_status` (STATUS) writes `status_record`'s 136 bytes, every
  field, those wasapi does not read (`device_buffer_frames`, the format's
  `sdl_format`, `channels` and `buffer_frames`, `last_callback`, and the
  five counts from 96) included.

**Readers.** wasapi parses the bytes the guest DLL copied (`crates/wasapi`,
no `unsafe`): `table.rs` `header`, `endpoint` and `device_format` (an
endpoint record's first 48 bytes, so a caller may pass only those) and
`note`; `stream.rs` `opened` and `status`. They are called by mmdevapi
(`guest-dlls/mmdevapi`):
- `table.rs` `Table::read` gives operation 114 a zeroed heap page of the
  header and 64 records, copies the records out of it into its own heap
  block, and reads each record's `name` units in place (`Table::name`);
- `notify.rs` (the worker's `drain`) gives a zeroed heap block of 64
  notification records and reads them; `worker` and `channels_now` read
  endpoint records' formats;
- `client.rs` gives OPEN and STATUS records on its stack
  (`initialize`, `stream_status`) and reads endpoint records
  (`endpoint_of`);
- `store.rs` reads an endpoint record's format (`get_value`,
  `PKEY_AudioEngine_DeviceFormat`).

No program reads these records: every buffer operation 114 writes them
into is the DLL's own, so their sizes are free in principle (D688 rule 3),
and they stay as they are.

**One process, no version.** Both sides run in the program's process and
are built together; the records travel through guest memory the DLL
gives, never through a region another process maps. D688 rule 11's
`VERSION` does not apply and none is added.

**Context.** D688 rule 8 lists the op-114 audio records among the shared
layouts still without an entry naming their readers and writers. D475
(items 5, 6 and 9) and `docs/abi.md` give the layouts; D480 item 9 and
D481 give mmdevapi's table and notification reads. Before this entry the
sizes were defined in `nt_types::window::audio` and again in wasapi, with
mmdevapi asserting them equal, and the offsets were written by hand on
both sides with nothing checking them against each other. Those entries
stay as decided.

**Rules out.** A second definition of these records (no host byte
offsets, no wasapi constants of their own; wasapi's `HEADER`, `ENDPOINT`,
`NAME`, `NOTIFICATION`, `OPEN_SIZE` and `STATUS_SIZE` are the structs'
sizes and offsets), and a change of their sizes, offsets or written
ranges without changing every side, `docs/abi.md` and a new entry. Host
tests may still spell the bytes by hand, as an independent check.
