# D1227. The report of a fault in 32-bit code has its stack

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

An exception nothing handles in 32-bit code logs more than D1131's one line of
registers:

- `EBX`, `ECX`, `EDX`, `ESI` and `EDI` in a second line;
- ` caller module+offset` for each caller found by the saved `EBP`s, 32 at most;
- ` stack esp+offset module+offset` for the words near `ESP` that point into a
  module, 24 at most, as a function of 32-bit code may keep no `EBP`.

In both widths the first line says for an access violation what it did and
where: `unhandled exception 0xC0000005 at 0x401464 reading 0x1234`.

ntdll reads only the thread's own stack and its own module list for it, so the
report raises no exception of its own. The words of the stack scan are hints,
not frames: a value left over from an earlier call looks the same.

This amends D1131, whose report on x86 was a stand-in for D843's. The exit
report (D853) still has no 32-bit form.
