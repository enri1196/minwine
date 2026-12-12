# D750. M9 Task 46: winhttp.dll, real HTTP and HTTPS over hyper and rustls on minwine's io_uring reactor (amends D735)

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** D751, D835
- **Superseded by:** —

**Decision.** winhttp.dll becomes a guest DLL (`guest-dlls/winhttp`, base
`0x3FF8_2700_0000`) that exports the twelve functions OpenTTD 15.3
imports: `WinHttpOpen`, `WinHttpCloseHandle`, `WinHttpConnect`,
`WinHttpCrackUrl`, `WinHttpOpenRequest`, `WinHttpQueryDataAvailable`,
`WinHttpQueryHeaders`, `WinHttpReadData`, `WinHttpReceiveResponse`,
`WinHttpSendRequest`, `WinHttpSetStatusCallback` and `WinHttpSetTimeouts`.
winhttp leaves `docs/absent-dlls.txt` (amends D735); every other winhttp
export stays absent (fail-closed thunks, NULL from `GetProcAddress`). The
requests are real HTTP/1.1 and HTTPS: the guest DLL keeps the handles,
checks every argument and runs the callbacks; one minwine-private syscall,
`158 MinwineHttp`, carries each operation to the host, where a new crate,
`crates/http` (package `http-client`), runs **hyper 1.13.1** (client,
`http1` only) over minwine's own io_uring reactor, with **rustls 0.23.48**
(crypto provider **aws-lc-rs 1.19.0**) for TLS through its sans-I/O
connection API. No tokio
runtime, no hyper-util, no hyper-rustls, no second ring. The user decided
on 2026-12-07 to have a full WinHTTP implementation of those twelve
functions built on established, maintained crates, and the same day chose
hyper on minwine's reactor over a blocking client such as ureq.

Evidence labels: **Learn** is Microsoft Learn's WinHTTP reference; **SDK**
is the Windows SDK's `winhttp.h` (the numeric values); **inferred** is
minwine's reading where neither says, waiting for a native run (none
taken for this entry). Nothing here was observed on Windows.

## 1. Crates

| crate | version | why | build needs |
|---|---|---|---|
| `hyper` | 1.13.1, features `client`, `http1` | the HTTP/1.1 client state machine: request serialisation, response parsing, chunked and `Content-Length` bodies, `CONNECT` upgrades; maintained by the hyper project | Rust only |
| `http`, `http-body`, `http-body-util`, `bytes` | 1.6.0, 1.1.0, 0.1.5, 1.12.2 | hyper's request, response and body types; `http-body-util`'s `Full` is the request body | Rust only |
| `rustls` | 0.23.48, features `aws_lc_rs`, `std`, `tls12` | TLS 1.2 and 1.3, certificate verification through `rustls-webpki` | through `aws-lc-rs` |
| `aws-lc-rs` / `aws-lc-sys` | 1.19.0 / 0.47.0 (through rustls) | the crypto provider, rustls' default, with the post-quantum hybrid key exchange `X25519MLKEM768` | on x86_64 Linux a C compiler only (the `cc` crate builds AWS-LC from pregenerated bindings; CMake, NASM, Perl and Go are not needed there, checked by a clean build with only `cc`, `gcc`, `as`, `ar` and `ld` on `PATH`); a C compiler is already required on a development host (SDL3 and FAudio builds, `crates/sys`'s layout tests) |
| `rustls-native-certs` | 0.8.5 | the host's CA bundle (item 7) | Rust only |
| `rcgen` | 0.14.12, features `aws_lc_rs`, `crypto` (dev-dependency only) | test certificates generated inside the host tests | through `aws-lc-rs` |

hyper requires `tokio` with only its `sync` feature (`hyper`'s manifest
lists `tokio = { version = "1", features = ["sync"] }` unconditionally).
That compiles tokio's synchronisation primitives and `pin-project-lite`,
no runtime, no I/O driver, no timer, no `mio`. It is the one tokio crate in
the build, and nothing in minwine calls it. Versions and the closure are
in `docs/dependencies.md` §1g.

