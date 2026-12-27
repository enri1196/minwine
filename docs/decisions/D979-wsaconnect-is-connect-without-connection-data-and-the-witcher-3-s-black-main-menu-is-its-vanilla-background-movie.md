# D979. WSAConnect is connect for a socket without connection data or quality of service; The Witcher 3's black main menu is its vanilla background movie, not D949

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** D983, D1441
- **Superseded by:** —

ws2_32.dll exports `WSAConnect` at ordinal 46. A call without caller
data and without a flow specification is `connect`: the same address
checks, the same gateway request, the same errors, and `0` on success,
with the callee data's `len` set to 0 when the caller passes one.
Caller data of a nonzero length fails with `WSAEPROTONOSUPPORT` and a
flow specification (`lpSQOS` or `lpGQOS`) with `WSAEOPNOTSUPP`. This
decision also records that The Witcher 3's black main menu under minwine
is not caused by D949 (commit 492e699b); its cause is still open
("Open").

## Why WSAConnect

Every run of The Witcher 3 through Steam on 2026-12-18 ended with
"ws2_32.dll!WSAConnect is not implemented: terminating with
STATUS_NOT_IMPLEMENTED" in the run's minwine log
(`compatdata/292030/minwine/logs`, four runs between 13:50 and 16:31;
one of them ended 16 s after start). Headless runs without `--steam` do
not reach the call, so the game's own use of it is not observed here;
the import comes from the Steam-connected path.

What is observed: the conformance case `m9_winsock` connects with
`WSAConnect` to a closed port (`SOCKET_ERROR`, `WSAECONNREFUSED`) and to
a listener (0, and `accept` returns the socket), as it does for
`connect`. What is inferred from Microsoft Learn's `WSAConnect` page, not
observed on Windows: the two refusals above and the callee data's `len`
of 0 (TCP carries no connect data, so nothing comes back). The ordinal
46 is inferred from the neighbouring Windows ordinals 45
(`WSACloseEvent`) and 50 of the D749 table. A native run of the case can
settle both; none was made for this decision.

## The black main menu

The main menu's background is a CRI USM movie from
`content/content0/bundles/movies.bundle`. The engine picks one of three
per start, with or without saves:

- `movies\gui\menus\main_menu_ep1.usm` (Hearts of Stone: 2264x1274,
  `mpeg_codec` 1, six-channel audio);
- `movies\gui\menus\main_menu_ep2.usm` (Blood and Wine: 1920x1080,
  `mpeg_codec` 0, no audio, 29.97 frames a second);
- `movies\gui\menus\mainmenu.usm` (the base game: 1920x1080,
  `mpeg_codec` 1, no audio, 696 frames at 30 a second, 85 MB).

Which one plays was read from the page cache: before each run the three
byte ranges of the bundle were dropped (`posix_fadvise` `DONTNEED`), and
66 s later `mincore` showed which range had been read. Under minwine
(package build 18, nested sway, the user's 43 saves copied into a
private prefix), every run that played `mainmenu.usm` was black behind
the menu (frame mean 0.0044, the menu text only): 7 of 7 runs, with fast synchronization on
and off (`MINWINE_FAST_SYNC=0`) and with two anti-aliasing settings.
Every run that played `main_menu_ep1.usm` or `main_menu_ep2.usm`
rendered (frame mean 0.107 to 0.114), 21 of 21; three of them, with
`MINWINE_IO_URING=off`, showed the menu later than the others. No run
with the ring off drew `mainmenu.usm`. The black runs read 79% to 88% of
`mainmenu.usm` (16,408 to 18,328 of 20,815 pages) in the 40 s of menu,
so the movie is being streamed.

Under Wine as the oracle (GE-Proton11-6's wine on a prefix of its own,
cut off from Steam), `mainmenu.usm` rendered in 4 of 4 runs that played
it, including 3 runs with minwine's own `d3d12.dll`, `d3d12core.dll`
and `dxgi.dll` copied into the prefix. The graphics DLLs are therefore
not the cause; the difference is in minwine's own Windows layer.

D949 (commit 492e699b) is refuted as the cause: package build 14
(ae5448c2), which predates it, shows the same black menu. Runs without
saves that rendered on 2026-12-18 and 2026-12-19 all played the ep1 or
ep2 movie. The black frames of 2026-12-18 that looked like a regression
were the runs that drew `mainmenu.usm`; the earlier rendered menu of
2026-12-10 matches a start that drew ep1 or ep2. Uninitialized video
memory (RADV `zerovram`, video memory filled with NaN patterns), CPU
load, focus changes and display mode changes did not change the outcome.

With a save, CONTINUE loads the game and the world renders behind it
(run `save1`: black menu, then Velen at frame mean 0.25), so the defect
is confined to the menu movie.

## Open

Why `mainmenu.usm` decodes or presents black under minwine is not
found. The game log, the minwine log and the lookup-miss log (D745) are
the same for black and rendered runs. What differs from the two movies
that work: `mpeg_codec` 1 without an audio track (the movie's clock is
the system clock, not an audio stream) and a 1080-line picture with
that codec. A next step is a trace of the movie's decoder threads in a
run that draws `mainmenu.usm`: waits, timers and the time sources it
reads (D425's wait trace, `MINWINE_TRACE_WAITS`), against the same
under the oracle.

## Rules out

- Treating D949's video work as the cause of the black menu, or
  reverting it for this.
- A success stub for `WSAConnect` (invariant 5): it is the real connect.
- Accepting connect data or a quality-of-service request silently.

## Files

- `guest-dlls/ws2_32/src/sock.rs` (`WSAConnect`),
  `guest-dlls/ws2_32/src/lib.rs`, `guest-dlls/ws2_32/exports.def`;
- `tests/guest-progs/m9_winsock.c` (`connects`), case `m9_winsock`;
- `api/status.txt`, `docs/m9-scope-rules.tsv` (rule `m11-wsaconnect`),
  `docs/status.md`.
