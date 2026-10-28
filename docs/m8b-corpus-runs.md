# M8b corpus run descriptions (proposal for Task 05)

Status: **proposed, not approved.** D112 approved the matrix, schema and
policies, but required the exact argument vectors and fixture bytes to be
written down and approved before any golden is recorded (Task 05). This file is
that proposal. Once the user approves it, a decision entry records the approval,
the fixtures are committed under `tests/conformance/corpus-*/`, and goldens are
recorded with `cargo xtask oracle corpus-<name>`.

## How this was checked

Each vector was run from a scratch copy under the pinned oracle Wine
(`wine-11.20`, the installed `cachyos-extra-znver4` build), with the oracle's
environment (`WINEDEBUG=-all`, `LANG=C.UTF-8`, `TZ=UTC`, Vulkan disabled), twice
from fresh work trees. Every vector exited the same way and produced identical
stdout, stderr and work trees on both passes. The research tree is
`target/m8b/research/` (not committed). These runs are research only: no golden
was recorded from them.

Two adjustments came out of that research:

- `sqlite3`: double-quoted strings are rejected by this SQLite build; the script
  uses single quotes.
- `rg`: without `--sort path` the order of files varied, so the sort is explicit.

## Conventions

- Fixtures are declared with `input = <fixture> <work path>`. Every fixture is
  copied into the work directory, so it is part of the compared work tree.
- App companions are declared with `files = ...` and copied to `C:\app` at their
  relative paths. Nothing else is copied.
- `arg` lines are literal; no argument contains a space, quote or backslash
  except where noted.
- Default comparison: exit, stdout, stderr, full work tree. No case declares
  a different `compare` list.
- Default `timeout-seconds` (60) unless noted.
- No case uses `oracle = no`; all are oracle-recorded.
- No case is excluded (no `needs=`). The matrix is complete as proposed.

## Cases

Source for every case: `corpus`. Each case directory holds `case.txt` and its
fixtures. `since = M8` for every case (they are M8b work). The `exe` is the
manifest name.

| Case | Program (manifest name) | App companions (`files`) | Fixtures (`input`) | Arguments (`arg`) | stdin |
|---|---|---|---|---|---|
| corpus-rg | `rg.exe` | — | `a.txt`, `b.txt` | `--no-config`, `--color never`, `--line-number`, `--sort path`, `--fixed-strings`, `needle`, `a.txt`, `b.txt` | none |
| corpus-fd | `fd.exe` | — | `a.txt`, `b.txt` | `--threads 1`, `--no-ignore`, `--color never`, `--type f` | none |
| corpus-hexyl | `hexyl.exe` | — | `data.bin` | `--color never`, `data.bin` | none |
| corpus-sqlite3 | `sqlite3.exe` | — | none | `:memory:` | `script.sql` |
| corpus-jq | `jq-windows-amd64.exe` | — | `in.json` | `-c`, `-S`, `.`, `in.json` | none |
| corpus-zstd | `zstd.exe` | — | `payload.txt.zst` | `-d`, `-q`, `-f`, `payload.txt.zst`, `-o`, `out.txt` | none |
| corpus-xz | `xz.exe` | — | `payload.txt.xz` | `-d`, `-k`, `-q`, `payload.txt.xz` | none |
| corpus-gojq | `gojq.exe` | — | none | `-n`, `-c`, `[range(5)] \| map(. * 2)` | none |
| corpus-7za | `7za.exe` | — | `payload.7z` | `x`, `-y`, `-bd`, `-bso0`, `-bsp0`, `payload.7z`, `-oout` | none |
| corpus-lua54 | `lua54.exe` | `lua54.dll` | `script.lua` | `script.lua` | none |
| corpus-busybox | `busybox64u.exe` | — | `data.bin` | `wc`, `-lwc`, `data.bin` | none |
| corpus-curl | `curl.exe` | — | `data.txt` | `-q`, `-s`, `-o`, `out.txt`, `file:///C:/work/data.txt` | none |
| corpus-bat | `bat.exe` | — | `data.txt` | `--color never`, `--paging never`, `--plain`, `--no-config`, `data.txt` | none |
| corpus-b3sum | `b3sum.exe` | — | `data.bin` | `data.bin` | none |
| corpus-lz4 | `lz4.exe` | — | `payload.txt.lz4` | `-d`, `-q`, `payload.txt.lz4`, `out.txt` | none |
| corpus-nasm | `nasm.exe` | — | `src.asm` | `-f`, `bin`, `-o`, `out.bin`, `src.asm` | none |
| corpus-ninja | `ninja.exe` | — | `build.ninja` | `-f`, `build.ninja`, `-t`, `targets`, `all` | none |
| corpus-glslang | `glslang.exe` | — | `shader.vert` | `-V`, `-o`, `out.spv`, `shader.vert` | none |
| corpus-python | `python/python.exe` | `python/python313.dll`, `python/vcruntime140.dll`, `python/vcruntime140_1.dll`, `python/python313.zip`, `python/python313._pth` | `script.py` | `-I`, `-S`, `script.py` | none |

Expected results under the oracle (all exit 0 on both research passes):

