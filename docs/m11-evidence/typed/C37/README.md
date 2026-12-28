# C37

Run 52335025985 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/c-crt` in `source-revision.txt`. The files are as the run made them, `SHA256SUMS`
included.

`m11_shcore_probe`, in both widths, asks shcore.dll what Microsoft Learn leaves open: streams over memory, files and
registry values, texts in streams, conversions, command lines, threads and their references, scaling and the registry
helpers. Both programs ended with an access violation (0xC0000005) at their last question, which unloads shcore while a
thread that `SHCreateThreadWithHandle` made still runs. That is an answer: Windows does not keep the DLL loaded.

What follows from it is in the decisions that name this run.
