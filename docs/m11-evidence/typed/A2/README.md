# Native run A2 of the typing work

Run 52146788941 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 3aac9de1b of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.

It asks advapi32's questions of run A1 again (D1421), without the call that ended the probe there:
`m11_advapi32_probe` ran to its end in both widths, with the same answers but for lengths that follow the pointers'.

`m11_advapi32_races`, the self-checking test of the repairs, still said `no` where it asks for more than Windows
does, or asked in a way that Windows refuses (an ACL that is not aligned, a service given to an owner that the
program may not set). It ended by an access violation in `sid.trustee`: Windows reads the trustee twice there. The
32-bit run also had a part that took longer than its time. The checks were corrected before run A3, and those that
are stronger than Windows now have a part of their own.
