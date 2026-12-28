# Native run B24 of the typing work

Run 52256615516 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit b8b4c645e of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.
(Run 52256548133 before it was cancelled: its test did not compile.)

Asked: does `m11_kernel32_edges` hold after the review of kernel32's typed form (D1443)?

- All 13 parts asked hold, in both widths. `B-damaged` asks for the errors of run B23 now.
- `GlobalGetAtomNameA` of a name that does not fit in a UTF-8 process: 0, error 234, the whole characters that fit.
- `U-both`, two threads that change one update, is minwine's own and holds there too.
