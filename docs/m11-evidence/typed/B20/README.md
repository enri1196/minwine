# Native run B20 of the typing work

Run 52178627304 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 48755c6fd of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.
(Run 52178594932 before it was cancelled: its test did not compile.)

Asked: how do the profile functions keep two writers apart (D1443)?

- They lock the file's bytes. While the program holds a lock on them, a write waits for its end, a shared lock
  included; a read waits for the end of an exclusive one and passes a shared one (`P-locked`, both widths).
- Another reader of the file, with a handle of its own, may open it while it is written; its reads fail with error
  33 at times, and it can find half a file.
- `m11_kernel32_edges`, both widths: all 9 parts asked hold.
