# D875. 32-bit guests (WoW64) are scheduled in M11, ahead of installer slice 1 (amends D444, D874)

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** D886
- **Superseded by:** —

**Decision.** 32-bit guests run under minwine, and the user chose on 2026-12-14 to schedule them first. They leave "Later (not scheduled)" in `docs/plan.md` §5 and are scheduled in M11, as its first item, ahead of the installer slices of D874. The milestone placement is this entry's reading: WoW64 is a game-compatibility need, and M11 is where the blocking programs are run.

**Context.** On 2026-12-14 the Notepad++ 8.9.9.1 installers were downloaded, and both the `x64` NSIS installer and the plain one have PE machine type 0x014c (i386). minwine refused the first with `unsupported machine 0x014c (x86-64 only)`, before any code ran. So the NSIS installers that slice 1 of D874 is meant to run are 32-bit stubs, and the exit criterion (a real NSIS installer to completion) needs 32-bit support. D444 had moved 32-bit guests to "Later" as an open possibility.

**Scope.** Loading and running i386 PE images, with a 32-bit guest ABI: its syscall and entry conventions, the 32-bit system DLL set and its thunks, and how a 32-bit process and its 64-bit children and handles interact. The first slice is the smallest program that runs to its own exit under it.

**Not decided here.** How 32-bit code runs: a separate 32-bit guest process with a thunk layer, or a 32-bit mode in the same process. The plan does not answer it, so CLAUDE.md requires a separate decision entry, recorded before any code, with the user's approval. Until then no code, no `api/scope.txt` tier for 32-bit DLLs, and no `docs/abi.md` section.

**Consequences.**
- D444's "32-bit guests move to Later" is amended: they are scheduled in M11.
- D874's order is amended: WoW64 comes before slice 1 (NSIS and Inno Setup). Slices 2 to 5 keep their order.
- `docs/plan.md` §1 and §5 change to match.

**Rules out.** Running any 32-bit program under minwine before its design entry is recorded. Reading Wine's WoW64 code to copy it (D1); Wine is an oracle only.
