# Native run C9 of the typing work

Run 52159396118 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 7b544e9b2 of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

`m11_os_twins`, minwine's own case of ucrtbase's OS-mode twins, to learn which of its nine failing lines Windows
holds. A failed run: the program ends there with 0xC0000005 before it writes anything, so it answers nothing. C10
asks with a program made for it.
