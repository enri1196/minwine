# D835. M11: wininet.dll's HTTP client over MinwineHttp, and five more winhttp.dll functions (amends D737, D750)

- **Status:** active
- **Recorded:** 2026-12-12
- **Milestone:** M11
- **Amended by:** D1417
- **Superseded by:** —

**Decision.** wininet.dll (`guest-dlls/wininet`) gains a synchronous HTTP
and HTTPS client: the eleven W functions The Last of Us Part I imports
(`InternetOpenW`, `InternetConnectW`, `HttpOpenRequestW`,
`HttpAddRequestHeadersW`, `HttpSendRequestW`, `HttpQueryInfoW`,
`InternetReadFile`, `InternetSetOptionW`, `InternetCloseHandle`,
`InternetCreateUrlW`, `InternetTimeToSystemTimeW`) and the A forms Hogwarts
Legacy imports (`InternetOpenA`, `InternetConnectA`, `HttpOpenRequestA`,
`HttpSendRequestA`, `HttpQueryInfoA`, `InternetQueryOptionA`,
`InternetSetOptionA`). It is a thin guest layer over the HTTP stack D750
built: the host crate `crates/http` (hyper and rustls on the io_uring
reactor) reached through the minwine-private syscall 158 `MinwineHttp`,
exactly as winhttp.dll reaches it. wininet adds no HTTP parsing, no TLS,
no connection or request state machine, no dependency and no second
syscall. The one host extension is a per-request redirect policy, carried
by a new `MinwineHttp` operation 14 `SET_REDIRECTS` (item 2). winhttp.dll
gains `WinHttpAddRequestHeaders`, `WinHttpSetOption`,
`WinHttpCheckPlatform`, `WinHttpGetDefaultProxyConfiguration` and
`WinHttpGetIEProxyConfigForCurrentUser`, which Hogwarts Legacy and God of
War Ragnarok import (item 10).

## Context

The Last of Us Part I stops at its first wininet call:
`wininet.dll!InternetOpenW is not implemented: terminating with
STATUS_NOT_IMPLEMENTED` (`target/game-analysis/tlou/runs/r2-glpi/minwine.log`,
line 4). Hogwarts Legacy imports the A forms and the five winhttp
functions; God of War Ragnarok imports winhttp's. D737 made wininet export
only `InternetCrackUrlA/W` and import nothing; D750 gave winhttp its
twelve functions and the stack.

No native run backs this decision: the native-run budget for the three
games was spent. Every rule below is either **documented** (Microsoft
Learn's page for the function, option or flag) or **chosen**, which means
not observed on Windows. The guest programs print each chosen answer they
reach as an `observe` line, so a native run can confirm or correct it.

## 1. Handles

A wininet `HINTERNET` is a session (`InternetOpen`), a connection
(`InternetConnect`) or a request (`HttpOpenRequest`), each the address of a
guest object in a table, as winhttp's (D750 item 1). Closing a handle
closes its children (documented: "closes all child handles"); closing a
session or request also closes its host object. A handle of the wrong kind
fails with `ERROR_INTERNET_INCORRECT_HANDLE_TYPE` (12018), an unknown or
closed one with `ERROR_INVALID_HANDLE` (chosen), and NULL to
`InternetCloseHandle` with `ERROR_INVALID_HANDLE` (chosen).
`INTERNET_OPTION_HANDLE_TYPE` answers 1, 4 (`CONNECT_HTTP`) and 13
(`HTTP_REQUEST`) (documented values).

## 2. InternetOpen and the redirect policy

`InternetOpen` maps its access types onto the host session's proxy modes
of D750 item 8: 1 (`DIRECT`) is direct; 0 (`PRECONFIG`) and 4 (`PRECONFIG`
with no autoproxy) are winhttp's default proxy, the host's `http_proxy`,
`https_proxy` and `no_proxy`; 3 (`PROXY`) is a named proxy and needs a
non-empty proxy name (documented: the names are read only for this type),
with the bypass list. Other types fail with `ERROR_INVALID_PARAMETER`
(chosen).
The agent string is sent as `User-Agent` when the request has none
(documented: the agent is the user agent). Machine roots are added to the
host session as winhttp does (D750 item 7, the shared `machine-roots`
crate).
`INTERNET_FLAG_ASYNC` is accepted and every call completes before it
returns: none returns `ERROR_IO_PENDING`, and `InternetSetStatusCallback` is
not exported, so no program can wait for a callback that never comes
(chosen; asynchronous wininet is out of scope until a target needs it).

Redirects are followed by default (documented). `INTERNET_FLAG_NO_AUTO_REDIRECT`
(documented: "does not automatically handle redirection") and
`WINHTTP_OPTION_REDIRECT_POLICY_NEVER` / `WINHTTP_DISABLE_REDIRECTS` need the
host request not to follow them; `INTERNET_FLAG_IGNORE_REDIRECT_TO_HTTP`
and `WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS` need it to follow HTTPS to HTTP,
which D750 item 5 forbids. No existing operation carries that, so
`MinwineHttp` gains operation 14 `SET_REDIRECTS` (a `u32`: 0 never, 1 not
to HTTP, the default, 2 always), valid on a request before `SEND`, and
`crates/http`'s `Request` gains `redirect_policy` (`Redirects::Never`,
`NotToHttp`, `Always`). D750 item 5 still describes the default. Under
`Never` a 3xx is the response, with its own status and headers.

