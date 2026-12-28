# D905. M11: Clair Obscur's user32, gdi32, dwmapi and imm32 gaps

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1092, D1201, D1208, D1314, D1317, D1404, D1506
- **Superseded by:** —

**Decision.** Clair Obscur: Expedition 33 (Unreal Engine, a target
program) imports 19 functions of user32, gdi32, dwmapi and imm32 that
minwine did not export (`target/clair-work/gap/win32.txt`). Each is now
exported with the contract Microsoft Learn documents, or fails the way
Learn documents a failure; where Learn is silent the answer is minwine's
inference, named below, and the guest program prints it as an "observe"
line for a native run to settle. No native run was made for this entry.
Nothing here is Wine code (D1).

## Implemented

- **`GetProcessWindowStation`, `GetUserObjectInformationW`** (user32,
  `station.rs`). minwine has one interactive window station, `WinSta0`,
  visible: `UOI_FLAGS` is a `USEROBJECTFLAGS` with `WSF_VISIBLE` and
  `fInherit` FALSE, `UOI_NAME` "WinSta0", `UOI_TYPE` "WindowStation".
  Learn's size rule holds: a buffer shorter than the data is FALSE with
  `ERROR_INSUFFICIENT_BUFFER` and the size in `lpnLengthNeeded`. This is
  what the MSVC CRT's interactive-station check (D775) and Unreal read.
  The handle is the same at every call; it is an unnamed event's handle,
  made once, so that its value is one of this process's handles that
  nothing else can get (`limit user32-winsta`: NtQueryObject calls it an
  event; there are no desktops, `OpenWindowStation` or
  `SetProcessWindowStation`). Inferred: any other handle is
  `ERROR_INVALID_HANDLE`; `UOI_USER_SID` (the logon SID, not modelled) is
  `ERROR_NOT_SUPPORTED`; the desktop-only and unknown indexes are
  `ERROR_INVALID_PARAMETER`.
- **`RegisterTouchWindow`** succeeds for a window of this process. The
  registration only selects WM_TOUCH over gesture messages; minwine has no
  touch digitizer and sends neither, so nothing else changes. Inferred: a
  flag other than `TWF_FINETOUCH` and `TWF_WANTPALM` is
  `ERROR_INVALID_PARAMETER`; another process's window
  `ERROR_ACCESS_DENIED`; a bad window keeps GetWindowThreadProcessId's
  `ERROR_INVALID_WINDOW_HANDLE`.
