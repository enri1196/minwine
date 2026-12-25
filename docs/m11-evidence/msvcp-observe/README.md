# What msvcp140.dll answers (D1177)

Output of `tests/guest-progs/m11_msvcp_observe.c` (x64) and
`tests/guest-progs/m11_wow64_msvcp_observe.c` (x86), unedited, all run **under
minwine**, not on Windows, on 2026-12-24.

| file | the `msvcp140.dll` |
|---|---|
| `microsoft-x64-under-minwine.txt` | Microsoft's, with its `vcruntime140.dll`, beside the program |
| `microsoft-x86-under-minwine.txt` | the same, 32-bit |
| `minwine-x64.txt`, `minwine-x86.txt` | minwine's, after D1177 |

Microsoft's files come from the Visual C++ redistributables 14.52.37025 that
Steam keeps. SHA-256 of `msvcp140.dll`:

- x64: `dc1a23807996fa7876a73df67568e1d447e11c100bdcd55bd93c16102b342264`
- x86: `17f76149f3bc29ec58504984e6dad10c364403877872dc070387d08ae8a5ef40`

The `mbr.*` lines depend on minwine's `kernel32` and C runtime, which
Microsoft's DLL calls there; only a Windows run can settle them.
