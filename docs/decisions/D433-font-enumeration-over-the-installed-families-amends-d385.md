# D433. Font enumeration over the installed families (amends D385)

- **Status:** active
- **Recorded:** 2026-11-25
- **Milestone:** M9
- **Amended by:** D439
- **Superseded by:** —

**Decision.** EnumFontFamiliesW, EnumFontFamiliesExW and EnumFontFamiliesA
report the host's installed font families, as fontdb names them, and no
others. With no face name the procedure gets one entry per family; with a
face name, one per style (Regular, Bold, Italic, Bold Italic). Every entry
is TRUETYPE_FONTTYPE, and `hdc` is not consulted (there are no device
fonts). The value is the procedure's last, or 1 when nothing was
enumerated.

**The entries.**
- *Which face.* A style's entry is its normal-width face nearest 400
  (Regular, Italic) or 700 (Bold, Bold Italic); a family's own entry is its
  Regular, else the nearest style.
- *Charsets.* They come from OS/2 `ulCodePageRange1` through Windows'
  documented code page bit table (Latin 1 ANSI_CHARSET, Cyrillic
  RUSSIAN_CHARSET, JIS SHIFTJIS_CHARSET, Symbol SYMBOL_CHARSET and the
  rest). A face with no code page bits is ANSI_CHARSET alone.
  EnumFontFamiliesW reports the first charset. ExW's DEFAULT_CHARSET gives
  each font once per charset, family first; another lfCharSet gives only
  the fonts covering it.
- *Metrics.* An entry's LOGFONT and TEXTMETRIC are those `realize` gives for
  the default 16-pixel cell (D385's rules), read from the face's tables and
  hmtx advances without shaping. LOGFONT has OUT_STROKE_PRECIS,
  CLIP_STROKE_PRECIS and DRAFT_QUALITY, and lfPitchAndFamily follows
  tmPitchAndFamily. A LOGFONT taken from an entry realizes to the same
  TEXTMETRIC. `crates/text` checks this for every family whose name was cut
  and for a sample of the others.
- *Structures.* Each procedure gets the Ex structures, ENUMLOGFONTEX and
  NEWTEXTMETRICEX (FONTSIGNATURE from OS/2's Unicode and code page ranges),
  whose prefixes are the non-Ex ones. A's names are converted to the ANSI
  code page.
- *Long names.* A family name longer than lfFaceName's 31 characters is
  reported cut to fit. Amending D385, the font mapper takes a 31-character
  face name that is no family itself as the installed family it begins, so
  CreateFontIndirect and EnumFontFamilies find it again.

**Why.**
- *The installed families only.* Windows lists its own fonts, and minwine
  has none to list. D385 maps Windows face names that are not installed
  ("Arial", "Segoe UI") to generic stand-ins for CreateFont. Listing those
  names as families would claim fonts that are not there: a font picker
  would show "Arial" drawn in DejaVu Sans.
- *Tables, not realize.* Realizing every face (loading it into
  cosmic-text and shaping three characters) made the first enumeration
  take 1.9 s in a release build over 323 families on the development
  host. Reading the tables takes 2 ms there.

**What it rules out, and what is open.**
- No Windows alias names in the list, no raster or device fonts, and no
  vertical ('@') families.
- fontdb names faces by their typographic family (OpenType name ID 16).
  GDI lists its legacy families (ID 1) instead, so Windows shows "Segoe UI
  Semibold" as a family of its own. Here such a weight is a face of its
  family, which EnumFontFamilies does not list as a style.
- Conformance case `gdi_font_enum` checks the relations that hold on every
  host against wine-11.22's output: the procedure's value, lParam, a
  missing family returning 1, one family's styles with LOGFONT matching
  TEXTMETRIC, ExW's charsets, and A matching W. It is not checked against a
  native Windows run. Neither is ExW with a NULL LOGFONT, which minwine
  reads as an empty face name with DEFAULT_CHARSET.
