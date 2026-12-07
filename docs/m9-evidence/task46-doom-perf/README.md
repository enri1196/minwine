# M9 Task 46: Chocolate Doom's timedemo performance (D741)

Runs of 2026-12-07 (UTC) on one host (`cachyos-pc`, 16 threads), from
`master` at `87415b7f` (Task 46 step 2, D738) with this change's working
tree. The case is `tests/targets/chocolate-doom/case.txt` (Chocolate Doom
3.1.1, Freedoom 0.13.0, `-timedemo demo1 -nosound -nomusic -nogui`,
`SDL_RENDER_DRIVER=software`); its end state is `timed 7117 gametics in N
realtics` and exit 255. A realtic is 1/35 s, so fewer is faster. Every
run was `cargo xtask targets run chocolate-doom` from fresh staging in
D733's owned headless sway (one 1280x800 output); minwine runs used the
release guest DLLs (`cargo xtask guest-dlls --release`; this change
touches no guest DLL). Each row is three runs and their median.

## Realtics

| Build | Runs | Median |
|---|---|---:|
| before: `87415b7f`, `--release` (a copy of the tree at that commit, its own `target/`) | 2457, 2432, 2449 | **2449** |
| D741 items 1 to 4 only (5, 6 and the frame copy switched off, see below) | 291, 292, 292 | 292 |
| all but item 7, without the frame copy | 266, 265, 264 | 265 |
| all but item 7, without item 5 (same-format copies) | 260, 257, 256 | 257 |
| all but item 7, without item 6 (flat plans) | 237, 237, 242 | 237 |
| all but item 7 | 235, 237, 235 | 235 |
| **after: D741 complete**, the release engine by default (no flag) | 220, 220, 220 | **220** |
| after, `--debug` (the debug engine) | 267, 267, 266 | 267 |
| GE-Proton 11-7 (`--engine proton`, D101), same host and day | 250, 245, 240 | 245 |

Task 45's Proton runs (`docs/m9-evidence/task45-runs/`) took 242 to 245.
The step 2 debug-engine run did not end within the case's 300 s (D738);
it now ends in 267 realtics (7.6 s).

The middle rows measure each change by switching it off in the build
before item 7, through environment variables added for these runs only
and removed afterwards (not in the committed code): the frame copy
presented under the frame's lock again; item 5 sent every SRCCOPY through
`gather` and `apply`; item 6 built a copy's plan from one `Vec` per column
and row again. With all three off, what is left are items 1 to 4 (bulk
rows, the converter, no hash map, single-pixel plans, the prepared brush
and SRCCOPY's direct row) and the 292. In order of effect: items 1 to 4
(2449 to 292), the frame copy (about 30), item 5 (about 22), item 7 (15),
item 6 (about 2).

During the work, before these rows were measured, single runs gave 280
and 283 after items 1 to 4 (with a zero-filled value buffer then), 269,
279 and 272 with item 5, 251, 252 and 252 with the frame copy, and 236,
236 and 236 with item 6.

Per-run lines: `doom-runs.tsv` (label, realtics, verdict, run). Copied
runs (`metadata.json`, `result.json`, the run's `stdout` and `stderr`,
unedited) are under `targets/chocolate-doom/`: the before runs
`20261207T131248Z`, `…131400Z`, `…131511Z`; the after runs
`20261207T132354Z`, `…132446Z`, `…132454Z`; the debug runs
`20261207T132730Z`, `…132742Z`, `…132752Z`; the Proton runs
`20261207T131627Z`, `…131640Z`, `…131652Z`. The switched-off rows were
not copied.

## Where the time went

Profiles of the guest's main thread (`guest-main`) with `perf record -e
cycles:u --call-graph dwarf --user-callchain -p <minwine>`, attached for
5 to 15 s during the demo. Percentages are of that thread's samples.

Before (`87415b7f`, release):

| Symbol | Share |
|---|---:|
| `gdi::blit::gather` | 63.7% |
| `gdi::blit::apply` | 12.2% |
| `gdi::format::read_row` | 7.3% |
| `gdi::format::write_row` | 5.5% |
| guest code (SDL2's scaling blit, the game) | 7.1% |
| libc (`memcpy`, `malloc`/`free`) | 3.6% |

Each frame is one BitBlt (SRCCOPY) of the 1280x800 32 bpp DIB section SDL
draws into, from a memory DC to the window's DC, about 4 MB. `gather`
looked each source pixel's row up in a `HashMap` and converted it alone;
`apply` evaluated the ROP and a brush value per pixel; both unpacked and
packed rows pixel by pixel, and the plan held a `Vec` per column and row.
The process's other samples (44% of them) were the platform owner thread
and llvmpipe's threads presenting, off the guest's path.

After items 1 to 4 the main thread was 70% guest code, 23% libc
(`memcpy`, `memset` of the value buffer, `malloc`/`free`) and 7% minwine,
and was idle 7% of the time, waiting for the frame's lock while the owner
presented. After the frame copy it was busy 94% of the time; after items
5 and 6, `malloc`/`free` were gone.

After (D741 complete, release):

| Symbol | Share |
|---|---:|
| guest code | 89.0% |
| `minwine_guest_copy` (the frame read out of guest memory once) | 9.6% |
| everything else of minwine and libc | under 1.5% |

## Benchmarks (`tests/bench`, D741's `gdi-*` workloads)

`cargo xtask bench --engines minwine,wine,proton --samples 10 gdi-bitblt
gdi-stretchdib-8bpp`, 5 warmups and 10 samples per engine, run
`1796649984827263853-394997` (`bench/1796649984827263853-394997/`:
`report.md`, `summary.tsv`, `samples.tsv`, `metadata.txt`). Wine is the
installed znver4 build (11.23), Proton the pinned GE-Proton 11-7.

| Workload | minwine before | minwine after | Wine | Proton |
|---|---:|---:|---:|---:|
| `gdi-bitblt`, ns per operation | 27,286,058 | 38,676 | 18,375 | 18,427 |
| `gdi-stretchdib-8bpp`, ns per operation | 23,414,100 | 91,550 | 78,156 | 77,155 |

The before column is `87415b7f`'s release engine on the same programs,
three runs interleaved with the after engine
(`bench/base-vs-new.txt`, QPC ticks of 100 ns for 2,000 operations; the
medians 54,572,116 and 46,828,200 ticks). `gdi-bitblt` copies between two
DIB sections in guest memory, so it reads the source out of guest memory
and writes it back: two copies where Wine makes one (D741, "Ruled out").

## Files

- `doom-runs.tsv`: every timed run above.
- `targets/chocolate-doom/<run>/`: `metadata.json`, `result.json`,
  `runs/timedemo/{stdout,stderr}`.
- `bench/1796649984827263853-394997/`: the benchmark run.
- `bench/base-vs-new.txt`: the before engine against the after one.
