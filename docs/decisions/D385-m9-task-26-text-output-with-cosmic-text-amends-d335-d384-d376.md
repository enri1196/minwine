# D385. M9 Task 26: text output with cosmic-text (amends D335, D384, D376)

- **Status:** active
- **Recorded:** 2026-11-19
- **Milestone:** M9
- **Amended by:** D433, D439, D1200, D1312, D1404
- **Superseded by:** —

**Context.**
- D335 left text and fonts out of GDI.
- D371's drawing helpers and controls measure and draw with gdi32's text
  output, and D384's menu bar had no labels without it.
- Two targets import the text functions: Notepad++ and SumatraPDF use
  CreateFont(Indirect)W, ExtTextOutW, GetTextExtentPoint32W,
  GetTextExtentExPointW, GetTextMetricsW, and the text colour, background
  and alignment setters. Notepad++ also uses the A forms of ExtTextOut and
  the extents.
- On 2026-11-19 the user chose cosmic-text for the engine.
- A demo program run on the COSMIC desktop showed the result: a memory
  bitmap and a window drew text in the requested colours, with an opaque
  background and right alignment, and the menu bar showed its labels.

**Decision: where it lives.**
- A new host crate, `crates/text`, wraps cosmic-text 0.19.0 (pinned in
  `docs/dependencies.md` §1c):
  - it realizes a LOGFONT on the system's fonts;
  - it gives TEXTMETRIC and the extents of a string;
  - it renders a string as a coverage mask.
- `gdi` holds font objects as LOGFONT bytes and the DC's text state:
  - the text colour (default black);
  - the background colour (default white);
  - the background mode (default OPAQUE);
  - the text alignment.
- `gdi` blends a coverage mask into any surface: memory bitmaps, DIB
  sections and window frames. `gdi` and `nt-layer` do not depend on
  cosmic-text.
- The runtime joins the two behind bridge operation 101. Its font engine
  is a process-wide lock that is never held together with `gdi`'s.
- The guest DLLs gain no dependency. gdi32 adds 20 exports:
  - CreateFontIndirectW and CreateFontW;
  - ExtTextOutW/A and TextOutW/A;
  - GetTextExtentPoint32W/A, GetTextExtentPointW and GetTextExtentExPointW/A;
  - GetTextMetricsW;
  - Set/GetTextColor, Set/GetBkColor, Set/GetBkMode and Set/GetTextAlign.

**Decision: choosing a face.**
- A LOGFONT's face is used when it is installed.
- Otherwise the face stands for a generic family:
  - Windows' sans-serif faces (MS Shell Dlg (2), MS Sans Serif, Microsoft
    Sans Serif, Segoe UI, Tahoma, Arial, Verdana, Calibri, System and the
    empty name) stand for sans serif;
  - Courier New, Consolas, Lucida Console, Fixedsys and Terminal stand for
    monospace;
  - Times New Roman, MS Serif, Georgia and Cambria stand for serif;
  - any other face goes by lfPitchAndFamily: FIXED_PITCH or FF_MODERN is
    monospace, FF_ROMAN is serif, anything else sans serif.
- Each generic family is pointed at the first installed family of a list
  that starts with Windows' own face:
  - sans serif: Segoe UI, Noto Sans, Adwaita Sans, DejaVu Sans, ...;
  - serif: Times New Roman, Noto Serif, ...;
  - monospace: Consolas, Courier New, Noto Sans Mono, ...
- The fonts are read once per process, at the first text call, and are
  not refreshed afterwards.