- **`GetTouchInputInfo`, `CloseTouchInputHandle`** fail with
  `ERROR_INVALID_HANDLE` (Learn's error for a bad handle): their handle
  comes from a WM_TOUCH, and minwine sends none.
- **`SetWindowDisplayAffinity`, `GetWindowDisplayAffinity`.** The value
  (Learn's `WDA_NONE`, `WDA_MONITOR`, `WDA_EXCLUDEFROMCAPTURE`) is kept per
  window and read back; up to 64 windows hold a value other than
  `WDA_NONE` at once (`ERROR_NOT_ENOUGH_MEMORY` past that, a destroyed
  window's slot reused). minwine has no capture path another program could
  be kept from, so the value acts on nothing (`limit user32-affinity`).
  Inferred: another value or a child window is `ERROR_INVALID_PARAMETER`,
  another process's window `ERROR_ACCESS_DENIED`, a NULL output pointer
  `ERROR_INVALID_PARAMETER`.
- **`LoadCursorFromFileW`** (user32, `cursor.rs`) reads a `.cur` file and
  makes its directory entry closest to the default cursor size as
  CreateIconFromResourceEx makes an RT_CURSOR image (the hot spot from the
  directory entry), at the default size (inferred: as LoadImage with
  `LR_LOADFROMFILE | LR_DEFAULTSIZE`). A `.ani` (RIFF `ACON`) gives its
  first frame, without the animation (`limit user32-ani`). A file that
  cannot be opened keeps CreateFileW's error; a file of neither format is
  NULL with `ERROR_INVALID_DATA` (inferred). LoadImageW's
  `LR_LOADFROMFILE` is unchanged (still `ERROR_NOT_SUPPORTED`).
- **`DrawStateW`** (user32, `drawstate.rs`): the normal state of all five
  image types (text, prefix text, an icon through DrawIconEx, a bitmap
  through a memory DC and BitBlt, a program's procedure called with its
  `lData`, `wData`, `cx`, `cy`), and text in the disabled state (the 3D
  highlight colour one pixel right and down, then the 3D shadow colour;
  inferred from Windows' embossed look) and the mono state (the solid
  brush's colour). `cx` and `cy` 0 take the image's own size (Learn).
  DSS_HIDEPREFIX, DSS_PREFIXONLY and DSS_RIGHT map to DrawText's flags.
  Inferred: the procedure draws with the DC's viewport origin moved to
  `x`, `y`. The dithered state (DSS_UNION) and the disabled and mono
  states of an icon, a bitmap or a procedure need the image as a mask:
  they fail with `ERROR_NOT_SUPPORTED`, drawing nothing (`limit
  user32-drawstate`).
- **`PtInRegion`** (gdi32, `dc.rs`): the region's intersection with the
  point's one-pixel rectangle (RGN_AND through CombineRgn), so the right
  and bottom edges are outside as Learn's region rules have them. A handle
  that is no region is FALSE. The last error is left as it was (inferred).
- **`DwmIsCompositionEnabled`**: TRUE, S_OK (Learn: always on since
  Windows 8). A NULL pointer is E_INVALIDARG (inferred).
- **`DwmGetCompositionTimingInfo`**: a window handle is E_INVALIDARG
  (Learn, since Windows 8.1). With NULL, minwine fills `rateRefresh` and
  `rateCompose` (the primary display mode's rate over 1, 60 Hz without a
  display), `qpcRefreshPeriod` (QPC frequency / rate), `qpcVBlank` (the
  last vertical blank), `cRefresh` and `qpcCompose` (the next blank);
  every frame and present counter is 0. Inferred: minwine's vertical
  blanks are whole periods counted from QPC 0, not tied to the host's
  presentation; a NULL pointer and a `cbSize` other than 292 are
  E_INVALIDARG (Windows may answer `MILERR_MISMATCHED_SIZE` for the size;
  a native run should check).
- **`DwmFlush`**: S_OK after waiting for the next vertical blank of that
  model, at most one refresh period (inferred: Windows' wait when nothing
  is outstanding is not observed).
- **`ImmGetDescriptionW`, `ImmGetIMEFileNameW`**: 0 with the last error
  left alone, as ImmGetIMEFileNameA answers (D410, r2 `imm-imefilename`):
  minwine's layouts have no IME engine and no IME file. The W answers are
  inferred from the A one.

## Failing the documented way

- **`ChoosePixelFormat`, `SetPixelFormat`, `SwapBuffers`** (gdi32,
  `pixel_format.rs`) do what D546 says gdi32 does: load `opengl32.dll` and
  call its `wglChoosePixelFormat`, `wglSetPixelFormat` and
  `wglSwapBuffers`. minwine writes no WGL of its own (D546). Mesa's PE
  build is not installed yet, so System32's `opengl32.dll` is the absent
  DLL (D735) and the lookup fails: 0 or FALSE with
  `ERROR_PROC_NOT_FOUND` (127, the loader's status mapped; inferred, since
  Windows with an OpenGL driver answers from the driver). Once Mesa's DLL
  is installed the same code reaches its WGL. No argument is checked
  before the lookup, as Windows' gdi32 leaves them to WGL.
- **`SendInput`** checks `cbSize` (another value than `sizeof(INPUT)` is
  0 with `ERROR_INVALID_PARAMETER`, inferred) and then fails closed: 0
  inserted with `ERROR_NOT_SUPPORTED`, logged once. Synthetic input stays
  outside minwine (D405, D428); it is recorded as `stub`.

## Tests

`tests/guest-progs/m11_clair_user32.c`, case `m11_clair_user32` (`oracle =
no`, `no-display`: without a display the window checks use a message-only
window, D543). The documented contracts are checks; the inferred answers
are "observe" lines.
