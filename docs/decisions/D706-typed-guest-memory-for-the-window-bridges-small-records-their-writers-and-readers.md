# D706. Typed guest memory for the window bridge's small records: their writers and readers

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The small records that cross the window bridge
(`MinwineWindow`, D233) between user32 or gdi32 and the host, other than
those D694 and D695 name, become `#[repr(C)]` structs in
`nt_types::window`, with one definition both sides use (D688 rules 5 and
8). This entry names each record's bytes, writers and readers. No byte
changes: every record keeps today's size and offsets, every host write
writes the bytes it wrote before, and every partial write keeps its range.
This is the step 7 audit's part 2 §I unit 16 (its xaudio2 records stay
for the audio units).

Each record is a local of the guest DLL, on its stack, whose address the
call passes, unless said otherwise. No program sees these locals, so their
sizes are free (D688 rule 3); the values a program sees are the ones the
guest copies out of them, as before.

**The monitor entry: `MonitorEntry`, 24 bytes.** `monitor` (`u64`, the
`HMONITOR`) at 0, `rect` (`RECT`, the monitor's rectangle in the caller's
view, clipped) at 8.
- **Writer:** runtime `geometry.rs` `monitors_call` (`MONITORS`): the
  first `min(count, capacity)` entries, consecutive, and nothing else; the
  value is the count.
- **Reader:** user32 `geometry.rs` `EnumDisplayMonitors`, into 16 entries.
  It passes the procedure a copy of each `rect` in its own local, as
  before.

**The scroll state: `ScrollState`, 28 bytes.** Seven 32-bit values: `min`
at 0, `max` at 4, `page` at 8, `pos` at 12, `track` at 16, `disabled` (the
disabled arrows) at 20 and `shown` (1 when the bar shows) at 24.
- **Writer:** runtime `scroll.rs` `scroll_op` (`scroll::INFO`), all 28
  bytes.
- **Reader:** user32 `scroll.rs` `state`.

**The clipboard's records.**
- `ClipboardStep`, 24 bytes: `kind` at 0, `first` at 8, `second` at 16.
  The kinds: 1 a handle (`first`), 2 a render (`first` the owner window,
  `second` the format), 3 a conversion (`first` the source format,
  `second` its handle), 4 a fetch from another client (`first` the
  format); unused slots are 0. Runtime `clipboard.rs` `clipboard_op`
  (`clipboard::GET`) writes all 24 bytes; user32 `clipboard.rs`
  `GetClipboardData` reads it.
- `ClipboardPeek`, 16 bytes: `kind` at 0 (0 none, 1 a handle, 2 delayed),
  `handle` at 8. `clipboard::PEEK` writes both slots; user32
  `clipboard.rs` reads it when CloseClipboard makes its snapshot and in
  `native_render`.

**The caret's drawing: `CaretRecord`, 40 bytes.** `hwnd` at 0, then the
rectangle to invert as sign-extended `u64` slots: `x` at 8, `y` at 16,
`width` (at least 1) at 24 and `height` at 32.
- **Writer:** runtime `cursor.rs` (`cursor::CARET_INVERT`), all 40 bytes,
  whether or not the caret flips.
- **Reader:** user32 `cursor.rs` `caret_paint`.

**Mouse tracking: `TrackState`, 24 bytes.** `flags` (the `TME_*` flags) at
0, `hwnd` at 8, `hover` (the hover time, 0 for none) at 16; all zero when
the thread tracks nothing.
- **Writer:** runtime `mouse.rs` (`mouse::TRACK_QUERY`), all 24 bytes.
- **Reader:** user32 `mouse.rs` `TrackMouseEvent(TME_QUERY)`, which copies
  the three into the program's `TRACKMOUSEEVENT` field by field.

**Layered attributes: `LayeredAttributes`, 12 bytes.** `key` (`u32`, the
colour key) at 0, `alpha` (`u32`, the alpha byte zero-extended) at 4,
`flags` (`u32`, `LWA_*`) at 8.
- **Writer:** runtime `shape.rs` (`shape::LAYERED_GET`), all 12 bytes.
- **Reader:** user32 `shape.rs` `GetLayeredWindowAttributes`, which
  writes each to the program's pointer when that is not NULL.

