# D441. M9 Task 46: PNG images in icon and cursor resources (amends D369, D434)

- **Status:** active
- **Recorded:** 2026-11-25
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

An icon or cursor image may be a whole PNG file instead of a DIB. Windows
Vista introduced this for the 256-pixel image, but the format allows it at
any size. minwine now decodes these images wherever it builds an icon or
cursor from image data. The decoding runs on the host with `zune-png`
0.5.2, and the resulting icon has per-pixel alpha.

**Context.**
- *What stopped Notepad++.* D434 left PNG images undecoded: user32's
  CreateIconFromResourceEx answered ERROR_NOT_SUPPORTED, and
  LoadIconWithScaleDown passed over them. Notepad++ 8.9.9's toolbar icon
  501 has PNG images only, so LoadIconWithScaleDown and LoadImage returned
  NULL. Notepad++ then asked "IconList::addIcon : LoadIcon() function
  return null" (D440).
- *The decoder.* On 2026-11-25 the user chose `zune-png` 0.5.2 over
  `png` 0.18.1. The guest DLLs are `no_std`, so decoding happens in the
  host's `nt_layer::cursors`. The pin and its closure are recorded in
  `docs/dependencies.md` §1d.
- *Where images reach the host.* There is a single path. The guest-side
  callers are user32's CreateIconFromResourceEx and CreateIconFromResource,
  and through them:
  - LoadImageW and LoadImageA, LoadIconW and LoadIconA, LoadCursorW and
    LoadCursorA for a module's group;
  - comctl32's LoadIconWithScaleDown, for a module's group and for a
    `.ico` file.
  These all send the image bytes to the host's `FROM_RESOURCE` cursor
  operation, which calls `nt_layer::cursors::from_resource`. The
  program-identity code (`runtime::identity::icon_png`) calls
  `from_resource` too, but it hands a PNG image to the desktop entry as
  it is. Image lists (D372) get these icons through
  ImageList_ReplaceIcon and DrawIconEx and need no change. LoadIconMetric
  is still not exported (D434), and LoadImage with LR_LOADFROMFILE is
  still ERROR_NOT_SUPPORTED (D369, D380).

**Decision: recognising a PNG image.**
- An RT_ICON image, or an `.ico` file's image, is a PNG file when it
  starts with the PNG signature.
- An RT_CURSOR image starts with its LOCALHEADER, the hot spot (Learn,
  CreateIconFromResourceEx). The signature is looked for after those 4
  bytes, and the hot spot is kept.

**Decision: hostile bytes.** The bytes come from the guest, so the host
checks them before `zune-png` sees them (`nt_layer::cursors::png::decode`):
- *Bounds.* Every chunk must lie inside the data, IEND included. A PNG
  that is truncated, or has no IEND, fails.
- *Order.* The rules are the PNG specification's (W3C PNG, Third Edition):
  - IHDR comes first, with 13 bytes and a valid colour type, bit depth,
    compression, filter and interlace method;
  - PLTE comes before tRNS and IDAT, and is required for a palette image;
  - IDAT chunks are consecutive;
  - tRNS has the length its colour type allows. A palette image's tRNS has
    no more entries than PLTE. Grey+alpha and RGBA images have no tRNS;
  - an unknown critical chunk fails the image.
- *Size.* IHDR may declare at most 256 pixels a side. This is checked
  before anything is allocated.
  - Why 256: the directory entry's size is a byte, with 0 meaning 256
    (GRPICONDIRENTRY, ICONDIRENTRY), and user32's DIB path already
    refuses images wider than 256.
  - The decoder's largest buffer is then 512 KiB (16-bit RGBA). zune-png
    stops IDAT's inflation at the size IHDR implies.
  - A larger PNG fails. Windows' own limit is not documented; Wine 11.22
    also fails the test's 1024-pixel image, but that image's data is short
    too, so this proves nothing.
