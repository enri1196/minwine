# D1620. Wine Mono 11.3.0 is pinned, staged and shipped for .NET Framework programs

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** D1621
- **Superseded by:** —

**Decision.** minwine ships Wine Mono 11.3.0, the .NET Framework runtime and
class libraries of the Wine project, unmodified but for the files left out
below. It is pinned in `xtask/deps.toml` and staged by `cargo xtask mono-stage`
into `target/guest/mono`; the compatibility tool and the package have it as
`guest/mono`. .NET Framework programs are now in scope. The user decided on
2026-12-29 to add and package Wine Mono, as an exception to the rule against
Wine DLLs in D1 and D89, for this one component. That rule stands for
everything else.

Nothing uses it yet. Wine Mono's usual host is Wine's `mscoree.dll`, which stays
excluded, so minwine writes its own; until then .NET programs do not run.
Programs that do not use .NET must not see Wine Mono's DLLs: they are in a
folder of their own, never in `System32` or `SysWOW64`.

## What Wine code is in it

- Wine's debug-output helper, LGPL 2.1 or later (`wine/debug.c`, `debug.h` and
  `heap.h` in the monoDX, wpf and FNA repositories), is compiled into the x86
  and x86_64 `monodx.dll`, `FNAMF.dll`, `PresentationNative_cor3.dll` and
  `wpfgfx_cor3.dll`. Wine Mono's own COPYING does not mention it. wpf's `wine/`
  folder has more of Wine's headers; which are compiled in was not traced.
- `support/dotnetfakedlls.inf` is under the LGPL too.
- 24 native DLLs carry Wine's "builtin DLL" mark in their header. The mark is
  set by a build tool and is not code.

These files ship unmodified and can be replaced. `SOURCE.txt` beside the licences
names the exact source.

## What is left out

Everything shipped is permissive, under the Microsoft Public License, or
unmodified LGPL. These 17 files are not. That is the project's existing rule
applied; the user did not rule on the files one by one.

| Files | Reason |
|---|---|
| `ICSharpCode.SharpZipLib.dll` in nine `lib/mono/*-api` folders | GPL with an exception; reference assemblies |
| `lib/mono/4.5/sqlsharp.exe` | GPL, by its sources |
| `lib/mono/4.5/` `disco.exe`, `genxs.exe`, `soapsuds.exe`, `wsdl.exe`, `xsd.exe` | GPL, by their manual pages |
| `lib/mono/4.5/ilasm.exe` | no licence found |
| `etc/mono/browscap.ini` | no licence; System.Web uses its defaults without it |

The programs are developers' tools that no other file of the archive names.
Some other tools of Mono's `mcs/tools` have no notice in their sources. They
ship on the statement in Mono's own LICENSE of 2015 that the folder is MIT
unless the GPL is named; that text is among the licences.

## The pin

- The archive has a SHA-256 as the others do. One more, `tree_sha256`, pins the
  2,929 staged files together: the hash of the list of their hashes and paths.
  Staging, `compat-tool install` and `package-check` refuse a tree with a
  missing, changed or extra file.
- The archive's symbolic links become copies of the files they name. A link out
  of the tree is refused. The staged tree is 288,995,473 bytes.
- The archive has no licence texts. They are in `docs/third-party/wine-mono/`,
  byte for byte from the commits that `SOURCE.txt` there names, and ship with it.

## Amends

- D1 and D89: the exception above.
- D1088: the package, `compat-tool install` and `package-check` have a fifth
  component.
- D1155: .NET is no longer a non-goal. D859 and D880 name the old non-goal as a
  reason; what they decide stands.
- D444 is not amended: Wine Mono is a pinned open-source PE project of its second
  tier.
- Plan §1 and "Later".
