# D746. M9 Task 46 follow-up: gdiplus's caption and close-button set: GdipCreatePen1, world transforms, ellipses and pen rectangles (amends D744)

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** D1623
- **Superseded by:** —

**Decision.** gdiplus.dll (D744) gains five flat-API functions:
`GdipCreatePen1`, `GdipScaleWorldTransform`,
`GdipTranslateWorldTransform`, `GdipFillEllipseI` and
`GdipDrawRectangleI`. A graphics gets a world transform, applied to the
geometry of every drawing (fills, lines, ellipses, rectangles) and to the
stroke of a pen whose unit is World. The drawing stays on the host
(`crates/gdiplus`, through new `GDI_DC` selectors), as D744's does. Every
other gdiplus export stays absent (D54, D735). Decided by the user on
2026-12-07: `GdipCreatePen1` plus what the title-bar buttons need, each
confirmed from SumatraPDF's source, then the fix-and-rerun loop with the
lookup-miss log (D745). This amends D744's §1 (the function list), §3
("the world transform is the identity: no function setting it is
exported"), §4 (lines), §6 (the bridge) and §8 (which ruled out world
transforms).

Sources as in D744: "doc" is a Microsoft Learn page (retrieved
2026-12-07: `Graphics::ScaleTransform`, `Graphics::TranslateTransform`,
`MatrixOrder`, `Pen::Pen(const Color&, REAL)`, the "Pen Functions" flat
API page, `Graphics::FillEllipse(const Brush*, INT, INT, INT, INT)`,
`Graphics::DrawRectangle(const Pen*, INT, INT, INT, INT)`,
`PenAlignment`, `Pen::SetLineJoin`); "inferred" is minwine's reading
where Learn is silent and no native run has shown Windows' answer. No
Wine or ReactOS code was read. No native run was made.

## 1. Where each function comes from (SumatraPDF `3.6.1rel`)

Read from the source at tag `3.6.1rel` (commit `16c59fde`), through
`gdiplus.h`'s C++ wrappers:

