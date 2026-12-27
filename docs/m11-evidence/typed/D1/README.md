# Native run D1 of the typing work

Run 52144094260 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit c2cf391bb of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

It asks what D1480 and D1481 inferred about combase, ole32 and oleaut32. `m11_typed_com_probe` only observes:
a stream with a bad buffer, over a smaller HGLOBAL and copied onto itself; a message filter registered from
another one's `AddRef`; the references of the free-threaded marshaler's data; an enumerator's `Next` without
memory; the references a method takes on the object that aggregates its own. `m11_typed_com` and
`m11_wow64_typed_com` are the self-checking tests of D1480's repairs.

Both of those say `failures: 2` here: a stream copied onto itself does not double, and copying 3 MiB into a
clone of the stream crashes in Windows itself. A `Next` that finds no memory could not be brought about: the
heap still had some. What follows from the run is in D1481.
