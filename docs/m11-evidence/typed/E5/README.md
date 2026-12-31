# Native run E5 of the typing work

Run 52850386823 of `m11-three-games-windows.yml`, 2026-12-30, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/guest-dlls` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1646, the lines from `ucrtbase.dll scan a space before %%` to `msvcrt.dll a file ab%s` of
**`m11_ntdll_crt_probe`**. They are the same in both widths:

- no runtime skips a space before `%%`;
- a sign alone at the end of the text is `EOF`, with `%1d` in ucrtbase only;
- a set without its `]` ends ucrtbase's scan, and msvcrt and ntdll take what it has, with whatever is in memory behind
  the format;
- a text without an end raises with nothing stored, whatever the format asks for: its length is taken first;
- ntdll writes a NUL at a place of size 0, as msvcrt does;
- what a program printed before a text or a format that cannot be read is in its buffer, and in a `FILE`;
- a text printed behind the start of itself (`"x%s"`): "xxello" in ucrtbase, "xxxxxx" in msvcrt.