**The IME event: `ImeEvent`, 40 bytes.** A zero slot at 0, then `hwnd` at
8, `message` at 16, `wparam` at 24 and `lparam` at 32 (D418).
- **Writer:** runtime `imm.rs` (`imm::TAKE`), all 40 bytes when an event
  is taken, nothing when none waits.
- **Reader:** user32 `keyboard.rs` `send_compositions`.

**GDI's records.**
- **`FreeBits`, 16 bytes:** `base` at 0 and `len` at 8, the DIB bits
  gdi32 committed for a bitmap that the host no longer needs, `(0, 0)`
  for none.
  - Writers: runtime `paint.rs` `write_free` (`GDI_DELETE_DC`,
    `GDI_SELECT`, `GDI_DELETE`) and `gdi_dc.rs` `write_free_bits`
    (`gdi_dc::RESTORE`): all 16 bytes, nothing when the address is NULL.
  - Readers: gdi32 `lib.rs` `free_bits` (SelectObject, DeleteObject,
    DeleteDC) and `dc.rs` `RestoreDC`. user32 `controls.rs` `select`
    passes one and does not read it; user32's other `GDI_DELETE` calls
    pass NULL.
- **`DibPrepare`, 16 bytes:** `size` (the bits' byte count) at 0 and
  `flags` at 8 (bit 0: leave `*ppvBits` alone; bit 1: set
  ERROR_INVALID_PARAMETER on success).
  - Writer: runtime `paint.rs` (`GDI_DIB_PREPARE`). A success writes all
    16 bytes; a refusal writes only `flags`, and a failure to write it is
    ignored (the audit's "partial writes", D688 rule 10).
  - Reader: gdi32 `lib.rs` `CreateDIBSection`, whose local starts zeroed.
- **`StretchDibits`, 104 bytes:** StretchDIBits' thirteen arguments as
  `u64` slots, the signed ones sign-extended: `hdc` at 0, `x`, `y`,
  `width`, `height` at 8 to 32, `src_x`, `src_y`, `src_width`,
  `src_height` at 40 to 64, `bits` at 72, `info` at 80, `usage` at 88,
  `rop` at 96.
  - Writer: gdi32 `lib.rs` `StretchDIBits`.
  - Reader: runtime `paint.rs` (`GDI_STRETCH_DIBITS`), which copies the
    104 bytes once.

**D694's shorter answers, as typed.** D694 names the writers and readers
of the geometry answers that write fewer than the record's 64 bytes and
leaves each arm's struct to the commit that types it. They become structs
of the bytes they carry, so each host write is whole and writes the bytes
it wrote before:
- `FrameSides` (32): `ADJUST`'s four frame thicknesses, sign-extended.
- `ShowPlan` (56): `SHOW_PLAN`'s `step` (`ShowStep`, 48: the plan bits and
  SetWindowPos' x, y, cx, cy and flags), which the host writes, then
  `minmax` at 48, the `MINMAXINFO` address user32 writes for the second
  call and the host only reads.
- `MoveSize` (32): `POS_DEFAULT`'s and `CREATE_GEOMETRY` step 2's zero
  slot, WM_MOVE's lParam, WM_SIZE's wParam and lParam.
- `DpiChange` (24): `DPI_CHANGE`'s zero slot, the new DPI and whether the
  window is per-monitor v2.
- `CreateGeometry` (16): `CREATE_GEOMETRY` step 0's `RECT` and
  `MINMAXINFO` addresses, which the host reads.

**Context.** D688 rule 8 lists "the user32 bridge records" as shared
layouts still without such an entry. D694 covers the envelope, the result,
the record's arms, property entries and window lists; D695 the font
enumeration record; D696 the IMM block and its sub-blocks. Those entries
stay as decided.

**Rules out.** A second definition of any of these records on either side
(no `[u64; N]` or `[i32; 7]` locals for them, no host byte offsets), and a
change to their sizes, offsets or written ranges without a new entry.
Host tests may still spell the bytes by hand, as an independent check.