| Function | Wrapper | Call sites |
|---|---|---|
| `GdipCreatePen1` | `Pen(const Color&, REAL width = 1.0)` | `src/Caption.cpp` `DrawCaptionButton` (the `CB_MENU` button's three lines, in every state: the GUI run's stop, D744's evidence); `src/wingui/Wnd.cpp` `DrawCloseButton`; `src/Notifications.cpp` `NotificationWnd::OnPaint` (the progress frame) |
| `GdipScaleWorldTransform` | `Graphics::ScaleTransform(-1, 1)` | `DrawCloseButton`, for a right-to-left window |
| `GdipTranslateWorldTransform` | `Graphics::TranslateTransform` | `DrawCloseButton`: with `MatrixOrderAppend` for a right-to-left window, and in every call to place the cross at the button (`TranslateTransform(r.x, r.y)`, prepended) |
| `GdipFillEllipseI` | `Graphics::FillEllipse(const Brush*, INT, INT, INT, INT)` | `DrawCloseButton`: the hover state's circle |
| `GdipDrawRectangleI` | `Graphics::DrawRectangle(const Pen*, const Rect&)` | `NotificationWnd::OnPaint`: a notification's progress frame (and its disabled border), `src/Canvas.cpp`'s annotation mark |

`DrawCaptionButton` itself needs only `GdipCreatePen1` beyond D744's 35:
its other calls (`GdipCreateFromHDC`, `GdipCreateSolidFill`,
`GdipFillRectangleI`, `GdipDrawLineI`, `GdipDelete*`) are among them. The
other four are the close button's (`DrawCloseButton`, drawn by the
sidebar's `LabelWithCloseWnd` and by notifications) and the
notification's frame, which D744's evidence listed next to the other
`GdipCreatePen1` call sites. No path reached calls
`GdipResetWorldTransform`, `GdipSetWorldTransform` or
`GdipRotateWorldTransform` (only `src/InstallerCommon.cpp`, the
installer, and image and e-book rendering do), so they stay absent.

## 2. The world transform

- A graphics' world transform is a 3×2 matrix of REALs (doc: `Matrix`),
  the identity when the graphics is made (inferred). A world point
  `(x, y)` becomes `(x m11 + y m21 + dx, x m12 + y m22 + dy)`, then the page
  unit's scale (D744 §3), then, on a DC, the DC's own mapping (D744).
- `GdipScaleWorldTransform(graphics, sx, sy, order)` multiplies it with the
  scaling matrix, `GdipTranslateWorldTransform(graphics, dx, dy, order)`
  with the translation matrix: with `MatrixOrderPrepend` (0) the new matrix
  is on the left, with `MatrixOrderAppend` (1) on the right (doc,
  `MatrixOrder`; the wrappers' default is Prepend, doc). Under the row
  vector convention, Prepend applies the new matrix first and Append last.
- Any other `order`, and a NaN or infinite factor or offset, is
  `InvalidParameter`, the matrix unchanged (inferred). A scale of 0 is
  kept (inferred); drawing through a singular transform draws nothing.
- The matrix is kept as REALs (`f32`), each product computed in double
  precision and rounded (inferred).
- `GdipDrawString` through a world transform: translation and a positive
  uniform scale are honoured (the layout rectangle moved and scaled, the
  font scaled); any other transform is `NotImplemented` with the
  diagnostic `limit gdiplus-transformed-text` (Windows draws transformed
  text).

## 3. Pens

- `GdipCreatePen1(argb, width, unit, pen)` (doc: the "Pen Functions" page:
  the unit is that of the width) makes the same object as
  `GdipCreatePen2`, with the colour given; its checks are
  `GdipCreatePen2`'s (D744 §4: a NULL `pen`, UnitDisplay, an unknown unit,
  a negative or NaN width `InvalidParameter`; `GdiplusNotInitialized`
  before start-up).
- A pen of unit World has its width in world units: the stroke is built in
  world space and transformed with the geometry, by the world transform
  and the page unit (doc, `Pen::Pen`: a width of 0 is "not affected by
  scale-transform operations", so other widths are). A pen of another unit
  has its width converted by the graphics' resolution (D744) and is not
  transformed (inferred).
- A width of 0 draws one device pixel wide (doc); a stroke thinner than one
  device pixel draws as one pixel (D744, inferred).
- The pen is centred on the line or edge (doc: `PenAlignmentCenter`; it
  being the default inferred); a rectangle's corners are mitred (inferred:
  `LineJoinMiter` as the default join); lines keep flat caps (D744).

## 4. Drawing

- `GdipFillEllipseI(graphics, brush, x, y, width, height)` (doc): the
  ellipse inscribed in the rectangle from `(x, y)` to `(x + width, y +
  height)` in world units. A width or height of 0 or less draws nothing
  and returns `Ok` (inferred, as D744's `GdipFillRectangleI`). The
  ellipse is a polygon of points on it, enough of them that no edge strays
  more than 0.01 device pixel inside it, transformed exactly and filled by
  zeno: anti-aliased with an anti-aliasing smoothing mode, else the pixels
  at least half covered (D744 §4). zeno's own curve flattening was not
  used: its tolerance left boundary pixels up to 35 of 255 off an exact
  ellipse. The host tests hold every pixel within 10 of 255 of a 16 × 16
  sampled reference and the area within 0.5% of π·rx·ry.
- `GdipDrawRectangleI(graphics, pen, x, y, width, height)` (doc): the
  rectangle's outline, the pen centred on its edges. Its stroke is the
  outer rectangle grown by half the pen width less the inner one shrunk
  by it (empty when the pen is as wide as the rectangle). A negative width
  or height draws nothing and returns `Ok` (inferred); 0 draws the
  collapsed outline (inferred). When the whole mapping keeps axes, the
  coverage is exact (D744's rectangle rule, outer less inner); otherwise
  the four edges as polygons through zeno.
- A brush or pen of another kind, or a NULL one, is `InvalidParameter`
  (D744 §2).

## 5. The bridge (`docs/abi.md`)

- `GpTarget` grows the world matrix: six `f32` after `scale`, 80 bytes.
- `GP_LINE` (33) takes `[target*, argb, width, x1, y1, x2, y2, world]`: the
  width in world units when `world` is 1, in device pixels otherwise.
- New selectors `GP_ELLIPSE` (36), `[target*, argb, x, y, width, height]`,
  and `GP_FRAME` (37), `[target*, argb, width, x, y, width, height,
  world]`, each value an `f32` in its slot's low 32 bits.

## 6. Ledger

The `t46-gdiplus` rule of `docs/m9-scope-rules.tsv` lists the five new
functions (owner T46, family `target-blockers`); `api/scope.txt` plans
them M9; `api/status.txt` rows are `partial`.

## 7. What this rules out

Success stubs; the other world-transform functions (`GdipSet`, `Reset`,
`Rotate`, `Multiply`, `GetWorldTransform`) and matrices as objects; pen
transforms, dash styles, line caps and joins other than D744's and this
entry's defaults; paths and regions; image drawing; and any code from
Wine's or ReactOS's gdiplus.

## 8. The loop

The fix-and-rerun rounds are recorded in
`docs/m9-evidence/task46-gdiplus-2/README.md`. With these five functions
SumatraPDF's `gui` run draws its window, its caption and its document and
takes PgDn; it then ends on a static import,
`advapi32.dll!CryptCreateHash` (D54's thunk line), from
`CalcDigestWin` behind `CalcMD5Digest` (`src/utils/CryptoUtil.cpp`),
which names a document's
thumbnail file after the MD5 of its path (`src/FileThumbnails.cpp`
`GetThumbnailPathTemp`). CryptoAPI hashing (`CryptCreateHash`,
`CryptHashData`, `CryptGetHashParam`, `CryptDestroyHash`) is post-M9 in
the ledger, and D738 item 6 kept it in M11: a tier conflict, so the loop
stopped there for the user's decision. No gdiplus lookup failed in the
run (the lookup-miss log, D745, names none).