**Rejected.**
- **ureq 3.6.0** (blocking client): its `rustls` feature pulls aws-lc-rs,
  its transport is its own blocking `std::net`, and it would run on host
  worker threads outside the reactor (D218: one reactor per process). The
  user ruled it out on 2026-12-07.
- **hyper-util / tokio runtime / hyper-rustls**: a second async runtime
  with its own I/O driver and timer, against D218; hyper-rustls is built
  on tokio's I/O traits.
- **tokio-uring, monoio, compio** (io_uring runtimes): each brings its own
  ring per thread, against D218's one reactor per process.
- **ring 0.17.14** as rustls' provider: the lighter build (an 8 MB
  source tree against aws-lc-sys' 68 MB; both need only a C compiler on
  x86_64 Linux) and maintained (RUSTSEC-2025-0007's "unmaintained" notice
  was withdrawn), but rustls 0.23.48 deprecates
  `rustls::crypto::ring::default_provider` ("no support for post-quantum
  algorithms"), so building on it would start on a deprecated path and
  without the hybrid key exchange current servers prefer. With equal build
  needs, the maintained default wins.
- **rustls-rustcrypto** (a provider over the RustCrypto crates minwine
  already pins): an alpha (0.0.2-alpha), not production-ready.
- **native-tls / OpenSSL**: a system C library at run time.

## 2. The bridge: `158 MinwineHttp`

`MinwineHttp(Handle, Operation, Input, InputLength, Output, OutputLength,
ReturnLength)`, Broker class, seven arguments, the same shape and checks as
D749's `MinwineSocket` (`MAX_TRANSFER` 1 MiB each way). `Handle` is a host
object id, not an NT handle: on Windows an `HINTERNET` is not a kernel
object either, it cannot be inherited, duplicated or waited on. The NT
layer keeps the sessions and requests in a table of its own
(`nt_layer::http`), with ids that are never reused within the process.
The operations, records and outcomes are in `nt_types::http`:

| op | handle | what |
|---|---|---|
| `OPEN_SESSION` | 0 | user agent, proxy mode and names, timeouts; returns the session id |
| `ADD_ROOT` | session | one DER root certificate from the prefix's machine root store (item 7) |
| `SET_TIMEOUTS` | session or request | four timeouts |
| `OPEN_REQUEST` | session | scheme, host, port, verb, object name, version, referrer, accept types; returns the request id |
| `SEND` | request | extra headers, the body; waits until the request is on the wire |
| `RECEIVE` | request | waits for the final response's headers, following redirects |
| `HEADERS` | request | the response and request header blocks, the redirect list |
| `AVAILABLE` | request | waits for body bytes or the end; their count |
| `READ` | request | waits for body bytes or the end; the bytes |
| `CANCEL` | request | ends the operation in progress with `ERROR_WINHTTP_OPERATION_CANCELLED` |
| `CLOSE` | session or request | forgets the object; a request's connection closes |

Every operation that ran answers `STATUS_SUCCESS`, and its output starts
with an `Outcome` record: a WinHTTP or Win32 error (0 for success), the
`WINHTTP_CALLBACK_STATUS_FLAG_*` bits of a TLS failure, a count (bytes
written, available or read) and the redirects followed. The two opens
follow it with the new id, `HEADERS` with its blocks, `READ` with the
bytes. NT statuses mean the call itself was wrong: an unknown id is
`STATUS_INVALID_HANDLE`, an unknown operation or a malformed record
`STATUS_INVALID_PARAMETER`, a bad guest pointer `STATUS_ACCESS_VIOLATION`,
an output too short `STATUS_BUFFER_TOO_SMALL` with the size needed in
`ReturnLength`.

## 3. hyper on the reactor

hyper's I/O and runtime traits are minwine's:

- **Readiness, not completion.** The connection is a host TCP socket from
  `sys::ip` (non-blocking, close-on-exec), as D749's. `hyper::rt::Read`
  and `hyper::rt::Write` try `sys::ip::recv` / `sys::ip::send`; on
  `EAGAIN` they arm a one-shot `POLL_ADD` through the NT layer's
  `Executor::poll_once` (D749) whose sink wakes the task. Readiness is
  chosen over the completion ops (`IORING_OP_READ`/`WRITE`, or
  `RECV`/`SEND`/`CONNECT`, which the probe does not require): hyper's
  traits lend a borrowed buffer for one poll, so a completion read would
  need an owned buffer kept alive until the kernel lets go of it, a copy
  out, and cancellation that waits for the kernel; readiness needs none of
  that, adds no opcode to D218's required set, and is the path D749
  already proved. A non-blocking `connect` waits for `POLLOUT` the same
  way and reads `SO_ERROR`.
- **The timer.** `hyper::rt::Timer` is implemented by a reactor timer: a
  `Sleep` future arms a one-shot `IORING_OP_TIMEOUT` on the monotonic
  clock through a new `Executor::sleep_once` (D722's opcode, on the
  same poll table as `poll_once`; `remove_poll` cancels it), and wakes the
  task at its expiry. WinHTTP's timeouts are these sleeps raced against
  each phase (item 6). hyper's `http1` client builder takes no timer of
  its own; minwine's code uses the `Timer` implementation directly.
- **The executor.** `hyper::rt::Executor` is implemented by each
  request's task set: the connection future (`client::conn::http1`'s
  `Connection`, and the upgrade of a proxy tunnel) is spawned into it, and
  it is polled whenever the request is driven. hyper's `http1` client
  builder takes no executor either; minwine spawns the connection task
  through its own `Executor` impl.
