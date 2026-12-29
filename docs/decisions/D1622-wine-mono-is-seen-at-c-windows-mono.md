# D1622. Programs see the shipped Wine Mono at C:\Windows\mono, read-only

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The `mono` folder beside the DLL set (`target/guest/mono`,
`guest/mono` in a package) is shown to programs as `C:\Windows\mono`, as a
read-only layer of the prefix's `C:\Windows`, like the DLL set that stands in for
System32 (D1084). Nothing is copied into a prefix, so a new or an old prefix runs
.NET Framework programs with no step before, and an update of minwine updates
the runtime in all of them.

It is a path of its own because programs that do not use .NET must not find
Mono's DLLs (D1620): it is on no search path, and only `mscoree.dll` names it. On
Windows the runtime is below `C:\Windows\Microsoft.NET\Framework`; a program
that looks for files there finds none.

A prefix's own `C:\Windows\mono` is not used while minwine has one. Opening a
file of the layer to write it is refused as for the DLL set.
