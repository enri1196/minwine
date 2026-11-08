# D90. NT-layer naming and the mechanical M8a checkpoint (M8a)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8a
- **Amended by:** —
- **Superseded by:** —

The user approved the implementation plan's recommended names: directory
`crates/nt-layer`, Cargo package `nt-layer`, Rust import `nt_layer`, and main
state type `NtLayer`. `gateway` remains the internal decode/dispatch/copy-out
adapter. Its state-access helper is `with_nt_layer`; runtime construction is
`runtime::nt_layer`.

This first checkpoint is a rename, not the completed single-process pivot.
The ring, bootstrap, thread slots, memory adapter, namespace and CLI options
remain until their replacement checkpoints pass. `Class::Broker` remains an
internal routing label; syscall names, numbers, argument layouts and guest
behavior do not change. Existing D entries and completed M0–M7 descriptions
remain historical records.

`check-nt-layer-deps` replaces `check-broker-deps`. It retains the prohibition
on production dependencies on `loader`, `pe` and `goblin` as a layering rule:
NT object/file semantics do not need the PE parser or loader's API-set table.
It is not an isolation or security boundary. Tests must exercise both direct
and transitive forbidden dependencies so a renamed/missing root manifest
cannot silently disable the check.

The legacy `Policy` hook currently has `AllowAll` as its production
implementation and a normalized-path denial test. It is retained unchanged
in the mechanical checkpoint; removal of containment-only policy belongs in
the namespace checkpoint. Handle access masks, sharing checks and NT argument
validation remain required Windows semantics, independently of that hook.