## 3. InternetConnect and HttpOpenRequest

`InternetConnect` takes `INTERNET_SERVICE_HTTP` (3); FTP (1) and Gopher (2)
fail with `ERROR_NOT_SUPPORTED` (chosen; Windows removed both), and a NULL
or empty server name with `ERROR_INVALID_PARAMETER` (chosen). Port 0 is
the scheme's default (documented: `INTERNET_INVALID_PORT_NUMBER` uses the
default). `HttpOpenRequest` opens the host request as `WinHttpOpenRequest` does
(D750): the verb ("GET" when NULL, documented), the object (the root when
NULL), "HTTP/1.0" or else HTTP/1.1, the referrer, the accept types joined
with ", ", `INTERNET_FLAG_SECURE` for HTTPS on 443 by default
(documented), then the session's timeouts and the redirect policy of item
2. Other flags (caching, cookies, keep-alive) are accepted and not acted
on (chosen).

## 4. Header edits

`HttpAddRequestHeaders` and `WinHttpAddRequestHeaders` take CRLF-separated
lines and the modifiers Learn documents: `ADD_IF_NEW` (fails with
`ERROR_HTTP_HEADER_ALREADY_EXISTS`, 12155, when present), `ADD`,
`COALESCE_WITH_COMMA`, `COALESCE_WITH_SEMICOLON` and `REPLACE` (an empty
value removes the header; replacing a missing header fails with
`ERROR_HTTP_HEADER_NOT_FOUND`, 12150, unless `ADD` is also set; removing
a missing header succeeds, chosen). A line with no colon, or a name that is
empty or holds a space or control character, fails with
`ERROR_HTTP_INVALID_HEADER` (12153) (chosen). Names
compare without case (documented for HTTP). The edits live in the guest
request and travel as the extra headers of `SEND`, ahead of
`HttpSendRequest`'s own headers, which are merged with `ADD | REPLACE`
(chosen). The edit logic is host-tested in `crates/inet` (`wininet.rs`).

## 5. Send and query

`HttpSendRequest` issues `SEND` then `RECEIVE`, so it returns with the
response's headers (documented: it sends and receives the headers).
`HttpQueryInfo` reads `HEADERS`' blocks: the documented `HTTP_QUERY_*`
levels (winhttp's table, D750, plus wininet's levels 79 to 95), the
modifiers `REQUEST_HEADERS`, `NUMBER`, `NUMBER64`, `SYSTEMTIME` and
`COALESCE`, `CUSTOM` with the name in the buffer, the index in and out,
`RAW_HEADERS` (NUL-separated) and `RAW_HEADERS_CRLF`. A short buffer fails
with `ERROR_INSUFFICIENT_BUFFER` and the needed size in bytes, the
terminator included; success returns the length without it (documented).
Before a send, response levels fail with
`ERROR_INTERNET_INCORRECT_HANDLE_STATE` (12019) and request levels read the
edited headers (chosen); a NULL length pointer fails with
`ERROR_INVALID_PARAMETER`. An unknown level
fails with `ERROR_HTTP_INVALID_QUERY_REQUEST` (12154), a value that is not
a number under `NUMBER` with `ERROR_HTTP_INVALID_HEADER` (chosen).

## 6. Errors

WinHTTP's error numbers 12001 to 12156 are wininet's numbers for the same
conditions (documented in both error lists), so the host's errors pass
through. The one that differs: winhttp's 12175 (`SECURE_FAILURE`) is
wininet's `ERROR_INTERNET_DECODING_FAILED`, so a TLS failure maps by the
certificate flags to `SEC_CERT_REVOKED` (12170), `INVALID_CA` (12045),
`SEC_CERT_CN_INVALID` (12038), `SEC_CERT_DATE_INVALID` (12037),
`SEC_CERT_REV_FAILED` (12057), `SEC_INVALID_CERT` (12169) or
`SECURITY_CHANNEL_ERROR` (12157) (the mapping is chosen; the numbers are
documented).

## 7. InternetReadFile and InternetTimeToSystemTimeW

`InternetReadFile` fills the buffer until it is full or the body ends, and
returns TRUE with 0 bytes read at the end (documented). A NULL count
pointer fails with `ERROR_INVALID_PARAMETER` (chosen).
`InternetTimeToSystemTimeW` parses RFC 1123, RFC 850 and asctime dates
(documented: "HTTP time/date string"), computes the weekday, and takes a
two-digit year of 70 or more as 19xx (chosen); NULL or an unparseable
string fails with `ERROR_INVALID_PARAMETER` (chosen).

## 8. InternetCreateUrlW

