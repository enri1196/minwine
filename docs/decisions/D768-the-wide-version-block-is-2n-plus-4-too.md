# D768. M10: the wide version block is 2n + 4 too

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D1446
- **Superseded by:** —

**Decision.** `GetFileVersionInfoSize(Ex)W` returns 2n + 4 for a version
block of n bytes, the same size as `GetFileVersionInfoSize(Ex)A` (D767).
`GetFileVersionInfo(Ex)W` with a buffer of that size copies the block and
zeroes the n + 4 bytes of room after it. This amends D767's "Not changed"
paragraph and D181's rule that the wide functions size and copy the exact
block.

## Observed

Native run 48503769901 (`m10_dxvk_imports` on windows-2025, filed
unedited in `docs/m10-evidence/dxvk/run-48503769901/`, read in the last
section of `docs/m10-evidence/dxvk/README.md`). For the program's own
348-byte RT_VERSION resource, the I-version observe line was "W size equals
A size; W size is resource size plus 352". The W size is therefore 700,
which is 2n + 4, as D767 found for the A size.

## Rule

- `GetFileVersionInfoSize(Ex)W` returns 2n + 4, where n is the block's
  `wLength`. It returns 0 when there is no block, with the error set as
  before. `GetFileVersionInfoSize(Ex)A` returns the wide size, which is now
  the same number.
- `GetFileVersionInfo(Ex)W` copies the block, truncated to the buffer. When
  the buffer holds 2n + 4 bytes, the n + 4 bytes after the block are zero.
- A buffer shorter than 2n + 4 gets the block alone, as before. Nothing
  after the block is written.
- The A functions are unchanged (D767). Their room holds minwine's ANSI
  mark and the ANSI strings.
- `VerQueryValueW` and `VerQueryValueA` are unchanged. On a block from the
  W functions, the room has no ANSI mark, so `VerQueryValueA` still fails
  a `\StringFileInfo` string there, as D767 has it. The binary values
  answer as before.

## Inferred: not observed

- What Windows writes in the room after a W block. minwine zeroes it, the
  minimal choice. It does not copy any layout or mark by guesswork.
- What the W functions do with a buffer shorter than 2n + 4.
- Whether Windows' W block is byte for byte the A block.

`m10_dxvk_imports` now checks the W size against the A size. It prints,
as an observe line, whether the W block equals the A block and what the
room holds after a buffer filled with `0xA5`, so a later native run can
settle the room.

## Consequences

- `k32_file_version_subset` expects 2n + 4 from all four size functions.
  It checks that the room after a W copy is zero and that a shorter buffer
  gets the block alone.
- No caller inside minwine depended on the exact W size. `version.dll`
  forwards to kernelbase. The A size functions now take the wide size
  directly instead of doubling it. `m9_version_probe` allocates by the W
  size, in a 64 KiB buffer.
- The W rows in `api/status.txt` stay `partial`, with the 2n + 4 size and
  the inferred zeroed room noted.

## Rules out

- **Keeping the exact W size.** Windows answered 2n + 4.
- **Filling the W room with minwine's ANSI mark or strings.** Only the A
  functions write those (D767).