- Output shapes checked: rg prints `a.txt:2:needle here` and `b.txt:3:needle
  again`; sqlite3 prints `1|one` and `2|two`; jq prints the sorted object;
  gojq prints `[0,2,4,6,8]`; lua54 prints `lua ok	3	ababab`; busybox prints the
  `wc` counts; b3sum prints the BLAKE3 hash of `data.bin`; ninja prints
  `out.txt: cp`; python prints `py 3 ['a', 'b']`.
- zstd, xz, lz4, 7za and glslang write files and print nothing on stdout; their
  output files are checked through the work tree.
- curl reads `file:///C:/work/data.txt`, which is the work directory mapped to
  `C:\work` by the harness. The research check used the same mapping and both
  passes wrote `hello minwine`.

## Fixtures

Each fixture is committed under its case directory with its SHA-256. Generators
are recorded so a fixture can be regenerated and checked.

| Fixture | Bytes | SHA-256 | Generator |
|---|---:|---|---|
| `a.txt` | 29 | `4abf634568eca7ad2c7c071b858bb2c68b4b4403e6f09f161b7bf01261de0ae8` | hand-written: `alpha beta`, `needle here`, `gamma` |
| `b.txt` | 32 | `015591e5eddac6e07c6db6009480bcd5a89ff3440dc198373418ffa14cd39f30` | hand-written: `delta`, `NEEDLE upper`, `needle again` |
| `data.bin` | 64 | `fdeab9acf3710362bd2658cdc9a29e8f9c757fcf9811603a8c447cd1d9151108` | bytes 0 to 63: `bytes(range(64))` |
| `in.json` | 32 | `7a67555cf4d36ce7cad35b15f6047ea87c3bb3dbb9730b0db46bdfd93ca670b1` | hand-written |
| `script.sql` | 92 | `47bfc51312fecb216d53ee7c16fd22072e7f2293fb07f9f64c6e6db48228f822` | hand-written, single-quoted strings |
| `data.txt` | 14 | `16f1aad5be9b5428ddf2dab4f5832d0369678955a53fd84abadef8df72775dbd` | hand-written: `hello minwine` |
| `payload.txt` | 1080 | `943e801c691940b4064dcc1695ab338726162b692706fe6be8c8f7776e82df7a` | 40 lines `minwine corpus payload %03d` (python3) |
| `payload.txt.zst` | 137 | `dc14240537b50d15cfac7d333ec295839add88b001bc9714a925bec1e1fb6eb7` | zstd 1.5.7: `zstd -q -f -o payload.txt.zst payload.txt` |
| `payload.txt.xz` | 188 | `3a1475584236c2cd7d0d499dce7d3e1e86c8293695a6e6b9eb93f21258b4ecc8` | xz 5.8.4: `xz -q -f -k -c payload.txt > payload.txt.xz` |
| `payload.txt.lz4` | 247 | `90780d248751f2c5f10842cda9a5b9f2a195b9382375eeb18140d61de9845b1b` | lz4 1.10.0: `lz4 -q -f payload.txt payload.txt.lz4` |
| `payload.7z` | 251 | `3ab17ca1f091324f6ae25be60231ed2d9e529371eeea43249e1f91cd2f93ba55` | created once by the corpus `7za.exe` 26.05: `a payload.txt`; not regenerated, archive bytes depend on timestamps |
| `script.lua` | 105 | `c836819cc966b84cec2bfecd139788880826ae00aa78969c3dc30896e69bf6f7` | hand-written |
| `script.py` | 103 | `b0ae54d8039e2ad6d29e87801d66b00d9c9de2cef36a23d378e1e9d54997e6d8` | hand-written |
| `src.asm` | 23 | `a762e2da25567adaeaf9f280a4ef515989ed5dca9608b47deb2654547c0aca9d` | hand-written |
| `build.ninja` | 57 | `17723db164c49d77dc8ded3e5e17ce55ebfb68a61211484c74a21dce34e1d641` | hand-written |
| `shader.vert` | 54 | `8907615fb0fbce20059a9c98628eaf9e589c5db31dfc88c680f1a88bf859c342` | hand-written |
| `in.txt` | 8 | `d4e4877bac978b7952f0d544fc52ebff5411d351d129f1f056fa43f11da9af2b` | hand-written: `payload` |

Every fixture is committed byte for byte as hashed above; the hashes were computed
from the research copies, which are the files to commit.

## Determinism

- The compressed fixtures were produced once with the recorded tool versions;
  the committed bytes are the fixtures, and the generator is documentation.
- `out.spv` (glslang) and the `wc`/`b3sum`/`hexyl` outputs were identical across
  the two research passes. A compiler artifact still needs the plan's explicit
  check: the golden is recorded twice from fresh fixtures before it is accepted.
- No output contains a host path. The research runs showed host paths only in
  diagnostics such as `Z:\...` in the help text, which no case prints.

## Open items for the approver

- Whether the glslang `out.spv` artifact should be compared byte for byte (the
  proposal does so) or only its exit and stdout.
- Whether to keep `sqlite3 :memory:` (no database file, the proposal) instead of a
  disposable file on disk.
- The python case uses the explicit companion list above. The research copied the
  whole bundle; the case must run with the explicit list only.