- **Driving.** A request is driven only while a guest thread is inside a
  `MinwineHttp` call for it, without the NT-layer lock (D95's rule, as
  D749's waits): a small `block_on` polls the operation's future and the
  task set, and parks on a sync-engine `ReadySource` that every waker
  notifies. The park is the engine's wait for that thread, so process or
  thread termination cancels it (D72) and the call returns no reply. No
  host thread runs guest code, and there is no host thread per request.
  Between calls nothing is polled: the socket waits in the kernel buffers.
- **DNS** stays glibc's blocking `getaddrinfo` (`sys::resolver`, D749
  item 10) on a short-lived host worker thread per lookup, which wakes the
  task when done; the resolve timeout leaves a slow lookup behind. The
  name `MINWINE` resolves as D749 item 10 says.
- When the reactor refuses a poll or a sleep (no ring), the task is woken
  at once and the park waits at most 10 ms, as D749's fallback does.

## 4. Phases and what each call waits for

- `WinHttpOpenRequest` creates the host request; nothing touches the
  network (Learn).
- `WinHttpSendRequest` resolves the name, connects, completes the TLS
  handshake (so certificate failures are its errors, as Learn lists
  `ERROR_WINHTTP_SECURE_FAILURE` for it), hands hyper the request and
  drives until the request's bytes are written and flushed. "Sent" is seen
  at the plaintext layer: a write, then a successful flush (hyper writes
  the head and the whole body before it flushes; a body too large for its
  buffer could end the call before its last bytes left, which only moves
  the rest of the upload into `WinHttpReceiveResponse`).
- `WinHttpReceiveResponse` drives until hyper has the final response's
  headers. Errors after the request was sent are its errors.
- `WinHttpQueryDataAvailable` returns the bytes already buffered, else
  waits for the next body frame (or the end, 0). `WinHttpReadData` copies
  what is buffered, takes further frames that are ready without waiting,
  and waits only when nothing is buffered; 0 bytes means the end (Learn).
  Chunked framing is removed (Learn). No content decoding: WinHTTP
  decompresses only with `WINHTTP_OPTION_DECOMPRESSION`, which is not
  exported, so no `Accept-Encoding` is sent.
