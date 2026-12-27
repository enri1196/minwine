# Native run A3 of the typing work

Run 52150693778 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 2b1a3aff1 of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.

It asks what run A2 left open (D1421): the lines of `m11_advapi32_probe` after `other.trace.enable.none`. Both
programs ran to their end in both widths.

`m11_advapi32_races` said `no` to `acl.set-named` in both widths (Windows calls a header that is read while it changes
a small buffer), in the 64-bit process to `sd.build`, `acl.set-entries` (the new ACL is no valid one: the old one is
read twice) and `service.one-try` (the first call has the try before it reads its table). In the 32-bit process the
part `service` was still in `service.enumeration` after 150 seconds, and the service that it left made
`service.no-memory-under-lock` fail. Run A4 has the corrected checks.
