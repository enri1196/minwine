# D1030. M11: SystemFirmwareTableInformation takes its room from the buffer length, and ucrtbase's _time32 and _ctime32 (amends D797)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `NtQuerySystemInformation(SystemFirmwareTableInformation)`
(class 76) takes the room for the table from the buffer length alone:
`SystemInformationLength` less the 16-byte head. It no longer reads the
`TableBufferLength` the caller put in the head. That replaces D797's
"On input, `TableBufferLength` is the room the head offers" and its "the
table follows when it fits both the head's room and the buffer". The
rest of D797 and D806 stands. The head still comes back with
`TableBufferLength` set to the table's length, and `ReturnLength` is
still the head and the table. ucrtbase also gains `_time32` and
`_ctime32`, the next stop of the same game.

## Why

Hogwarts Legacy (with D1029's stubs, run r50 in `target/hog-work/runs/`)
stopped with an access violation at `HogwartsLegacy.exe+0x1122B727`. That
came right after two class-76 calls had both returned
`STATUS_BUFFER_TOO_SMALL`, the same stop as r45.

**Observed** in run r51, with a temporary log of each class-76 head (since
removed). The game's protected code calls `NtQuerySystemInformation` for
the `'RSMB'` table itself, not through `GetSystemFirmwareTable`. It
makes eight pairs of calls. In each pair:

- a 20-byte query, for the size;
- then a query with `SystemInformationLength` 375, the head and the
  table's size as the first query reported it.

In both queries `TableID` and `TableBufferLength` are left as they were in
memory: values such as 0, 1, 359, 0x7CDE2033 and 0xFFFFFFBA. When the
second query's `TableBufferLength` happened to be below the table's
size, minwine answered `STATUS_BUFFER_TOO_SMALL` although the buffer had
room, and the game then faulted. The last pair had 0 there.

**Inferred**, not observed on Windows: Windows' class 76 does not limit the
room by the head's `TableBufferLength`. The game passes uninitialized
values and runs on Windows, so the room must come from the buffer
length. No native run checks what Windows does with an input
`TableBufferLength` larger or smaller than the buffer. kernelbase's own
`GetSystemFirmwareTable` sets it to the buffer's size (D797), so programs
that go through kernelbase see no change. What `TableID` does on input is
not changed: `'RSMB'` has one table and takes any id (D806).

## _time32 and _ctime32

r52, with the class-76 fix, reached DXVK, vkd3d-proton, xinput and the
Steam client, then ended on `ucrtbase.dll!_time32 is not implemented`.
Neither function existed. Of the `__time32_t` forms, only these two and
`c32rtomb` were missing.

- `_time32` is `_time64` as a `__time32_t`, and -1 past 2038. That -1 is
  D892's inferred rule for the 32-bit forms.
- `_ctime32` is `_ctime64` for a `__time32_t`. A NULL or negative time is
  an invalid parameter. Past 23:59:59 January 18, 2038 UTC it is NULL with
  `EINVAL` and no handler, as `_wctime32` is (Learn "ctime, ...", D893).

Run r53 then reached the game's first-launch "Accessibility Options"
menu. It was still running when the 120-second launch limit stopped it.

## Tests

- `nt_layer::tests::firmware_table_get_ignores_the_heads_length_and_id`:
  the game's pattern with garbage `TableID` and `TableBufferLength`; one
  byte short of the table; a buffer past its mapping; a huge length.
- `nt_layer::tests::firmware_table_lists_and_refusals`: its "the room is
  the buffer's too" check is now "the room is the buffer's", and a small
  or huge `TableBufferLength` no longer decides the status.
- `conformance:m11_crt_gaps`: `_ctime32` against `asctime(_localtime64())`
  and in the same buffer; the negative, NULL and past-2038 errors;
  `_time32` against `_time64` and its out pointer.

## Rules out

- Reading the head's `TableBufferLength` as a limit, unless a native run
  shows Windows does.
- Copying any VM's firmware values (D797) to make the table's size match
  something else: the size the game asks for is the size minwine
  reports.