- The request headers minwine adds: `Host` (with the port unless it is the
  scheme's default), `User-Agent` (the session's agent, if any), `Accept`
  (the accept types joined with `, `, if any), `Referer` (if any), and
  `Content-Length` for a body or for `POST`/`PUT` without one (inferred).
  Extra headers from `WinHttpSendRequest` are `Name: value` lines; a line
  that is not a valid header fails the call with `ERROR_INVALID_PARAMETER`
  (Learn). The version is `HTTP/1.1` unless the program asked for
  `HTTP/1.0`. Header names go out in title case (`Content-Type`, hyper's
  `title_case_headers`) whatever case the program wrote them in: a
  recorded limit (Windows sends them as given; HTTP names are
  case-insensitive).
- A request body is `lpOptional` and must be the whole body
  (`dwTotalLength` equal to `dwOptionalLength`). A larger total needs
  `WinHttpWriteData`, which is not exported: the call fails with
  `ERROR_NOT_SUPPORTED` (50), a recorded limit.
- Connections are not reused across request handles: each request opens
  its own and closes it when the handle closes or the body ends. WinHTTP
  pools keep-alive connections per session; the difference is invisible to
  the program except in timing.

## 5. Redirects

Followed inside `WinHttpReceiveResponse` (Learn), with Windows' default
policy `WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP` (Learn): 301,
302, 303, 307 and 308 with a `Location`, up to 10 automatic redirects
(`WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS`' documented default; the
error page's "default is five attempts" conflicts and is not followed). A
11th fails with `ERROR_WINHTTP_REDIRECT_FAILED` (12156). 301, 302 and 303
after a non-`HEAD` request turn it into `GET` without a body; 307 and 308
keep the verb and the body (inferred, as browsers do). An HTTPS to HTTP
redirect, or a `Location` that is not an `http`/`https` URL, is not
followed: the 3xx response is the response (inferred). A relative
`Location` is resolved against the current URL (RFC 3986 §5.2). Each
followed redirect is a `WINHTTP_CALLBACK_STATUS_REDIRECT` with the new
URL (item 9). Only the extra headers and the body travel; `Host` and
`Referer` follow the new URL (inferred).

## 6. Timeouts

`WinHttpSetTimeouts(h, resolve, connect, send, receive)` on a session or a
request (Learn): milliseconds, 0 or -1 meaning none, any other negative
value `ERROR_INVALID_PARAMETER` (Learn). Defaults: resolve none, connect
60 s, send 30 s, receive 30 s (Learn). A request takes its session's
values when it is opened (inferred); a later change to the session does
not reach it. They bound: the lookup (resolve), the TCP connect to each
address in turn (connect), the TLS handshake and writing the request
(send), waiting for the headers and for each body read (receive). An
expiry fails the call with `ERROR_WINHTTP_TIMEOUT` (12002).

## 7. Trust store and certificate errors

Windows authenticates servers against its machine root store. minwine
trusts:
- the host's CA bundle, loaded once per process by `rustls-native-certs`
  (the distribution's `ca-certificates`, `SSL_CERT_FILE`/`SSL_CERT_DIR`
  honoured): the store the Linux user's own programs trust, kept current by
  the host as Windows Update keeps Windows'. D739 rejected this store for
  code signing (it has no code-signing trust bits); for TLS server
  authentication it is the right one;
- plus the prefix's machine root store
  (`HKLM\SOFTWARE\Microsoft\SystemCertificates\ROOT\Certificates`, D739
  item 5), read by winhttp.dll at `WinHttpOpen` and passed with
  `ADD_ROOT`: each certificate whose `CERT_ENHKEY_USAGE_PROP_ID` is absent
  or names server authentication (1.3.6.1.5.5.7.3.1). An administrator's
  root added to the prefix is trusted as on Windows.

webpki-roots (a compiled-in Mozilla bundle) is not used: it would go stale
with the binary. With no host bundle and no prefix roots every HTTPS
request fails with `ERROR_WINHTTP_SECURE_FAILURE` and
`WINHTTP_CALLBACK_STATUS_FLAG_INVALID_CA`. No revocation is checked:
WinHTTP checks it only with `WINHTTP_ENABLE_SSL_REVOCATION` (Learn), which
is not exported.

A failed handshake is `ERROR_WINHTTP_SECURE_FAILURE` (12175) from
`WinHttpSendRequest`, with flags (SDK values) from rustls' certificate
error:
- unknown issuer: `INVALID_CA` (0x8);
- expired or not yet valid: `CERT_DATE_INVALID` (0x20);
- name mismatch: `CERT_CN_INVALID` (0x10);
- revoked: `CERT_REVOKED` (0x4);
- invalid purpose: `CERT_WRONG_USAGE` (0x40);
- any other certificate error: `INVALID_CERT` (0x2);
- any other TLS failure (an alert, a protocol error, a peer that is not
  speaking TLS): `SECURITY_CHANNEL_ERROR` (0x80000000) (inferred).

A connection that closes or resets during the handshake, before TLS has
failed, is `ERROR_WINHTTP_CONNECTION_ERROR` (12030) instead (inferred).

TLS 1.2 and 1.3 only, as Windows 11's defaults (Learn: "only TLS1.2 and
TLS1.3" by default). ALPN offers `http/1.1`. SNI carries the host name.

## 8. Proxies (inferred)

- `WINHTTP_ACCESS_TYPE_NO_PROXY` (1, SDK): direct.
- `WINHTTP_ACCESS_TYPE_DEFAULT_PROXY` (0) and `AUTOMATIC_PROXY` (4):
  Windows reads its own WinHTTP or system proxy configuration (Learn).
  minwine reads the host's environment instead, at `WinHttpOpen`, in the
  host process: `https_proxy` for `https` URLs and `http_proxy` for `http`
  (each also upper-case), `no_proxy` for hosts that go direct (comma
  separated; a leading `.` or a bare domain matches its subdomains; `*`
  matches all). Without them, direct, Windows' default for both modes on a
  machine with no proxy set. No WPAD or PAC script is ever fetched.
- `WINHTTP_ACCESS_TYPE_NAMED_PROXY` (3): `pszProxyW` is a list of
  `[<scheme>=][http://]<host>[:<port>]` entries separated by spaces or
  semicolons (Learn's format; port default 80); a scheme-specific entry
  wins over a plain one. `pszProxyBypassW` lists hosts separated the same
  way, with `*` wildcards, and `<local>` for any host without a dot
  (Learn). Other modes, or a proxy name with another mode, fail with
  `ERROR_INVALID_PARAMETER` (inferred).
- Proxies are HTTP proxies: an `http` URL is sent to the proxy in absolute
  form; an `https` URL is tunnelled with `CONNECT` (hyper's upgrade) and
  TLS runs end to end. A `CONNECT` answered with anything but 2xx fails
  with `ERROR_WINHTTP_CANNOT_CONNECT` (inferred). SOCKS and proxy
  authentication are not supported.

## 9. Asynchronous mode and callbacks

- A session opened with `WINHTTP_FLAG_ASYNC` (0x10000000, SDK) makes its
  requests asynchronous. `WinHttpSendRequest`, `WinHttpReceiveResponse`,
  `WinHttpQueryDataAvailable` and `WinHttpReadData` check their arguments
  and the request's state, return TRUE at once, and the operation runs on
  the request's **worker thread**: a guest thread winhttp.dll creates with
  `CreateThread` for the request's first asynchronous call. The worker
  makes the blocking `MinwineHttp` call and then calls the status callback
  on itself, so the callback is always guest code on a guest thread
  (Learn: "can be called in a thread context different from the thread
  that initiated the request"). One operation at a time: a second before
  the first's completion fails with `ERROR_WINHTTP_INCORRECT_HANDLE_STATE`
  (12019, Learn); a call made from inside the completion callback (as
  OpenTTD makes every next step) is accepted, and the worker runs it after
  the callback returns.
- Completions, each only if the callback is set and its flag is in the
  notification mask (SDK values):
  `SENDREQUEST_COMPLETE` (0x400000; the `lpOptional` pointer and the body
  bytes written), `HEADERS_AVAILABLE` (0x20000; NULL, 0),
  `DATA_AVAILABLE` (0x40000; a pointer to the `DWORD` count, 4),
  `READ_COMPLETE` (0x80000; the program's buffer and the bytes read, 0 at
  the end), `REQUEST_ERROR` (0x200000; a `WINHTTP_ASYNC_RESULT` of 16
  bytes, `dwResult` the API id: `API_RECEIVE_RESPONSE` 1,
  `API_QUERY_DATA_AVAILABLE` 2, `API_READ_DATA` 3, `API_SEND_REQUEST` 5).
- `SECURE_FAILURE` (0x10000; a pointer to the flags `DWORD`, 4) comes
  before the `REQUEST_ERROR` of a failed handshake. `REDIRECT` (0x4000;
  the new URL, its length in characters) comes once per followed
  redirect, before `HEADERS_AVAILABLE`. Both are also delivered in
  synchronous mode, on the calling thread, before the call returns
  (inferred). Completions are never delivered in synchronous mode (Learn).
- `HANDLE_CREATED` (0x400) and `HANDLE_CLOSING` (0x800) carry a pointer to
  the handle and 8. Learn makes `HANDLE_CLOSING` conditional on a
  callback and a non-NULL context; minwine applies that to both, with the
  handle's context at the time (inferred). `HANDLE_CLOSING` is the last
  callback for its handle (Learn), delivered inside `WinHttpCloseHandle`
  on the closing thread after the request's worker thread has finished
  what it was running, callbacks included, and exited: an operation in
  flight is cancelled first and completes with `REQUEST_ERROR`
  `ERROR_WINHTTP_OPERATION_CANCELLED` (12017; Learn: "If the asynchronous
  request was not able to complete successfully, the callback receives a
  WINHTTP_CALLBACK_STATUS_REQUEST_ERROR notification"). So once
  `WinHttpCloseHandle` returns, no callback for that handle runs, and a
  program may free its context (OpenTTD deletes its request object right
  after). Closing from inside the handle's own callback delivers
  `HANDLE_CLOSING` there.
- Not delivered, because the host does not report the step to the guest as
  it happens: `RESOLVING_NAME`, `NAME_RESOLVED`, `CONNECTING_TO_SERVER`,
  `CONNECTED_TO_SERVER`, `SENDING_REQUEST`, `REQUEST_SENT`,
  `RECEIVING_RESPONSE`, `RESPONSE_RECEIVED`, `CLOSING_CONNECTION`,
  `CONNECTION_CLOSED`, `INTERMEDIATE_RESPONSE` and `DETECTING_PROXY`. They
  are informational; none is synthesised (a recorded limit).
- Callback inheritance (Learn): a connect or request handle takes its
  parent's callback, mask and context when it is created; setting a
  callback on a handle changes only that handle. `WinHttpSetStatusCallback`
  returns the previous callback, or `WINHTTP_INVALID_STATUS_CALLBACK`
  (-1) with `ERROR_INVALID_PARAMETER` for a non-zero `dwReserved`
  (inferred). The context is the `dwContext` of `WinHttpSendRequest`
  (Learn).

## 10. Handles and argument checks

`HINTERNET`s are addresses of winhttp.dll's own objects, checked against a
table of live handles (`guest_common::handles`, D682 item 6) before use.
A value that is not live fails with `ERROR_INVALID_HANDLE` (6); a handle
of the wrong kind with `ERROR_WINHTTP_INCORRECT_HANDLE_TYPE` (12018); a
call out of order with `ERROR_WINHTTP_INCORRECT_HANDLE_STATE` (12019)
(Learn lists these). NULL strings or out-of-range values fail with
`ERROR_INVALID_PARAMETER` (87, inferred where Learn is silent):
`WinHttpConnect` with a NULL or empty server name or a non-zero
`dwReserved`; `WinHttpOpenRequest` with flags outside the SDK's set
(`WINHTTP_FLAG_SECURE` 0x800000, `ESCAPE_PERCENT` 4, `NULL_CODEPAGE` 8,
`ESCAPE_DISABLE` 0x40, `ESCAPE_DISABLE_QUERY` 0x80,
`BYPASS_PROXY_CACHE` 0x100); `WinHttpReceiveResponse` with a non-NULL
`lpReserved`; `WinHttpQueryDataAvailable` and `WinHttpReadData` in
asynchronous mode accept the count pointer but never write it (Learn says
to pass NULL). The object name is sent as given: the escaping flags
change nothing, and an object name with characters that are not valid in
a request target fails with `ERROR_WINHTTP_INVALID_URL` (12005)
(inferred). `INTERNET_DEFAULT_PORT` (0) means 80, or 443 with
`WINHTTP_FLAG_SECURE` (Learn). The request is HTTPS exactly when
`WINHTTP_FLAG_SECURE` is set (Learn: port 443 alone "does not
automatically establish a secure connection").

## 11. WinHttpQueryHeaders

Info levels are the SDK's 0 to 78 and `WINHTTP_QUERY_CUSTOM` (65535),
each named header matched case-insensitively; the modifiers
`WINHTTP_QUERY_FLAG_NUMBER` (0x20000000), `FLAG_NUMBER64` (0x08000000)
and `FLAG_REQUEST_HEADERS` (0x80000000) are supported;
`FLAG_SYSTEMTIME` (0x40000000) fails with `ERROR_NOT_SUPPORTED`
(inferred, a recorded limit). `STATUS_CODE` (19), `STATUS_TEXT` (20),
`VERSION` (18), `RAW_HEADERS` (21, `\0`-separated, an extra `\0` at the
end) and `RAW_HEADERS_CRLF` (22, the status line and each header followed
by CRLF, then an empty line) are built from the response; `REQUEST_METHOD`
(45) and `URI` (13) from the request. Strings are UTF-16; the buffer
rules are Learn's: too small or NULL is `ERROR_INSUFFICIENT_BUFFER` with
the size needed in bytes including the terminator, success sets the length
in bytes without it. `lpdwIndex` enumerates repeated headers and is set to
the next index; past the last, `ERROR_WINHTTP_HEADER_NOT_FOUND` (12150).
A number that does not parse is `ERROR_INVALID_DATA` (13, inferred).
The response's headers are copied to winhttp.dll when it arrives, so the
request's headers (`FLAG_REQUEST_HEADERS`, `REQUEST_METHOD`, `URI`) are
answered from then on too, not between the send and the response (a
recorded limit).
Header names come back in lower case (hyper's `HeaderMap`), and a reason
phrase the server sent comes back as sent (hyper's `ReasonPhrase`), else
the status's canonical text; a recorded limit: Windows returns names as
the server spelled them.

## 12. WinHttpCrackUrl

It reuses `crates/inet` (D737's `InternetCrackUrl`) with WinHTTP's
differences, all from Learn unless marked:
- Only `http` and `https`: any other scheme fails with
  `ERROR_WINHTTP_UNRECOGNIZED_SCHEME` (12006). `nScheme` is
  `INTERNET_SCHEME_HTTP` 1 or `INTERNET_SCHEME_HTTPS` 2 (SDK), not
  wininet's 3 and 4.
- With no extra-information component asked for, the URL path includes the
  query and fragment.
- `ICU_REJECT_USERPWD` (0x4000, SDK) fails a URL with a user name or
  password with `ERROR_WINHTTP_INVALID_URL` (12005).
- `ICU_DECODE` (0x10000000) and `ICU_ESCAPE` (0x80000000) as D737; other
  flags fail with `ERROR_INVALID_PARAMETER` (inferred).
- `dwStructSize` other than 104 fails with `ERROR_INVALID_PARAMETER`
  (D737's rule, inferred).
- An IPv6 literal host (`[::1]`) is not split from its port: a recorded
  limit, shared with D737.

## 13. Errors

The `ERROR_WINHTTP_*` values are Learn's "Error Messages (Winhttp.h)":
`TIMEOUT` 12002, `INTERNAL_ERROR` 12004, `INVALID_URL` 12005,
`UNRECOGNIZED_SCHEME` 12006, `NAME_NOT_RESOLVED` 12007,
`OPERATION_CANCELLED` 12017, `INCORRECT_HANDLE_TYPE` 12018,
`INCORRECT_HANDLE_STATE` 12019, `CANNOT_CONNECT` 12029,
`CONNECTION_ERROR` 12030, `HEADER_NOT_FOUND` 12150,
`INVALID_SERVER_RESPONSE` 12152, `REDIRECT_FAILED` 12156,
`SECURE_FAILURE` 12175. How a host failure becomes one (inferred): a
lookup that finds nothing, `NAME_NOT_RESOLVED`; every address refusing
or unreachable, `CANNOT_CONNECT`; a reset or an early close after
connecting, `CONNECTION_ERROR`; a response hyper cannot parse,
`INVALID_SERVER_RESPONSE`; a deadline, `TIMEOUT`. `FormatMessage` with
winhttp.dll's module handle finds no message table (the DLL has no
resources), so OpenTTD's log line says "unknown error <n>" where Windows
prints the text: a recorded limit.

## 14. Target runs stay offline

No test or target run may contact a host outside the machine. OpenTTD
15.3 calls `WinHttpOpen`, `WinHttpSetStatusCallback` and
`WinHttpSetTimeouts` at start (`NetworkHTTPInitialize`), which touch no
network. Its only requests (`NetworkHTTPSocketHandler::Connect` callers at
the 15.3 tag) are the survey (`network_survey.cpp`, sent when a game is
left or the game exits, only with `network.participate_survey = yes`; the
default `ask` sends nothing and asks once in the main menu) and BaNaNaS
content (`network_content.cpp`, only from the content GUI). The scripted
run loads a save, runs a month and quits from the console, so it makes
none. Two guards make that explicit:
- the case stages `private.cfg` beside `openttd.cfg` with
  `participate_survey = no` (OpenTTD reads `private.cfg` from the
  folder of the `-c` file);
- `cargo xtask targets run` gives the minwine engine's process
  `http_proxy`, `https_proxy` and their upper-case forms naming a closed
  loopback port (`http://127.0.0.1:9`) and empty `no_proxy`/`NO_PROXY`.
  Item 8 makes a default-proxy session use them, so a request any target
  made through WinHTTP would fail on the machine with
  `ERROR_WINHTTP_CANNOT_CONNECT`.

The host tests and the guest case use loopback servers they start
themselves.

## 15. Ledger

The twelve exports are `partial` rows (`api/status.txt`), planned M9 in
`api/scope.txt` and owned by rule `t46-winhttp` (T46,
`target-blockers`), which replaces D735's `absent-winhttp`. Every other
winhttp export stays `later` and falls to the catch-all POST rule.

**What this rules out.** A second async runtime or ring; host threads
running guest code or a request per host thread; a compiled-in root
bundle; success stubs; synthesised informational callbacks; exporting a
winhttp function this entry does not list.
