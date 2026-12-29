# D1623. gdiplus.dll has what Windows Forms and a first program draw with (amends D744, D746)

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `gdiplus.dll` grows from 40 to 222 of GDI+'s flat functions: those
Wine Mono's Windows Forms and a first program (a game's launcher) call, and
the siblings that share their code. The rest stays absent, and a program that
calls one gets `EntryPointNotFoundException`, as on Windows for a name that is not
there. This amends the export list of D744 and D746; their rules for what they
have stay.

| Family | What there is |
|---|---|
| matrices | all of them but rotation and shear |
| regions and clips | as GDI regions in device pixels, so their edges are whole pixels |
| bitmaps | the indexed, 16, 24, 32, 48 and 64 bit formats; `LockBits` with conversion; palettes; copies of a part |
| pictures | PNG, JPEG, GIF, BMP, icons, from a file or a stream; the first frame of a GIF |
| drawing | images with colour matrix, colour key and wrap mode; polygons; texture brushes |
| fonts | families, private fonts, metrics, `LOGFONT` both ways |
| text | wrapping, several lines, measuring, hot-key prefixes |

A limit logs one line when a program meets it: `gdiplus-pixel-formats`,
`-drawn-formats`, `-gif-frames`, `-gray-matrix`, `-wrap-modes`,
`-transformed-text`, `-text-direction`, `-gamma` and `-texture-pens`. Bicubic
interpolation is done as bilinear.

`CreateIconIndirect` takes DIB sections and bitmaps of any depth, because
`Bitmap.GetHbitmap` makes DIB sections and Windows Forms makes each icon handle
from one. A 32-bit DIB section with alpha gives an alpha-blended icon, as Learn
describes.

**Inferred**, not seen on Windows: a pixel of a texture is one world unit
whatever the picture's resolution; a texture made with image attributes tiles by
default; the functions of a solid brush answer `InvalidParameter` for a texture;
a deeper mask bitmap of an icon is made monochrome, its white hiding.
