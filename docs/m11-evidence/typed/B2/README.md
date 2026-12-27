# Native run B2 of the typing work

Run 52146463468 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit d269825e7 of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.

The programs of run B1, corrected by it. `m11_small_edges` passes in 64 bits. The 32-bit program ends with 1818
(0x71a, `RPC_S_CALL_CANCELLED`), an exception of Windows' own `WTSUnRegisterSessionNotification`, here in the first
end of a notification. `m11_small_probe` adds names like `LPTx`, `LPT:` and `COM0`: each is taken for a port.

What follows from it is in D1442.
