# Native run A39 of the typing work

Run 52505708775 of `m11-three-games-windows.yml`, 2026-12-29, from commit 98ac0b97 of `typed/a-nt`. It failed and
has no files: the test programs were not built. The line `// link: ntdll, advapi32` of the two security programs had a
comma, and xtask reads the libraries as words with spaces between them (`unable to find library -lntdll,`).

Commit 50c74551 repairs the line, and [A40](../A40/README.md) is the same question again.
