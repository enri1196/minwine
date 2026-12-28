# C39

Run 52337483558 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/c-crt` in `source-revision.txt`. The files are as the run made them, `SHA256SUMS`
included.

`m11_shcore_probe3`, in both widths, asks what run C38 left open: the stream that `SHOpenRegStream` gives without a key,
how long a text `SHRegGetIntW` reads, the thread flags that exclude each other, the copies from a file's stream and
`IStream_Copy`, and the texts of 65535 characters and more in a stream.

`IStream_Copy` out of the program's own stream faults there because that stream has no `CopyTo`: it is the method that
Windows calls.

What follows from it is in the decisions that name this run.
