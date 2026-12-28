# Native run D8 of the typing work

Run 52176027887 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 49ec9dcfb of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

`m11_typed_ole32` once more, after what D7 answered: does Windows pass every check that is left for it? It does, in
both widths (exit code 0). The lines `observe <check>: no` are the checks that are asked of minwine alone (D1486).
