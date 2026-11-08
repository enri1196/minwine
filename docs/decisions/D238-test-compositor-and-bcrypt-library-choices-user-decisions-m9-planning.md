# D238. Test compositor and bcrypt library choices (user decisions, M9 planning)

- **Status:** active
- **Recorded:** 2026-11-08
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-08 on the user's direction.

- The nested Wayland compositor for the M9 test profiles (`nested-wayland`, Tasks
  05, 45 and 48) is cosmic-comp, the compositor the development host already
  runs. Its nested (windowed) operation is not yet verified here: `cosmic-comp
  --help` lists no nested option, and the binary includes smithay's winit backend.
  The first run that uses it must be on a spare VT or session, never on the
  user's ordinary desktop (plan Task 05, item 2).
- The bcrypt primitives (Tasks 36–38) use the RustCrypto family, as selected in
  `docs/dependencies.md` §2. Its crates join `Cargo.lock` in Tasks 36–38, as §2
  already says.
- Tasks 11 and 12 keep their text: io_uring is reached through Task 10 and needs
  no separate naming.
