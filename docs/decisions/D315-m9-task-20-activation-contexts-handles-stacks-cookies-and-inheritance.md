# D315. M9 Task 20: activation contexts: handles, stacks, cookies and inheritance

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** D685, D687, D1153, D1446, D1428
- **Superseded by:** —

**Decision.** Activation contexts live in ntdll as reference-counted
objects on the process heap, each a view over a compiled context (D313).
A handle is the object's address, as on Windows. NULL means the process
default context (the one `PEB.ActivationContextData` names), and the
system default context (D316) answers lookups the active context does not.
Each thread has an activation stack named by
`TEB.ActivationContextStackPointer`, made when the thread starts. The
`Rtl*` functions hold the logic; the Win32 functions are kernelbase's over
them, with kernel32 forwarding. Every behaviour below was measured in
native runs r1 to r3 (`docs/m9-evidence/task20-actctx-probe-r{1,2,3}-windows/`).

**Creation.** `CreateActCtxW` parses a manifest file (`lpSource`) or a
module's `RT_MANIFEST` resource (`ACTCTX_FLAG_RESOURCE_NAME_VALID`, with
`lpSource` or `ACTCTX_FLAG_HMODULE_VALID`): `cbSize` 0, a NULL source or
unknown flags are 87, a missing file 3, a malformed manifest 14001, a
missing resource 1814, an image without the resource flag 1813,
`HMODULE_VALID` without a source 126; any other `cbSize` is accepted.
`ACTCTX_FLAG_SET_PROCESS_DEFAULT` after start returns NULL with error 0.
`CreateActCtxA` converts and calls the W function.

**Queries.** `QueryActCtxW` and `RtlQueryInformationActivationContext`
answer the basic, detailed, assembly-detailed, run-level and compatibility
classes; NULL or `QUERY_ACTCTX_FLAG_USE_ACTIVE_ACTCTX` with nothing active
is the process default, which without a manifest answers the detailed
class with zero assemblies. A short buffer is 122 with the size needed
(`STATUS_BUFFER_TOO_SMALL`), an unknown class or flag 87 (0xC00000F1 from
the Rtl function). `QueryActCtxSettingsW` returns a setting's text, 14007
when absent. `GetCurrentActCtx` gives NULL while nothing is activated,
even in a process with a manifest; with a NULL pointer it is 87.

**Activation.** `ActivateActCtx` pushes a frame and returns a cookie: the
high half identifies the stack, the low half counts from 1 per stack.
Activating NULL pushes a frame that hides every context (lookups go to the
system default); `INVALID_HANDLE_VALUE` and a NULL cookie pointer are 87.
`DeactivateActCtx` pops the top frame when the cookie is the top's;
an earlier frame's cookie raises `STATUS_SXS_EARLY_DEACTIVATION`
(0xC015000F) and pops nothing, with or without
`DEACTIVATE_ACTCTX_FLAG_FORCE_EARLY_DEACTIVATION`; a cookie that is no
longer on the stack, or 0, does nothing and succeeds; a cookie that was
never issued raises `STATUS_INVALID_PARAMETER`; unknown flags are 87. The
Rtl functions behave the same, with statuses.

**Lifetime.** `AddRefActCtx`/`ReleaseActCtx` count references, and NULL
or `INVALID_HANDLE_VALUE` are ignored. An activation frame holds no
reference: on Windows, releasing the last reference of an active context
frees it (run r1 faulted on the next query), so minwine frees it too and a
later use is the program's error. `ZombifyActCtx` marks a context; a
zombie still queries, activates and resolves, as on Windows; NULL or
`INVALID_HANDLE_VALUE` is 87.

**Lookups.** `FindActCtxSectionString[AW]` and `FindActCtxSectionGuid`
search the active frame's context, then the process default, then the
system default; a frame of NULL skips to the system default. Keys fold
case and must match whole (no default extension). A `cbSize` below 0x40
is 87, as are unknown flags and a NULL data pointer; an unknown section is
14000, a GUID lookup in a string section 14002, a missing key 14007
(`STATUS_SXS_KEY_NOT_FOUND`). With
`FIND_ACTCTX_SECTION_KEY_RETURN_HACTCTX` the handle of the context that
answered is returned with a reference, NULL for the defaults.

**Inheritance.** A new thread starts with its creator's active context as
its first frame. A thread-pool callback runs with the context that was
active when its work object was created, or when `TrySubmitThreadpoolCallback`
was called. A user APC queued by `QueueUserAPC` runs with the context that
was active when it was queued. These are where guest callbacks observe a
context in this task; window procedures (Task 23 onward) and `DllMain`
for a DLL with its own manifest are not covered: a DLL's ID 2 manifest is
not read, and its `DllMain` runs with the loading thread's context. That
limitation keeps the rows `partial`.

**Scope ledger.** The `actctx` rule in `docs/m9-scope-rules.tsv` names
Windows' real contracts, `api-ms-win-core-sidebyside-l1-1-0` and
`api-ms-win-core-sidebyside-ansi-l1-1-0`, instead of the nonexistent
`api-ms-win-core-sxs-*`, and adds `QueryActCtxSettingsW`, which user32's
DPI work (Task 25) reads.

**Rules out:** handles that are table indices; an activation frame that
keeps a context alive; silently accepting an out-of-order deactivation;
pretending a DLL's own manifest applies.
