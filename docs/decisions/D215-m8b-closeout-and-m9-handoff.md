# D215. M8b closeout and M9 handoff

- **Status:** active
- **Recorded:** 2026-11-07
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-07 after Task 24's closeout audit. Tasks 18, 19 and 21 are
closed under D209's documented-partial policy, with remaining gaps and
milestone ownership recorded in D211 and D214. Task 22's release-candidate
validation and Task 23's clean two-engine comparison are complete. The Task 23
measurement is commit `82b2e65942f2b94d2fff46d2bdfe5574e817b24b`; the installed
CachyOS znver4 Wine 11.21-1.1 reference is not pinned, as recorded with hashes
and host conditions in its run metadata. Startup-entry and trivial NT-query
medians beat that reference.

For Task 24 validation, `IMPLEMENTED` is 8. Default conformance passed all
selected cases, including M8; explicit corpus mode passed all 9 eligible
programs and reported 7 `needs=M9` and 3 `needs=M11` exclusions. The full
math-reference release run is recorded in Task 22 (28 passed, 1 ignored).
`cargo xtask ci --without-math-reference` passed after activation, including
strict API status and generated-table checks. A redundant default debug `ci`
run reached `analytic_complex_mathematical_acceptance` without completing and
was stopped; no passing result is claimed for that run. No math/runtime/guest
implementation changed after the measured checkpoint; only milestone
selection, its selector test, and documentation changed.

M8 is complete and M9 is next. The first M9 task is to establish the user32
window and message-loop foundation over SDL3, beginning with the window-class,
`CreateWindowEx`, per-thread queue, `PeekMessage`/`GetMessage`/`DispatchMessage`
and window-procedure path, plus a focused SDL-free Win32 conformance fixture.
This decision does not start M9 implementation.
