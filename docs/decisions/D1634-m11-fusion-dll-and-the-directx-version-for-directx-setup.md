# D1634. fusion.dll keeps the global assembly cache of .NET 1.0 to 3.5, and the registry has DirectX's version

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine has its own `fusion.dll`, over `crates/assembly`, so that
setup programs can put .NET assemblies into the global assembly cache. Microsoft's
DirectX setup puts 18 of them there. It loads the DLL through `mscoree.dll`'s
`LoadLibraryShim` (D1626).

- **Exports:** `CreateAssemblyCache`, `CreateAssemblyEnum`,
  `CreateAssemblyNameObject` and `GetCachePath`, with `IAssemblyCache`,
  `IAssemblyEnum` and `IAssemblyName`.
- **On disk** an assembly is where Windows has it:
  `C:\Windows\assembly\<GAC folder>\<name>\<version>_<culture>_<key token>\`. Wine
  Mono gets it from there: the preload hook of `mscoree.dll` looks for an assembly
  with a key in the cache first, as Learn has it ("How the Runtime Locates
  Assemblies").
- **DirectX's version.** `SOFTWARE\Microsoft\DirectX` has `Version` =
  `4.09.00.0904` in both views, for new and existing prefixes (seed level 24). It is
  the text that Microsoft's setup compares before it installs only the optional
  components. That Windows 11 still has it is **inferred**.

**Limits** (`docs/status.md`), each with a line in the log:
- the signature of a strong name is not checked (`fusion-signature`): the name's key
  token is, by its place;
- who installed an assembly is not kept, so nobody's uninstallation waits for
  another's (`fusion-references`);
- an assembly of more than one file is refused (`fusion-files`);
- the cache of .NET Framework 4 is not there: an assembly built for 4.0 is refused,
  as the 2.0 cache of Windows refuses it.

**Ruled out:** minwine's own list of assemblies in place of what the setup brings.
