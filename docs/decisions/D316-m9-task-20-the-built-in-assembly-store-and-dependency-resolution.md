# D316. M9 Task 20: the built-in assembly store and dependency resolution

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** D605, D1153, D1195
- **Superseded by:** —

**Decision.** The prefix holds a minimal assembly store,
`C:\Windows\WinSxS\Manifests\`, written when the prefix is created (and
when a file is missing), with minwine's own manifests for the side-by-side
assemblies Windows 10 ships in the box that programs name: Microsoft.Windows.Common-Controls
6.0 (version 6.0.19041.1) and 5.82 (5.82.19041.1), amd64, public key
token `6595b64144ccf1df`. Their `file` element names `comctl32.dll` and
resolves to `C:\Windows\System32\comctl32.dll`, which stays fail-closed
until the task that provides comctl32 (D54); the 6.0 manifest also lists
the common controls' window classes, whose versioned names are
`6.0.19041.1!<class>` (the `<version>!<class>` form run r1 showed). The
user chose a built-in store for the in-box identities on 2026-11-15, over
resolving nothing and over refusing every dependency.

**The system default context** is compiled from the 5.82 manifest: without
any manifest, `comctl32.dll` is redirected to Common-Controls 5.82 and
`Button` is not versioned, as run r1 showed for Windows' system default.

**Resolution.** A `dependentAssembly` identity resolves when name, public
key token and `processorArchitecture` (`amd64` or `*`) match and
`language` is `*`, neutral or absent: first in the store, where a request
for version `a.b.c.d` takes the store's entry with the same `a.b` (Windows'
publisher policy turns 6.0.0.0 into the installed 6.0 build, run r2:
6.0.26100.33648), then as a private assembly in the application
directory: `<appdir>\<name>.manifest`, then `<appdir>\<name>\<name>.manifest`
(Microsoft's documented probing order for manifest files), with an exact
version. Dependencies resolve recursively, each assembly once, up to 64
assemblies per context. An identity that resolves nowhere fails the
context with 14001, as Windows does (run r1: a missing dependency fails
`CreateProcess`). Probing for a DLL with an embedded assembly manifest,
culture subdirectories, publisher policy files, and `.config` files are
not implemented: such an assembly is not found, visibly, and the rows stay
`partial`.

**Rules out:** treating a manifest's presence as full side-by-side
support; resolving an identity to a DLL minwine does not have without
saying so (the store's comctl32 is fail-closed and logged as such); any
network or download.
