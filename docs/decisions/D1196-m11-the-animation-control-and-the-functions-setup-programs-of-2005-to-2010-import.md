# D1196. M11: the animation control and the functions setup programs of 2005 to 2010 import (adds to D372, D738, D1150)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1304, D1323, D1329
- **Superseded by:** —

**Decision.** comctl32 has the `SysAnimate32` control, and msvcrt, user32,
kernelbase, oleaut32, secur32 and msi do what the redistributable installers that games
of 2005 to 2010 ship need from them, in both widths.

**Context.** The IExpress packages of Visual C++ 2005 and 2008 create their
progress dialog with an animation control. Without the class the dialog fails,
and the package says that it is damaged. The setup programs, Direct3D's D3DX
DLLs and the games' own DLLs of that time import msvcrt by name and call its
math, conversion and `printf` functions.

**The animation control.**
- It plays a clip of one silent stream of 8-bit frames, uncompressed or RLE8,
  from a resource of type `AVI` or a file, as Microsoft documents. Any other
  clip is refused, and the refusal is logged. The decoder is
  `controls::animate`, which has the tests.
- Frames change on a window timer. Windows uses a thread without `ACS_TIMER`;
  a program sees the difference only as drawing while it handles no messages.
- A frame before the one on show is drawn from the first one again, because an
  RLE8 frame holds only what changed.

**msvcrt.**
- What has no state is forwarded to ucrtbase, as in D1150. `_errno`'s value
  and the locale are msvcrt's own, so `sin`, `cos`, `atan`, `atan2`, `exp`,
  `log`, `pow`, `fmod`, `sqrt`, `strtod`, `_vsnwprintf`, `wcstombs`, `wctomb`
  and `_mbstrlen` are msvcrt's code over `crates/crt`.
- That `exp` of infinity is a domain error, as in ucrtbase, is inferred for
  msvcrt.
- `strtol`, `strtoul`, `_strtoi64` and `_strtoui64` took 64-bit parameters in
  the x86 DLL and read the wrong stack slots. They take pointers now.

**The others.**
- `QueryDosDevice` knows the drives minwine has, `C:` and `Z:`, and no other
  device name. The error for an unknown name is inferred.
- `GetComputerObjectName` answers that the computer is in no domain.
- `VarBstrCmp` compares by code units for LCID 0 (inferred).
- `RemoveExistingProducts` looks at product codes only. The Visual C++ 2005
  package sets its `ActionProperty` to `0` in its `Property` table, and it
  installs on Windows; that the action skips such text is inferred. Removing
  another product stays unimplemented and fails visibly (D925).

**Ruled out.** Codecs other than RLE8 in the animation control, which
Microsoft's does not have either.
