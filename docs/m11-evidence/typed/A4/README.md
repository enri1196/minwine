# Native run A4 of the typing work

Run 52152108655 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 6cde9ed5d of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.

`m11_advapi32_races` has the checks that run A3 corrected: Windows passes all 30 of them, in both widths. (The seven
of `m11_advapi32_own` are not asked of it: run A2 showed that Windows does not pass them.)

`m11_advapi32_probe` asks what was left after run A3. The programs `m11_advapi32_answers` and
`m11_wow64_advapi32_answers` compare advapi32's answers with the two probe files here, line by line.
