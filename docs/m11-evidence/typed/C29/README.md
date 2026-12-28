# C29

Run 52271294661 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/c-crt` in `source-revision.txt`. The files are as the run made them, `SHA256SUMS`
included.

`m11_crt_state_probe15` and `m11_wow64_crt_state_probe15`: the value of the functions that tell what a character is, for
each byte by locale and code page, for the double-byte characters 0x8100 to 0x84FF of page 932 and for the wide ones up
to U+024F. Every part ended with 0. The `_ismbb` functions answer 1, and `_ismbbblank` 64 for a tab; `_ismbcupper` and
`_ismbclower` go by the page and not by the locale; page 932's punctuation is a part of its signs, and the others are
printable alone.

What follows from it is in the decisions that name this run.
