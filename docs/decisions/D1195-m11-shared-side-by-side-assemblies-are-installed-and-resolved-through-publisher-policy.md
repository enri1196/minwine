# D1195. M11: shared side-by-side assemblies are installed and resolved through their publisher policy (amends D316, D925)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1198, D1625, D1637
- **Superseded by:** —

**Decision.** The side-by-side store holds shared Win32 assemblies that
packages install, not only minwine's own Common-Controls (D316). Windows
Installer packages write them there, and an activation context finds them
there, through the publisher policy installed with them.

**Context.** Programs built with Visual C++ 2005 and 2008 name their C runtime
(`Microsoft.VC80.CRT`, `Microsoft.VC90.CRT`) in their manifest and have no
other way to find it. The redistributables that games ship are Windows
Installer packages whose `MsiAssembly` rows make each DLL set a shared
assembly. D316 had no installed assemblies, and D925 failed an install at
`MsiPublishAssemblies`.

**The store.** An assembly is an entry
`<arch>_<name>_<token>_<a.b.c.d>_none_<16 hex digits>`, in lower case, as in
Windows since Vista.
- Its manifest is `C:\Windows\WinSxS\Manifests\<entry>.manifest`, its catalog
  `C:\Windows\WinSxS\Catalogs\<entry>.cat`, and its other files are in
  `C:\Windows\WinSxS\<entry>\`.
- The last field is Windows' hash of the identity. Microsoft does not document
  it, so the entries minwine writes hold a value of its own (FNV-1a of the rest
  of the name). It reads an entry with any value there.

**The lookup.** After the built-in store and before private assemblies, a
request for `name, token, a.b.c.d` takes these steps:
1. The newest entry `policy.<a>.<b>.<name>` of the process's architecture is
   read. The first `bindingRedirect` for the assembly whose `oldVersion` range
   holds the requested version gives a new version.
2. The entry with exactly that version is the assembly. Without one the
   request goes on to private assemblies and then fails with 14001, as before.

The host does this for the program's manifest and kernelbase for
`CreateActCtx`, both with `manifest::installed`.

**Windows Installer.** A component with an `MsiAssembly` row of type Win32 and
no `File_Application` goes into the store; its `Directory_` is not used.
- `[#file]`, `[!file]` and the registered key path give the place in the store.
  Windows registers an assembly's key path as its strong name instead; that,
  and the `Win32Assemblies` value, are not written.
- `MsiPublishAssemblies` still fails the install when a component to install is
  a .NET assembly or one private to an application.
- A component that another registered product also has keeps its files and
  registry values when one product goes, as Microsoft documents for shared
  components. This applies to every component, not only to assemblies.

**What is known and what is inferred.** The shape of the names, the policy
elements and the rule that a policy redirects are Microsoft's documentation and
the redistributables' own files. No native run of minwine's has listed WinSxS
after such an install. That the newest policy wins, and that a request without
a policy needs the exact version, are inferred from that documentation.

**Rules out.** Copying `msvcr80.dll` or `msvcr90.dll` into System32 or beside a
program. Not done: application configuration files, assemblies with a language,
and contexts from a DLL's own manifest.
