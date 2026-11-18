# D374. M9 Task 26: rectangle, character and formatting helpers, RegisterWindowMessage and MessageBeep

- **Status:** active
- **Recorded:** 2026-11-18
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** D365 gave Task 26 the cheap user32 helpers no task owns: the
rectangle helpers, the `Char*`/`IsChar*` and OEM conversions, `wsprintfW`,
`RegisterWindowMessageA/W` and `MessageBeep`. Native run r3 of
`m9_focus_probe` (run 44389690549) traced them (`help-*`).

**Decision.** All are guest code in user32 with no bridge call, except
RegisterWindowMessage and MessageBeep.
- *Rectangles:* SetRect, SetRectEmpty, CopyRect, EqualRect, InflateRect,
  OffsetRect, IntersectRect, UnionRect, PtInRect, IsRectEmpty as
  documented and as r3 shows: IntersectRect of rectangles that do not meet,
  or of an inverted one, empties the result and returns FALSE; PtInRect
  excludes the right and bottom edges; a NULL rectangle is FALSE with no
  error (`help-setrect-null`).
- *Characters:* CharUpper/Lower(Buff)W and IsCharAlpha/AlphaNumeric/Upper/
  LowerW use the Unicode case tables kernel32's LCMapString uses (ß and İ
  map to themselves, `help-char-0xdf`, `help-char-0x130`; CJK is alphabetic
  and neither case); CharUpperW of a value below 0x10000 converts that one
  character and returns it, otherwise converts the string in place and
  returns the same pointer. The A forms use the ANSI code page.
  CharToOem(Buff)A/W and OemToChar(Buff)A/W convert through the OEM code
  page as WideCharToMultiByte does (`help-chartooem-bytes`), also in
  place.
- *wsprintfW/A* (and wvsprintf) implement Windows' format subset: `%c %C %d
  %i %u %x %X %s %S %%`, `%I64`, the `l`/`h`/`w` size prefixes, flags `- 0 #`,
  width, precision for strings; no floating point; output is cut at 1024
  characters, as documented; the two r3 lines are exact checks.
- *RegisterWindowMessageA/W* share the process's string atom table with
  RegisterClipboardFormat (D368): the same name gives the same value from
  0xC000, case-insensitively; an empty name returns 0. The table is per
  process (D334).
- *MessageBeep* plays nothing yet (SDL has no desktop bell, and the sound
  is Task 34's audio): it returns TRUE and sets ERROR_NOT_SUPPORTED (50)
  for every type, exactly what r3's runner, which has no sound device,
  answered. A later audio task may make it sound.

**Rules out:** a format directive accepted and printed as something else;
locale-dependent case mapping that differs from kernel32's.
