# M9 Task 46 follow-up: OpenTTD 15.3 after ws2_32, winhttp (D750)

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

## Files

- `targets/openttd/<run>/`: `metadata.json`, `result.json`,
  `runs/month/{stdout,stderr,lookup-misses}`, copied unedited from
  `target/targets-run/openttd/<run>/`.