**Decision: metrics (Windows' documented TrueType rules).**
- *The scale.*
  - A negative lfHeight is the em in pixels.
  - A positive lfHeight is the cell: usWinAscent + usWinDescent.
  - 0 is a 16-pixel cell.
- *Heights.*
  - tmAscent and tmDescent are usWinAscent and usWinDescent scaled; a face
    without OS/2 uses hhea instead.
  - tmInternalLeading is the cell less the em.
  - tmExternalLeading is max(0, lineGap − (cell − (hhea ascender −
    descender))).
- *Widths.*
  - tmAveCharWidth is xAvgCharWidth; a face without it uses the width of
    'x'.
  - tmMaxCharWidth is advanceWidthMax.
- *Other fields.*
  - tmWeight is the weight asked for, or the face's usWeightClass when none
    was asked for.
  - The characters are 0x20, 0xFFFC, 0x1F and 0x20.
  - tmDigitizedAspect is 96.
  - tmCharSet is the charset asked for, with DEFAULT_CHARSET answered as
    ANSI_CHARSET.
- *tmPitchAndFamily.*
  - It is TMPF_VECTOR | TMPF_TRUETYPE plus the family bits: FF_SWISS,
    FF_ROMAN or FF_MODERN.
  - TMPF_FIXED_PITCH, which means a variable pitch, is set when 'i' and
    'W' measure differently. A face's own fixed-pitch flag is not
    reliable: variable fonts such as Noto Sans Mono lack it.
- *Not modelled:* lfWidth, lfEscapement and lfOrientation. Output is
  always grayscale anti-aliased, whatever lfQuality asks for.

**Decision: layout and drawing.**
- *Layout.* Each glyph's advance is rounded to whole pixels and the pens
  accumulate them, so measuring and drawing agree.
  - GetTextExtentExPoint's lpnDx is the extent after each UTF-16 unit.
  - Units inside one cluster share its extent, including both units of a
    surrogate pair.
  - lpnFit counts the units whose extent fits.
- *Drawing.*
  - The coverage is blended in the text colour. A monochrome or palette
    surface takes the colour where the coverage is at least half.
  - ETO_OPAQUE fills its rectangle with the background colour first.
  - OPAQUE mode fills the text cell.
  - ETO_CLIPPED clips to the rectangle.
  - lpDx places each character at the advances it gives.
  - Underline and strikeout come from post and OS/2.
  - TextAlign positions the cell: TA_LEFT, TA_RIGHT or TA_CENTER, and
    TA_TOP, TA_BOTTOM or TA_BASELINE.
- *A forms.* They convert with RtlMultiByteToUnicodeN, so their lpDx and
  lpnDx entries match one to one only in a single-byte code page.
- *Errors.*
  - ETO_GLYPH_INDEX is ERROR_NOT_SUPPORTED.
  - A bad DC is ERROR_INVALID_HANDLE; the setters then answer CLR_INVALID,
    0 or GDI_ERROR as Windows documents.
  - A background mode other than TRANSPARENT or OPAQUE is
    ERROR_INVALID_PARAMETER.
- *Glyphs differ from Windows'.* Shapes and widths are the installed
  fonts'. Fixtures may compare that text was drawn and where its cell is
  relative to its extents, never text pixels or Windows' exact widths.

**Decision: the menu bar's labels** (amends D384).
- Each label is drawn in the menu font, NONCLIENTMETRICS' lfMenuFont (D343)
  at the window's DPI:
  - in COLOR_MENUTEXT, or COLOR_GRAYTEXT when grayed or disabled;
  - centred in the bar's height;
  - clipped to the bar.
- Mnemonics are not underlined. Windows shows them only once the keyboard
  is used: keyboard cues are off by default.
- An item's width is its label's measured width plus 6 pixels on either
  side; this replaces D384's 7-pixel estimate per character. The padding
  is chosen, not measured natively.
- The restriction `menu-text` is retired.

**Restriction rows** (amends D376):

| Row | Kind | What minwine does | Decision |
|---|---|---|---|
| `no-fonts`: no font installed | Absent (system) | Text is measured as empty and not drawn; logged once | D385 |
| `text-updatecp`: TA_UPDATECP | Absent (minwine) | Text is drawn at the point given; the current position is not used or moved | D385 |

**Rules out:**
- Wine's or ReactOS's font code;
- fontconfig, FreeType or SDL_ttf as C libraries;
- a font compiled into minwine;
- claiming Windows' glyph metrics.

**Amends D335** (text and fonts join the GDI subset), **D384** (the
labels and item widths) **and D376** (the rows above, `menu-text`
retired).
