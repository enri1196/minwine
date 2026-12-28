# Native run B34 of the typing work

Run 52351914403 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit of `typed/b-kernel` (a802d4bdc). The files are as the run made them,
`SHA256SUMS` included. Every part that is asked of Windows holds, in both widths.

Asked: what run B33 left open of the registry and the files, and the texts and locales in parts small enough for the
runner's 30 seconds.

- `RegCopyTreeW` copies only between two keys of one class, whose case does not count; no class is a class of its own.
  Otherwise it is error 87 and nothing is made. A key that is made with a class gives it to the keys above it that are made
  too.
- A name that ends in a backslash is never a new file: a folder's is error 3 whatever is asked, a file's is 267, and one
  that nothing has is 2 for `OPEN_EXISTING` and `TRUNCATE_EXISTING`, else 267, with no file made.
- `T-lstr`, `T-pages`, `T-types`, `T-map`, `T-sort`, `T-locale`, `T-formats` and `T-units` print what the functions for
  texts and locales answer: every unit of the case tables, which characters the pages 1252, 437, 20127 and 28591 replace by
  one that looks like them, the sort keys for each flag. They are read when that part of kernelbase is converted.