Builds `scheme://user:password@host:port/path?extra` from the components,
omitting the scheme's default port (documented), `ICU_ESCAPE` escaping the
path and extra (documented). A short buffer fails with
`ERROR_INSUFFICIENT_BUFFER` and the size in bytes with the terminator; on
success the length is in characters without it (documented, and the
asymmetry is Learn's).

## 9. Options

`InternetSetOption` and `InternetQueryOption`: the connect, send, receive
and data timeouts (documented options; 0 and 0xFFFFFFFF mean none, chosen),
`HANDLE_TYPE`, `CONTEXT_VALUE`, `USER_AGENT`, `SECURITY_FLAGS` (the
certificate-ignoring bits fail with `ERROR_INTERNET_INVALID_OPTION`, 12009,
chosen: minwine always checks certificates), `HTTP_DECODING` (FALSE only,
chosen), `IGNORE_OFFLINE`, `REFRESH`, `SETTINGS_CHANGED`,
`END_BROWSER_SESSION`, `MAX_CONNS_PER_SERVER` and `_PER_1_0_SERVER`
(stored, not enforced), `VERSION` (1.2) and `CONNECTED_STATE` (connected).
A read-only option set fails with `ERROR_INTERNET_OPTION_NOT_SETTABLE`
(12011), a wrong length with `ERROR_INTERNET_BAD_OPTION_LENGTH` (12010), an
unknown option with 12009 (documented errors; which options are known is
chosen).

## 10. winhttp.dll's five functions

- `WinHttpAddRequestHeaders`: item 4, on a request; the headers go with
  every later send of it, ahead of that send's own (documented: added
  headers persist). During an asynchronous operation it fails with
  `ERROR_WINHTTP_INCORRECT_HANDLE_STATE` (chosen).
- `WinHttpSetOption`: the four timeouts (as `WinHttpSetTimeouts`, D750
  item 6), `CONTEXT_VALUE`, `REDIRECT_POLICY` and `DISABLE_FEATURE`'s
  `WINHTTP_DISABLE_REDIRECTS` (item 2; on a session the policy goes to the
  requests opened after it, documented; `DISABLE_FEATURE` on a request
  only), `SECURE_PROTOCOLS` on a session (TLS 1.2 or 1.3 must be in the
  mask, else `ERROR_NOT_SUPPORTED`, chosen: rustls speaks only those),
  `MAX_CONNS_PER_SERVER` on a session (non-zero), `DECOMPRESSION` and
  `ENABLE_HTTP_PROTOCOL` (accepted, not acted on, chosen),
  `CLIENT_CERT_CONTEXT` (NULL only) and `SECURITY_FLAGS` (0 only). Others
  fail with `ERROR_WINHTTP_INVALID_OPTION` (documented error). A NULL
  handle fails with `ERROR_WINHTTP_INCORRECT_HANDLE_TYPE` (chosen).
- `WinHttpCheckPlatform`: TRUE (documented: supported platform).
- `WinHttpGetDefaultProxyConfiguration`: `WINHTTP_ACCESS_TYPE_NO_PROXY`
  with NULL strings, and `WinHttpGetIEProxyConfigForCurrentUser`: no
  autodetect and NULL strings (chosen: minwine keeps no WinHTTP or Internet
  Explorer proxy settings; the environment proxies of D750 item 8 are
  applied by the host and not reported here). NULL fails with
  `ERROR_INVALID_PARAMETER`.

Requests opened by winhttp now also carry the session's timeouts and
redirect policy (D750 item 6 amended: a session's `WinHttpSetTimeouts`
applies to requests opened after it, documented).

## Consequences

- wininet.dll imports ntdll (heap, code-page conversion, the registry for
  the machine roots) and keeps its base `0x3FF8_2000_0000`; it is no longer
  the import-free DLL D737 made it.
- winhttp's reader of the machine root store (D750 item 7) moves to a
  shared guest crate, `guest-dlls/machine-roots`
  (`for_each_server_root`), which both DLLs link (D682 item 5: shared code
  is a crate); each hands the roots to its own session with `ADD_ROOT`.
- `MinwineHttp` operation 14 is part of the guest ABI (`docs/abi.md`).
- Ruled out: a second HTTP or TLS path in wininet, a second syscall,
  asynchronous wininet (`ERROR_IO_PENDING`, status callbacks), FTP and
  Gopher, certificate-ignoring flags, proxies, decoding of compressed
  bodies.

## What a native probe would check

The `observe` lines of `m11_wininet` and `m11_winhttp_options`, and:
the errors for a closed handle, a NULL handle and a wrong access type; an
FTP connect; HTTPS to HTTP redirects under the default policy (Windows may
fail with `ERROR_INTERNET_HTTPS_TO_HTTP_ON_REDIR`, 12040, where minwine
returns the 3xx); `INTERNET_FLAG_ASYNC` without a callback;
`HttpQueryInfo` of a response level before a send; `REPLACE` of a missing header with and
without `ADD`; a header line without a colon; the two-digit year cut-off;
the TLS error per certificate fault; `WinHttpSetOption`'s answers for
`SECURE_PROTOCOLS` without TLS 1.2, a 2-byte timeout and a NULL handle;
and what the two proxy queries return on a machine with no proxy.