- *Kept chunks.* Only IHDR, PLTE, tRNS, IDAT and IEND are handed on, so
  ancillary chunks are never parsed:
  - iCCP and zTXt (compressed, with no bound in zune-png) are never
    inflated;
  - an APNG's acTL, fcTL and fdAT are dropped, so its default image (IDAT)
    is the image.
- *Checksums.* zune-png's checks are on: chunk CRCs and zlib's Adler-32.
  A mismatch fails the image.
- *Panics.* zune-png's own `unwrap`s are not reached once the chunks have
  been checked. A panic would be caught and treated as a failed image.
  Every prefix of three fixtures fails, and every single-byte change of
  them (three ways) fails or decodes, with no panic and without the
  catch (unit test).
- *A failure* makes CreateIconFromResourceEx return NULL, as for a bad
  DIB, and the loaders above fail with it.

**Decision: converting the pixels.**
- Every colour type and bit depth becomes 32-bpp B, G, R, A with straight
  alpha, as a 32-bpp icon DIB holds it. This covers palette (1, 2, 4 and 8
  bits), grey (1 to 16 bits), grey+alpha, RGB and RGBA (8 and 16 bits),
  and tRNS.
  - Grey values below 8 bits are scaled to 0 to 255.
  - 16-bit samples keep their high byte.
- A grey or RGB image's tRNS colour is applied by minwine on the
  full-precision samples, not by zune-png. Read in zune-png 0.5.2's
  source: its 16-bit comparison takes the key in native byte order
  against big-endian samples, and its add-alpha option writes over the
  tRNS alpha. The fixtures check minwine's handling (8- and 16-bit grey
  and RGB keys, a 2-bit grey key).
- gAMA, cHRM, sRGB and iCCP are ignored. No Windows documentation found
  says that icon loading applies them.

**Decision: an icon with alpha (amends D369).** D369 kept a colour plane
of 0x00RRGGBB values beside the AND mask. A PNG image, and a 32-bpp DIB
image with any non-zero alpha, now keeps its alpha in the plane's top byte
(`Image::alpha`). Windows' documentation describes such images as
"32bpp ARGB for per-pixel alpha transparency" (About Icons).
- *The mask* is set where alpha is 0, and the colour there is 0. A DIB
  whose AND mask has bits set keeps that mask. This is minwine's rule:
  Learn does not say how Windows derives the mask of a PNG image. Wine
  11.22 also sets the mask for a pixel of alpha 128 (seen in the
  `png_icons` run); minwine does not.
- *Size.* The image's own size is the PNG's IHDR, whatever its directory
  entry says. CreateIconFromResourceEx with cx and cy 0 and no
  LR_DEFAULTSIZE "uses the actual resource width" (Learn). Directory
  sizes are used only to choose the image (LookupIconIdFromDirectoryEx,
  LoadIconWithScaleDown). A 24-pixel PNG listed as 64 therefore loads as
  24 at size 0 and is scaled to 64 when 64 is asked. Wine 11.22 agrees
  (`png_icons_oracle`).
- *GetIconInfo*'s colour bitmap keeps the alpha bytes. Wine agrees.
- *DrawIconEx* draws an image with alpha as GdiAlphaBlend does with
  AC_SRC_ALPHA and its premultiplied colour (D438), and the mask is left
  aside. DI_MASK alone still draws the mask. Windows' documentation of
  DrawIconEx does not describe blending. Blending is Windows' observed
  behaviour, from memory, and Wine 11.22 draws the same pixels
  (`png_icons_oracle`: a half-transparent blue over white).
- *Scaling* (CopyImage, LoadImage at a size) keeps the alpha. The native
  cursor and the compositor's window icon (`Image::argb`) now carry the
  real alpha instead of 0 or 255.
