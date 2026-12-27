# D1346. M11: comdlg32 holds an event sink while it calls it

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** For each event, a COM file dialog finds each event sink when its turn comes, takes a reference to it, calls it and releases it. A sink that was removed with `Unadvise` in the meantime is not called. The user asked on 2026-12-26 for faults of this kind to be fixed.

**What was wrong.** The dialog copied the addresses of all its sinks and then called them one after another, without a reference. A program's method may call `Unadvise`, which releases the sink. If the dialog's reference was the last one, a sink that removed itself was freed while its method ran, and one that another sink removed was called after it was freed.

**What a program can see.** Each call of a sink is between an `AddRef` and a `Release`, on both of its interfaces. After `Unadvise` has answered, the sink hears nothing more, not even of the event that is under way. That last part is inferred: Learn says only that `Unadvise` removes the handler.

**In the types.** `Sink` owns its two references and releases them when it drops, so a sink that is called is one with references of its own. Before, the addresses alone were copied out of it, which the types allow.

**Checks.** Cases `m11_dialog_events` and `m11_wow64_dialog_events`: three sinks whose last reference is the dialog's, of which the first removes itself and the second during `OnFolderChange`. Before the change the second was called after its last `Release`.
