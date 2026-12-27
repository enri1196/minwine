# Native run A6 of the typing work

Run 52157531892 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 7ae8ad5a8 of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.

`m11_advapi32_races` has two checks more, `service.held-heap` and `eventlog.held-heap` (D1421). The 32-bit program
passes all 32. In the 64-bit one a thread that makes and deletes a service as fast as it can, beside two that list
the services, did not come back from its call within 150 seconds in `service.enumeration`, as in the 32-bit part of
run A3; and `service.held-heap`, half a minute later, did not end in time. Everything else passes. Run A7 has the same
checks with a pause between the calls.