- *CreateIconIndirect* still makes images without alpha. Its bitmaps come
  from programs (and from image lists' cells), whose top bytes are not
  known to be alpha.

**Decision: LoadIconWithScaleDown (amends D434).** PNG images take part in
the choice like DIBs, with a depth of 32. The diagnostic for a PNG image
that was passed over is gone. An entry whose RT_ICON is missing, or which
lies outside its `.ico` file, is still never chosen (`Image::missing` in
`controls::icons`). When no entry is left, FindResource's error stays.
Previously this case gave ERROR_NOT_SUPPORTED.

**Tests.**
- *Fixtures.* `tools/icons/make_png_icons.py` uses only the standard
  library (zlib). It draws every image from arithmetic and writes its own
  PNG encoder, the five filters and Adam7, so no third party's artwork is
  used. It writes two sets:
  - `crates/nt-layer/src/cursors/png/fixtures/`: 31 PNGs, each with the
    pixels the decoder must give (`.bgra`, computed from the pattern, not
    by decoding), and 12 that must fail;
  - `tests/guest-progs/png_icons/` with `png_icons.rc`: the test
    program's resources.
- *Test-program resources.* guest-progs gains a resource step: the header
  `// rc: <file>.rc` compiles the script with llvm-mingw's windres and
  links it in. D434 noted that test programs had no resources.
- *Host tests.* `nt_layer::cursors::png::tests` covers:
  - every colour type and depth, tRNS (8- and 16-bit grey and RGB, a
    palette with partial alpha), the five filters, Adam7, split IDAT, a
    suggested palette, a 1-pixel image, 256 x 2 and 2 x 256;
  - the ancillary chunks, and an iCCP that would inflate to 32 MiB but is
    dropped;
  - an APNG;
  - failures: truncated, a bad CRC, 257 and 65536 wide, zero width, no
    IEND, an unknown critical chunk, a palette image without PLTE, a tRNS
    longer than PLTE, an IDAT that inflates to 8 MiB, a depth its colour
    type forbids, IHDR not first;
  - every prefix and single-byte change of three fixtures, without the
    catch;
  - the icon built from a PNG (mask, colour, hot spot, cursor hot spot,
    scaling, premultiplying), and a 32-bpp DIB with alpha.
  `controls::tests::icons` covers the choice with missing images.
- *Conformance.* Both cases run `tests/guest-progs/png_icons.exe`. Its
  resources are:
  - a group with a 16 and a 32 DIB and a 48 and a 256 PNG;
  - a group with only the PNGs (Notepad++'s case);
  - a 24-pixel PNG listed as 64;
  - a truncated PNG, and a PNG declaring 1024 x 1024;
  - a PNG cursor with hot spot (5, 7);
  - a Common-Controls 6 manifest.
  The two cases are:
  - *`png_icons`* (self-checking, `oracle = no`): everything, with Learn's
    rules and the rules above;
  - *`png_icons_oracle`*: goldens from Wine 11.22, for the checks where
    Wine does what Learn says. It leaves out three things Wine does
    differently: LoadIconWithScaleDown's choice (D434), Wine answering
    S_OK with no icon for a bad image, and the mask at alpha 128.
  There is no native run yet.

**Notepad++.** Notepad++ 8.9.9 was rerun with the experimental build
(missing imports answer 0) and this batch's host and guest DLLs. A
scratch user32 logged every MessageBoxW. The run makes no MessageBoxW
call: the icon box is gone. Notepad++ then reaches DockingManager's
SetWindowsHookExW, which user32 lacks (a post-M9 row; the experiment
answers 0), and keeps running until the 60-second limit.

**Amends D369:** an image from resource bits may be a PNG; a 32-bpp or
PNG image keeps per-pixel alpha, and DrawIconEx blends it.
**Amends D434:** LoadIconWithScaleDown chooses PNG images like DIBs.
Their other rules stand.

**Rules out:**
- decoding in the guest (the guest DLLs are `no_std`, and the decoder
  would join every process's user32);
- handing zune-png ancillary chunks or unchecked bytes;
- Wine's or ReactOS's icon code (D1).
