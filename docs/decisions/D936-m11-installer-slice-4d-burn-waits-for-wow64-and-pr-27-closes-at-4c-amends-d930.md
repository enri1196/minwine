# D936. M11 installer slice 4d (Burn) waits for WoW64, and PR 27 closes at 4c (amends D930)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Installer slice 4d, Burn (D930), is parked until 32-bit guests run (WoW64, D875, D876). PR 27 closes with slices 3a to 4c, and 4d returns as its own work after WoW64. D813's skip of Steam's install-script step stays in force until then. The user decided this on 2026-12-16: WoW64 does not go in the same PR, PR 27 is closed safely, and 4d resumes once WoW64 exists.

**Why.** The current `VC_redist.x64.exe` (14.52.37025, sha256 `7aca0477c32519e54d888102ecf02495c8c05f83d61858a73bf75958ddc29835`, the bundle of `docs/m11-evidence/vc-redist/observation.txt` and of the 3e hand run) has PE machine type `0x014c` (i386), optional-header magic `0x10b` (PE32) and the GUI subsystem. Its Burn engine is therefore a 32-bit program, and minwine runs no 32-bit code: D876's three prerequisite entries (low memory, mode switch and thunks, the 32-bit DLL set) are not recorded, so no WoW64 code exists. The machine type was read from the header of a copy downloaded to scratch on 2026-12-16; nothing was run and no Microsoft file is filed (D874).

**Consequences.**
- D930's part 4d is not done in PR 27. Its scope (the bundle and the MSI packages it carries, then lifting D813's skip) is unchanged and is taken up after WoW64.
- 32-bit custom-action DLLs (D931), such as the VC package's WixDependencyCheck, wait for WoW64 as before.
- `docs/plan.md`'s M11 line records 4d as waiting for WoW64.

**Rules out, for now.** Running the 32-bit Burn engine before WoW64, and a 64-bit Burn replacement of minwine's own. The second was offered to the user as an alternative and not chosen; it can come back as a new entry.
