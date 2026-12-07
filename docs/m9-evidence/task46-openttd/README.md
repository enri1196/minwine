# M9 Task 46 follow-up: OpenTTD 15.3 after ws2_32, winhttp (D750, D751)

The user's decision of 2026-12-07: a full WinHTTP implementation of the
twelve functions OpenTTD 15.3 imports, real HTTP and HTTPS, built on
established crates. The same day the user chose hyper 1.x on minwine's
own io_uring reactor (no tokio runtime) over a blocking client. Recorded
as D750 (`docs/decisions/D750-m9-task-46-winhttp-over-hyper-and-rustls-on-the-io-uring-reactor-amends-d735.md`).

## Crates (D750 item 1, `docs/dependencies.md` §1g)

| role | chosen | rejected, and why |
|---|---|---|
| HTTP/1.1 client | hyper 1.13.1 (`client`, `http1`), its runtime traits implemented on the reactor | ureq 3.6.0 (its own blocking `std::net` transport outside the reactor; the user's call); hyper-util with a tokio runtime and hyper-rustls (a second runtime, against D218); tokio-uring, monoio, compio (a ring per thread) |
| TLS | rustls 0.23.48 through its sans-I/O `ClientConnection` | native-tls (OpenSSL at run time) |
| crypto provider | aws-lc-rs 1.19.0 (rustls' default; post-quantum hybrid key exchange) | ring 0.17.14: lighter (8 MB source against 68 MB), but rustls 0.23.48 deprecates its provider ("no support for post-quantum algorithms"); rustls-rustcrypto (alpha) |
| trust roots | the host's CA bundle (rustls-native-certs 0.8.5) plus the prefix's machine root store (D739) | webpki-roots (compiled in, ages with the binary) |
| test certificates | rcgen 0.14.12 (dev only) | — |

Build needs: aws-lc-sys needs only a C compiler on x86_64 Linux. A clean
build in a scratch project with `PATH` holding only `cc`, `gcc`, `as`,
`ar`, `ld` and basic shell tools (no CMake, NASM, Perl, Go or Python)
succeeded on 2026-12-07 (16 s of CPU in debug). hyper requires tokio with
its `sync` feature alone (`tokio` 1.54.1, no runtime, no I/O driver, no
timer): the only tokio in the build.

## Does OpenTTD 15.3 reach the network?

From the source at the `15.3` tag (`src/network/core/http_winhttp.cpp`,
`network.cpp`, `network_survey.cpp`, `network_content.cpp`):
- At start, `NetworkHTTPInitialize` calls `WinHttpOpen` (default proxy,
  `WINHTTP_FLAG_ASYNC`), `WinHttpSetStatusCallback` (all notifications)
  and `WinHttpSetTimeouts` (10 s each). None of these touches the network.
- The only HTTP requests are the survey (`NetworkSurveyHandler::Transmit`,
  when a game is left or the game exits, and only with
  `network.participate_survey = yes`; the default `ask` sends nothing)
  and BaNaNaS content (`network_content.cpp`, only from the content GUI).
- The scripted run loads `fixture.sav`, runs one month and quits from the
  console: no request.

The case stays offline in two ways (D750 item 14): `private.cfg`, staged
beside `openttd.cfg`, sets `participate_survey = no`; and `cargo xtask
targets run` gives the minwine engine `http_proxy`, `https_proxy`,
`HTTP_PROXY` and `HTTPS_PROXY` = `http://127.0.0.1:9` with empty
`no_proxy`/`NO_PROXY` (each run's `metadata.json`, `commands[0].env_set`),
so any WinHTTP request with the default proxy fails on the machine.

## Rounds

| round | run | build | stop | verdict |
|---|---|---|---|---|
| 0 | `20261207T181617Z-minwine` | before this slice (merged ws2_32) | `winhttp.dll!WinHttpOpen is not implemented` (absent DLL) after the window opened | fail |
| 1 | `20261207T190310Z-minwine` | winhttp.dll (D750) | `usp10.dll!ScriptItemize is not implemented` (absent DLL) | fail |
| 1 again | `20261207T191516Z-minwine` | the final build of this slice (after the D688 lint fix) | the same: `usp10.dll!ScriptItemize` | fail |

`WinHttpOpen`, `WinHttpSetStatusCallback` and `WinHttpSetTimeouts` now
pass; OpenTTD reaches its first text layout. The lookup-miss logs
(`runs/month/lookup-misses`) are the same in all three runs: eleven
`GetProcAddress` probes OpenTTD and its libraries make at start
(`kernelbase.dll!CompareStringEx`, `EnumSystemLocalesEx`,
`GetDateFormatEx`, `GetTimeFormatEx`, `GetUserDefaultLocaleName`,
`IsValidLocaleName`, `LCIDToLocaleName`, `LocaleNameToLCID`,
`kernel32.dll!CompareStringEx`, `gdi32.dll!GetFontResourceInfoW`,
`combase.dll!RoGetActivationFactory`), none of them a stop.

## The next stop needs a decision

`usp10.dll` (Uniscribe) is an absent DLL (D735). OpenTTD 15.3 imports
seven of its functions: `ScriptItemize`, `ScriptFreeCache`,
`ScriptLayout`, `ScriptShape`, `ScriptPlace`, `ScriptGetLogicalWidths`
and `ScriptBreak` (`llvm-readobj --coff-imports`). It calls them from
`UniscribeParagraphLayoutFactory` (`src/os/windows/string_uniscribe.cpp`)
for every string drawn in a TrueType font; it skips Uniscribe only for its
built-in sprite fonts. OpenTTD 15.3 uses its default TrueType font unless
`[misc] prefer_sprite_font = true` (`misc_settings.ini`,
`GetFontCacheFontName`). Two ways on, both the user's call (a new DLL, or
a change to what the target exercises):
1. implement those seven Uniscribe functions (for instance over
   cosmic-text's harfrust shaping, already pinned for `crates/text`);
2. set `prefer_sprite_font = true` in the case's `openttd.cfg`, so the run
   draws with the sprite font and never calls usp10.

The loop stopped here (the brief: stop on another new DLL or subsystem).
Because OpenTTD does not pass, the repeat runs and the rechecks of
Notepad++, SumatraPDF and Chocolate Doom were not run.

## Tests of this slice

- `cargo test -p http-client`: 12 tests against loopback servers started
  in the test (plain GET with repeated headers, chunked, a 1 MB body read
  in pieces, POST with extra headers, a followed redirect and a redirect
  loop, a receive timeout, a refused connection, garbage, phases and a
  cancel, HTTPS with a test CA, unknown issuer, name mismatch, expired
  certificate, TLS against a plain server, a proxy with absolute-form
  requests and a `CONNECT` tunnel, proxy rules, URL joins and request
  targets).
- `cargo test -p nt-layer m9_http`: 3 tests (bad arguments and ids, a GET
  through the decoder, a refused connection and a cancel).
- `cargo test -p runtime a_one_shot_sleep...`: the reactor's
  `sleep_once` expires with `-ETIME` and `remove_poll` cancels it.
- `cargo test -p inet`: WinHttpCrackUrl's rules and the header lookups.
- `cargo xtask conformance t46_winhttp` (`--repeat 3` ok): the guest case
  against its own loopback server. Its observe lines under minwine:
  `crack.size_error 87`, `redirect.callbacks 1`, `tls_plain.error 12175`,
  `async.loop_redirect_callbacks 0`.

## D751: WinHTTP fully asynchronous (2026-12-07)

The user's decision of 2026-12-07, recorded as D751
(`docs/decisions/D751-m9-task-46-winhttp-fully-asynchronous-requests-as-reactor-futures-amends-d750.md`,
amends D750): make WinHTTP fully asynchronous; tokio's `sync` feature,
which hyper 1.x requires, is accepted.

The model:
- **Futures on the reactor.** Every operation (send, receive, available,
  read) is a future on one executor per process
  (`http_client::rt::Exec`). A woken task goes on a ready queue; one job
  posted to the io_uring reactor (`Executor::post`, a new command run on
  the reactor's thread before its next `io_uring_enter`) polls the ready
  tasks there. Sockets wait on one-shot `POLL_ADD`s, timers on
  `IORING_OP_TIMEOUT`s (D750's readiness model, kept); hyper's connection
  tasks are spawned onto the same executor. TLS crypto runs inline; the
  session's rustls configuration (the host CA bundle) is built before the
  future starts, on the submitting thread off the NT-layer lock. DNS is
  glibc's on a short-lived thread; an IP literal needs none.
- **One completion queue per process** in the NT layer, signalled through
  an auto-reset NT event winhttp.dll registers (`QUEUE`, op 12) and read
  with `DRAIN` (op 13).
- **One callback thread per process** in winhttp.dll, made at the first
  asynchronous operation (so OpenTTD's offline run, which opens an
  asynchronous session and sends nothing, gets none), waits on the event,
  drains and calls the status callbacks in each request's order.
- **Synchronous requests** submit the same way and wait for their own
  completion inside the call.
- **Closing** drops the request's future (its socket and polls go), waits
  for a callback running on the handle, delivers `REQUEST_ERROR`
  (`OPERATION_CANCELLED`) for an operation in flight, then
  `HANDLE_CLOSING`. Process exit drops every future.

No thread per request, host or guest. The proof, from the tests below:
- `cargo test -p runtime http::many -- --nocapture`, the real io_uring
  reactor through the gateway and `MinwineHttp`, 64 asynchronous requests
  of 20000 bytes each in flight at once against a loopback server (three
  runs, the same numbers each time):
  `64 requests, tasks polled on 1 thread(s), most tasks alive 192, polls
  832 posts 5 refused 0 lookup threads 0`. Every future was polled on one
  thread, the reactor's; no work waited for a turn on a guest thread; no
  thread was made for a lookup; 192 tasks (each request's operation, its
  connection, its sender) were alive at once. After the 64 `CLOSE`s no
  task and no reactor poll is left.
- `t46_winhttp`'s new section: 64 asynchronous requests to the case's own
  server, which holds every answer until the 64th `SENDREQUEST_COMPLETE`:
  the first 64 callbacks are the sends, each request's callbacks keep
  their order, every callback of all 64 requests runs on one thread, not
  the main thread, and it is the same thread as the first asynchronous
  section's (one callback thread per process).

### OpenTTD recheck

| round | run | build | stop | verdict |
|---|---|---|---|---|
| 2 | `20261207T195646Z-minwine` | D751 (`cargo xtask guest-dlls --release`, then `cargo xtask targets run openttd --engine minwine`) | the same: `usp10.dll!ScriptItemize is not implemented` | fail |

The lookup-miss log is the same eleven lines as rounds 1 and 1 again (only
the pid differs). The run stays offline: `private.cfg` is staged and the
engine's `http_proxy`, `https_proxy`, `HTTP_PROXY`, `HTTPS_PROXY` are
`http://127.0.0.1:9` with empty `no_proxy`/`NO_PROXY`
(`metadata.json`, `commands[0].env_set`).

### Tests of D751

- `cargo test -p http-client`: 18 tests, the 12 above adapted (each
  operation a task on a one-thread test reactor), and 6 new: 64
  concurrent requests polled on one thread with no lookup thread, a name
  lookup on a short-lived thread, a read cancelled mid-body (the server
  sees the close, no task left), timeouts armed on the reactor, no reactor
  (the waiter takes turns), shutdown with requests in flight.
- `cargo test -p nt-layer m9_http`: 6 tests, the 3 above adapted, and 3
  new without a reactor: two asynchronous requests interleaved through
  `QUEUE`/`DRAIN` with each one's completions in order and the busy rule;
  `CLOSE` discarding a queued completion and a short `DRAIN` keeping one;
  `NtTerminateProcess` with requests in flight leaving no request, task or
  connection.
- `cargo test -p runtime`: `a_posted_job_runs_on_the_reactor_thread`, and
  in `io::tests::http` on the real reactor: the 64 requests above, a
  receive timeout on a reactor timer (200 ms, nothing refused), `CLOSE`
  mid-body (the connection closes, no task and no poll left), and the
  process's exit with four requests mid-body (every future dropped, every
  connection closed, no poll left).
- `cargo xtask conformance t46_winhttp` (`--repeat 3` ok): the new
  sections pass; the observe lines are unchanged.

## Round 3: usp10 (D752, 2026-12-07)

The seven Uniscribe functions (D752) on master after D751: `cargo xtask
guest-dlls --release`, then `cargo xtask targets run openttd --engine
minwine` (the release engine, `metadata.json` `commands[0].argv`), on a
headless sway the runner started, null audio.

| round | run | build | stop | verdict |
|---|---|---|---|---|
| 3 | `20261207T215433Z-minwine` | D752 (revision `82e3393`) | no fail-closed stop: the "Missing graphics" window, waiting for a click, until the 300 s timeout | fail |
| 3 again | `20261207T220306Z-minwine` | the same | the same | fail |

`usp10.dll` no longer stops the run: OpenTTD lays out and draws its text
through ScriptItemize, ScriptShape, ScriptPlace and the others
(`round3-missing-graphics.png`, taken from the runner's sway with `grim`
during the second run). No usp10 limit is logged; the lookup-miss log is
the same eleven lines as rounds 1 and 2.

The window says no graphics base set was found. A diagnostic run under
`strace` (the same command, its own headless sway) shows why: OpenTTD
looks for `openttd.cfg` and `private.cfg` in
`openttd-15.3-windows-win64\` (ENOENT) and searches `baseset\` only there
and in that folder's `content_download\`, never in the app directory
where the case stages OpenGFX. `minwine run` without `--work-dir` makes
the exe's directory the guest's current directory
(`crates/cli/src/main.rs`, `current_directory`), and the runner starts the
engine with the host's working directory set to the app directory but no
`--work-dir`; OpenTTD 15.3 takes the folder of `-c openttd.cfg`, resolved
against the guest's current directory, as its working and personal
directory. Under Proton the host's working directory is the guest's, so
the case was written for that. Earlier rounds stopped at the first text
drawn, which was this same window.

Diagnostic only (the case and the runner are unchanged): the same
command with `--work-dir <app>` added, so that `C:\work\` is the app
directory and the current directory, passes every check of the case:
`openttd-end.log` equals `expected-end.log` byte for byte, `save/end.sav`
starts with `OTTX`, exit 0, in about 90 s, with the game's text drawn
through usp10 (`round3-work-dir-diagnostic.png`, 14 January 1950). Which
fix to take (the runner passing `--work-dir` for the minwine engine, the
CLI defaulting the guest's current directory to the host's, or the case
naming its files otherwise) changes what every target exercises: the
user's call.

## Files

- `targets/openttd/<run>/`: `metadata.json`, `result.json`,
  `runs/month/{stdout,stderr,lookup-misses}`, copied unedited from
  `target/targets-run/openttd/<run>/`.
- `round3-missing-graphics.png`, `round3-work-dir-diagnostic.png`: the
  round 3 screenshots (headless sway's output, 1280x800, `grim`).
