# D437. M9 Task 46: uxtheme with visual styles off and dwmapi with composition on (amends D224, D376)

- **Status:** active
- **Recorded:** 2026-11-25
- **Milestone:** M9
- **Amended by:** D438, D599, D606, D1139, D1506
- **Superseded by:** —

minwine now has a `uxtheme.dll` and a `dwmapi.dll` guest DLL that export
the static imports of Notepad++ 8.9.9 and SumatraPDF 3.6.1 from them (16
and 3 functions), each of which ended the process through its logging
thunk, and both editors reach them while painting. uxtheme behaves as
Windows with visual styles off (the classic theme, a state programs must
handle); dwmapi behaves as Windows 10 and later, where desktop composition
is always on, with every attribute's effect absent because the compositor
draws minwine's window frames. `api/scope.txt` tracks both DLLs (`tier
... later`), their imported functions are Task 46's ledger rows (family
`target-blockers`), and every other export of the two stays outside M9.

**Context.** D224 (Task 01) left uxtheme and dwmapi untracked, "not M9
obligations until a later decision adds a tier line". This is that
decision, on the user's rule for this work (2026-11-25): functions that
belong to a pending plan task stay with it; functions that finished work
left out are implemented now. No pending task owns these DLLs, so their
rows go under Task 46 as D435's did. `x86_64-w64-mingw32-objdump -p` on
the extracted targets (`target/m9/task-22/targets/`, nothing run; the
Notepad++ plugins and updater import neither DLL):

| DLL | function | imported by |
|---|---|---|
| uxtheme | OpenThemeData, CloseThemeData, SetWindowTheme, DrawThemeBackground, DrawThemeParentBackground, DrawThemeTextEx, GetThemeBackgroundContentRect, GetThemeFont, GetThemePartSize, GetThemeTransitionDuration, BeginBufferedAnimation, EndBufferedAnimation, BufferedPaintRenderAnimation, BufferedPaintStopAllAnimations | Notepad++, SumatraPDF |
| uxtheme | EnableThemeDialogTexture, GetThemeColor | Notepad++ |
| dwmapi | DwmSetWindowAttribute | Notepad++, SumatraPDF |
| dwmapi | DwmExtendFrameIntoClientArea | SumatraPDF |
| dwmapi | DwmGetColorizationColor | Notepad++ |

Neither imports IsThemeActive, IsAppThemed or BufferedPaintInit. Notepad++
reaches its dark-mode ordinals of uxtheme (132 and up) through
GetProcAddress, which answers NULL: the DLL exports names only, and lld
numbers them 1 to 16.

**Scope.** `api/scope.txt` gains `tier uxtheme.dll later` and `tier
dwmapi.dll later` (as comctl32's line came with Task 26), and both join
the catch-all `plan ... * later` line, so the targets stay `later` as
D435's rows did. `docs/m9-scope-rules.tsv` gains `t46-uxtheme` and
`t46-dwmapi` (owner T46, family `target-blockers`, with the DLLs' API set
contracts) before the CRT rules; `docs/m9-api-scope.tsv` is regenerated
with `docs/m9-ledger.awk`. The DLLs' other exports (81 and 41 reference
rows) are post-M9 by the catch-all rule.

**The oracle.** Wine 11.22's fresh prefix (the one `cargo xtask oracle`
makes) has Wine's Light theme active: OpenThemeData answers handles there.
So the goldens (`ux_theme`) hold only what does not depend on a theme, and
the rest is the self-checking `ux_selfcheck`, whose expected values are
Learn's and Wine's own uxtheme tests of the inactive theme. Wine without a
display also creates no child window under a message-only parent, so
DrawThemeParentBackground is checked there too; run with a display, Wine
draws the same pixels except where noted below. dwmapi is all
self-checking (`dwm_attrs`): Wine answers S_OK to every attribute and
size and E_NOTIMPL for the colour. No native run backs these cases yet.

**uxtheme** (`guest-dlls/uxtheme`, checks in `controls::theme`):
- *OpenThemeData* is NULL with E_PROP_ID_UNSUPPORTED (`HRESULT_FROM_WIN32
  (ERROR_NOT_FOUND)`), what Windows answers with no active theme; a NULL
  class list is E_POINTER. The window is not checked (a NULL window is
  allowed).
- *The theme functions* (CloseThemeData, DrawThemeBackground,
  DrawThemeTextEx, GetThemeBackgroundContentRect, GetThemeColor,
  GetThemeFont, GetThemePartSize, GetThemeTransitionDuration) are E_HANDLE
  for every handle, NULL or not, since no theme is ever given; their
  outputs are left alone. Wine faults on a handle that is not NULL.
- *SetWindowTheme* sends the window, and only it, WM_THEMECHANGED, as
  Learn says (Wine 11.22 too), and is S_OK; empty names are S_OK (Learn:
  `L""` keeps visual styles off; Wine fails with ERROR_INVALID_NAME). A
  window that does not exist is E_HANDLE. The names are not kept: without
  visual styles nothing reads them, and minwine has no GetWindowTheme.
- *EnableThemeDialogTexture*: no visual style, so no texture; any flags are
  S_OK and nothing is sent (Wine 11.22 the same, flags included); a window
  that does not exist is `HRESULT_FROM_WIN32(ERROR_INVALID_WINDOW_HANDLE)`.
  Nothing is kept (minwine has no IsThemeDialogTextureEnabled).
- *DrawThemeParentBackground* works without a theme on Windows, so it is
  real: for a child window it has the parent paint the rectangle (child
  client coordinates) or the child's client area with WM_ERASEBKGND then
  WM_PRINTCLIENT(PRF_CLIENT), and that lands in the child's DC at the
  child's place. Windows hands the parent the child's DC with its origin
  moved; minwine's GDI has no DC origins yet (no SetViewportOrgEx), so the
  parent paints into a compatible buffer in its own client coordinates,
  which starts as a copy of the child's pixels (what the parent leaves
  alone stays) and is copied back. So the parent sees a memory DC with
  default state rather than the child's DC, and the part of the area left
  of or above the parent's client origin is not drawn. A window that is
  not a child or has no parent is S_OK with nothing sent (Wine the same);
  a NULL DC is E_INVALIDARG; a buffer that cannot be made E_OUTOFMEMORY.
  Wine 11.22 offsets the parent by the rectangle rather than the child's
  position, so a rectangle away from the child's origin draws the wrong
  part there; the self-check holds the right one.
- *The buffered animation.* BeginBufferedAnimation gives a buffer DC in the
  target's coordinates (it covers them from the DC's origin, for want of DC
  origins) in the asked format (compatible bitmap, bottom-up or top-down
  32-bit DIB, top-down 1-bit DIB). minwine plays no cross-fade: whatever
  the duration, `*phdcFrom` is NULL and `*phdcTo` the buffer, Learn's
  zero-duration form, and EndBufferedAnimation(TRUE) copies the target
  rectangle to the target (FALSE frees it only); a nonzero duration is
  written once as a diagnostic. NULL, the documented failure the caller
  handles by painting the target itself, answers a missing rectangle or
  parameters, a wrong `cbSize`, an unknown format, an empty rectangle, one
  left of or above the DC origin, a blend function or an excluded
  rectangle (no AlphaBlend or clip regions here), and the last three are
  written once. At most 64 buffers are live; handles carry a serial, so a
  stale one is E_INVALIDARG, D437's choice (Windows' answer not observed).
  BufferedPaintRenderAnimation is FALSE (no animation plays) and
  BufferedPaintStopAllAnimations S_OK.

**dwmapi** (`guest-dlls/dwmapi`, the attribute table in `controls::dwm`),
as 10.0.19045 (D9) answers:
- *DwmSetWindowAttribute*: a window that does not exist is E_HANDLE; then a
  NULL value, an attribute that cannot be set, a size other than 4 or a
  value out of range is E_INVALIDARG. Settable: 2 NCRENDERING_POLICY (0 to
  2), 3 TRANSITIONS_FORCEDISABLED, 4 ALLOW_NCPAINT, 6 NONCLIENT_RTL_LAYOUT,
  7 FORCE_ICONIC_REPRESENTATION, 8 FLIP3D_POLICY (0 to 2), 10
  HAS_ICONIC_BITMAP, 11 DISALLOW_PEEK, 12 EXCLUDED_FROM_PEEK, 13 CLOAK, 15
  FREEZE_REPRESENTATION, 16 PASSIVE_UPDATE_MODE, and the dark-mode
  attribute at 20 and at 19 (its number before 20H1, which 22H2 still
  takes); all are BOOLs or DWORD enumerations. Refused: 0, the ones only
  DwmGetWindowAttribute takes (1, 5, 9, 14), 17 (USE_HOSTBACKDROPBRUSH,
  Windows 11), 18, 21 to 32, Windows 11's 33 to 40 and anything above (the
  answer programs use to detect Windows 11 attributes; not observed here).
- *What has an effect: nothing.* The compositor draws the frame outside the
  window's surface (D341) and no Wayland protocol sets its colours,
  rendering or transitions, or offers taskbar thumbnails and peek. A value
  other than the default (0) of 2, 3, 4, 6, 7, 10, 11, 12, 15, 19 or 20 is
  S_OK, as Windows answers, and writes a D376 restriction line once per
  process and row; FLIP3D_POLICY has no effect on Windows 10 either (Flip3D
  is gone since Windows 8). DWMWA_CLOAK and DWMWA_PASSIVE_UPDATE_MODE set to
  a value other than 0 are E_NOTIMPL with a diagnostic: hiding a window that
  stays visible to Win32 could be done (the surface hidden), but neither
  target asks, so they fail visibly rather than claim success. Nothing is
  stored: no attribute changes anything and minwine has no
  DwmGetWindowAttribute.
- *DwmExtendFrameIntoClientArea*: E_HANDLE for no window, E_INVALIDARG for
  NULL margins, else S_OK; margins other than zero write the
  `dwm-frame-extend` restriction once. SumatraPDF draws its own caption in
  the client area; what the program paints there is what shows.
- *DwmGetColorizationColor* answers 0xC40078D7, not an opaque blend: the
  `ColorizationColor` of a new Windows 10 profile (the default blue accent,
  0xAARRGGBB). It is fixed (no accent setting or
  WM_DWMCOLORIZATIONCOLORCHANGED here). A NULL output is E_POINTER, D437's
  choice (not observed).

**Restriction rows (amends D376).** Logged as `restriction <row-id>
absent (protocol): <attribute> asked; <detail>`:

| Windows behaviour | Category | What minwine does | Row |
|---|---|---|---|
| DWM frame rendering: dark-mode frame, rendering policy, non-client paint, RTL layout | Absent (protocol) | Accepted, no effect; the compositor's decorations | `dwm-frame-rendering` |
| DWM transitions disabled | Absent (protocol) | Accepted, no effect | `dwm-transitions` |
| Taskbar thumbnails and peek | Absent (protocol) | Accepted, no effect | `dwm-taskbar-preview` |
| Frame extended into the client area | Absent (protocol) | Accepted; the client area shows what was drawn | `dwm-frame-extend` |

**The DLLs.** uxtheme at `0x3FF8_1300_0000` imports user32 and gdi32;
dwmapi at `0x3FF8_1400_0000` imports user32 (IsWindow). Neither adds a
bridge operation. `xtask/src/checks.rs` and `docs/abi.md` list both.

**Tests.** Goldens from Wine 11.22: `ux_theme`. Self-checking:
`ux_selfcheck`, `dwm_attrs`. Both need a display under minwine (no
message-only windows, D420). Host: `controls::tests::themes`,
`controls::tests::dwm_attributes`.

**Amends.** D224: uxtheme and dwmapi are tracked, their imported functions
M9 under Task 46. D376: the four rows above.

**Left, not observed.** A native run of Windows with the classic theme and
of DwmSetWindowAttribute's validation would turn the self-checks' values
into evidence. DC origins in gdi32 would let DrawThemeParentBackground hand
the parent the child's DC and buffers keep their own size; a cross-fade
needs a timer, two buffers and AlphaBlend.

**Rules out.** Visual styles or a theme file in minwine (a future visual
style is a new decision); a fake HTHEME; storing attributes nothing reads;
success for DWMWA_CLOAK; Wine or ReactOS uxtheme or dwmapi code (D1).
