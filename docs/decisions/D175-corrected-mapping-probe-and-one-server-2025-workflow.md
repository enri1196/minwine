# D175. Corrected mapping probe and one Server 2025 workflow

- **Status:** active
- **Recorded:** 2026-11-04
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Recorded on 2026-11-04 before implementation, on the user's instruction
to fix the probe and unify its workflow around 2025. D173 remains a draft;
this instruction authorizes evidence collection, not its runtime amendments.

- Keep the workflow name `file-mapping-probe` and the existing probe path.
  Use one explicit `windows-2025` runner, removing the two-kernel matrix.
  GitHub's runner-images list documents that label for Server 2025:
  https://github.com/actions/runner-images#available-images . Retain both
  previous runs' 2022 and 2025 artifacts as historical evidence. Windows
  10 build 19045 remains deferred; a Server run cannot substitute for it.
- Increment the probe output format to 2. Preserve existing group indices
  and append groups covering file-access/protection combinations, file
  extension and position, direct NtOpenSection, name lifetime, wrong-type
  and pseudo section handles, NOACCESS view rights, occupied map bases,
  adjacent-view flush boundaries, and shared/COW file-visible effects.
- Fix p2_free by selecting its free range after all view setup, querying
  its MEM_FREE state immediately before the syscall, and checking that it
  is outside the view. Print those preconditions and the surviving view
  afterward. A failed setup makes the group fail visibly instead of
  treating a test of the wrong address as a Windows observation.
- New groups check only their setup and record API outputs and actual
  bytes. They do not assert expected Windows statuses or depend on Wine
  values. Existing per-group child processes and time limits remain.
  File readback establishes file-visible coherence, not disk durability
  or which pages size-zero flush writes to physical storage.
- No destructive disk-full experiment, new NT prototype for undocumented
  protection calls, or image-unmap experiment is added. Those gaps remain
  explicit. No runtime, API status, scope or conformance golden changes.
- Validate a no-CRT x64 PE build and imports locally, the workflow's YAML
  and single-runner configuration, and probe/harness execution under Wine
  as a smoke check only. Actual Server 2025 output must come from the
  user-triggered GitHub run after these changes are committed and pushed.
