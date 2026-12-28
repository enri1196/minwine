# Native run B35 of the typing work

Run 52354302716 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit of `typed/b-kernel` (0ef95e9e4). The files are as the run made them,
`SHA256SUMS` included. Every part that is asked of Windows holds, in both widths.

Asked, with `m11_kernelbase_text`: what run B34 left open of the texts and locales.

- `T-items`: every item of `GetLocaleInfoW` from 1 to 0x101F, for en-US, the language "en" and the invariant locale. "en"
  answers as en-US does.
- `T-names`: which names of locales are valid (an unknown one that is well formed is, one of one character is not), what
  `ResolveLocaleName` makes of them, and which numbers of locales each function takes.
- `T-marks`: the marks of reading direction in dates (`DATE_LTRREADING`, `DATE_RTLREADING`, `DATE_AUTOLAYOUT`), alone, with
  a picture and with each kind of date.
- `T-page`: what the A forms write when the room is too small, in a process whose code page is UTF-8. They write the start
  that fits: whole characters of UTF-8 with `LOCALE_USE_CP_ACP`, and of page 1252, the locale's own, without it.
