# D1133. M11 WoW64 slice 4: the installer DLL set before the CRT, and its 32-bit layouts

- **Status:** active
- **Recorded:** 2026-12-17
- **Milestone:** M11
- **Amended by:** D1134, D1171
- **Superseded by:** —

The 32-bit DLL set grows next with what real 32-bit installers import, not
with the CRT. Slice 4 ports advapi32, user32, gdi32, shell32, ole32,
oleaut32, combase, comctl32 and comdlg32 to i686. The CRT (ucrtbase, msvcrt,
vcruntime140) moves after slice 5 (Burn's set). The rules below apply to that
port. This entry was taken autonomously while the user was away, and is
flagged for review in PR #28.

## Why this order

The import tables of the installers named as the goal were measured with
the files fetched into a scratch folder, never committed (D874):

- the Notepad++ 8.9.9 NSIS stub and its plugins;
- WinMerge 2.16.44's Inno Setup stub;
- vc_redist.x86/x64's Burn engine and its bootstrapper application DLL.

None of them imports a CRT DLL. NSIS needs KERNEL32, ADVAPI32, SHELL32,
USER32, ole32, GDI32 and COMCTL32, and its plugins add comdlg32. Inno needs
kernel32, advapi32, user32, oleaut32 and comctl32. Burn adds WINTRUST,
RPCRT4, WININET, msi, SHLWAPI, VERSION, CRYPT32 and Cabinet; its BA adds
gdiplus, MSIMG32 and COMDLG32. The CRT's cdecl exports also cannot be
checked by the `_Name@N` rule that `check-guest-binaries` applies to
stdcall exports, so the CRT needs its own check. That is more work than an
installer needs first.

## Rules of the port

1. **Signatures come from the SDK.** Exports, internal `extern "system"`
   callbacks (window, dialog, enum, hook and thread procedures) and COM
   vtable methods take `Ptr`/`SPtr` (D1127) wherever the SDK declaration has
   a pointer-sized type. The classes were taken from a clang AST of the
   mingw headers, not guessed. `LARGE_INTEGER`/`ULARGE_INTEGER` by-value
   arguments (IStream's Seek, SetSize, CopyTo, LockRegion and UnlockRegion)
   stay `u64`.
2. **Pointer-sized return values may stay `u64` in Rust.** A 32-bit
   caller reads EAX, the low half. This holds for `LRESULT`, `HANDLE` and
   pointer returns. Our own code that calls a *foreign* procedure through a
   pointer must still declare the return value pointer-sized.
3. **Structures get x86 layouts from clang.** Pad fields that exist only in
   x64 become `[u8; crate::pick(n, 0)]`. Constructors fill them with
   `Default::default()`. `commdlg.h`'s structures are packed to 1 byte in
   x86 (`pshpack1.h`), which affects `PRINTDLGW`.
4. **PROPVARIANT and VARIANT have their own x86 definitions** (16 bytes
   each). Their union overlaps pointer arms of different widths, which no
   single `#[repr(C)]` form with `pick` describes. VARIANT's `pRecInfo` is
   the high dword of `value` in x86. oleaut32 reads the pointer arms through
   a `Ptr`-sized view (`ptr_value`, `record_info`).
5. **The D3DKMT thunks stay 64-bit only.** gdi32's `d3dkmt` module,
   gpu-driver's `kmt` and gdi32's `gpu-driver`/`display-class` dependencies
   are compiled for x86-64 only. They exist for 64-bit DXVK and
   vkd3d-proton, and the mingw headers have no `d3dkmthk.h` to derive x86
   layouts from.
6. **`Pod` for i686** lists every structure of the 64-bit list that is
   public on i686. Structures that are not ported yet stay private there,
   so using one fails to compile.
7. **`MinwineWindow` needs a host-side conversion before user32 runs in a
   32-bit process.** The host writes x64 layouts of `MSG`, `CREATESTRUCTW`,
   `PAINTSTRUCT`, `WINDOWPOS`, `NCCALCSIZE_PARAMS`, handle arrays and GDI
   object descriptions into guest pointers. Following D1132's pattern, the
   WoW64 thunk will treat the call as `Special` and convert each of these
   per operation. `RECT`, `POINT`, `MINMAXINFO`, `WINDOWPLACEMENT`,
   `MONITORINFO`, `DEVMODEW` and `BITMAPINFO` have the same layout in both
   widths and need no conversion.

## State at this entry

The nine DLLs type-check and pass clippy for `i686-pc-windows-gnu`. They
are not yet in xtask's `WOW64_DLLS` list, so they are neither built into
`syswow64` nor `@N`-checked. Still open:

- that list and its check;
- x86 versions of user32's guarded-call assembly;
- rule 7's thunk;
- the installer runs.

The x64 builds are unchanged in layout: every structure keeps its x64
offset assertions.

## Rules out

- Porting the CRT before the installer set.
- Guessing pointer classes by hand where the SDK declares them.
- A shared PROPVARIANT/VARIANT definition with `pick`.
- 32-bit D3DKMT.
