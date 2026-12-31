# D962. PsPcSdk's WinHttpWriteData, PathStripPath and UrlEscapeW

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** D1450
- **Superseded by:** —

minwine exports `WinHttpWriteData` (winhttp), `PathStripPathA`,
`PathStripPathW` and `UrlEscapeW` (kernelbase, forwarded from shlwapi as
D325 does), the three God of War Ragnarök's `PsPcSdk.dll` imports next.
`WinHttpWriteData` streams the body bytes that `WinHttpSendRequest`'s
`dwTotalLength` declared past its optional data into hyper's request body
through a new `MinwineHttp` operation, 15 WRITE. `UrlEscapeW` follows
Learn's flags, Wine's golden where Wine agrees with Learn, and Learn where
Wine does not. The version-info line the game logs at start-up is left as
D768 has it, as an open question for a native run.

## Context

`PsPcSdk.dll` (the PS PC SDK, D958) sends its requests with winhttp in
asynchronous mode: `WinHttpSendRequest(h, NULL, 0, optional, n, total,
ctx)` with `total` larger than `n`, then `WinHttpWriteData` from its
callback, with `lpdwNumberOfBytesWritten` NULL. Until now
`WinHttpSendRequest` failed such a send with `ERROR_NOT_SUPPORTED` (D750
item 4). The SDK escapes query values with `UrlEscapeW(..., 0x83000)`
(`URL_ESCAPE_ASCII_URI_COMPONENT | URL_ESCAPE_SEGMENT_ONLY |
URL_ESCAPE_PERCENT`), first with a one-unit buffer to learn the size
(`E_POINTER` and the size needed), then with that size. Both come from the
SDK's disassembly; nothing here was observed on Windows.

## WinHttpWriteData

- `WinHttpSendRequest`'s `dwTotalLength` above `dwOptionalLength` sends
  `SendHeader.total` as that total. 0 still means the optional data is
  all. A total below the optional data is still `ERROR_INVALID_PARAMETER`.
  The request's `Content-Length` is the total (Learn).
- The host request (`crates/http`) gets `Op::Send { more }`, the bytes
  still to come, and `Op::Write { data }`. With `more` above 0 the body
  given to hyper is a feed: the send queues the optional data, each write
  queues its bytes, and the last declared byte ends the body. A write
  completes once hyper took its bytes for the connection, or once the
  server answered first (the answer is kept for the receive). The receive
  ends the feed, so bytes declared and never written leave the body short
  and the connection fails as hyper reports it.
- A redirect that resends the body (307, 308) sends the optional data and
  every written byte; 301, 302 and 303 drop the body, as before.
- `MinwineHttp` 15 WRITE: input the bytes (at most `MAX_TRANSFER`), the
  `Outcome`'s count the bytes written. The guest splits a larger buffer
  into pieces of `MAX_TRANSFER`.
- Synchronous mode zeroes `*lpdwNumberOfBytesWritten` first, as
  `WinHttpReadData` does, then writes the count. Asynchronous mode keeps
  the rest of a large buffer on the handle and gives the host the next
  piece from the completion, so the program sees one `WRITE_COMPLETE`
  (0x100000) per call, with a pointer to a `DWORD` of the bytes written and
  length 4 (Learn). An error is `REQUEST_ERROR` with `API_WRITE_DATA` (4).
- Not before the send and not after the receive:
  `ERROR_WINHTTP_INCORRECT_HANDLE_STATE`. A NULL buffer with a length:
  `ERROR_INVALID_PARAMETER`.

### Inferred, not observed

- A write past the bytes still declared is `ERROR_INVALID_PARAMETER`, and
  the request stays usable.
- A write when every declared byte was given, or when the send declared
  none past its optional data, is `ERROR_WINHTTP_INCORRECT_HANDLE_STATE`.
- One `WRITE_COMPLETE` per call for a buffer larger than one transfer.

`m11_winhttp_write` prints these as observe lines.

### Not done

Chunked request bodies (a send with `Transfer-Encoding: chunked` and
writes) stay unsupported; a send with that header and a body or a declared
total is still `ERROR_INVALID_PARAMETER`.

## PathStripPath

`PathStripPathA/W` move the file name `PathFindFileName` finds (D327's
rules, `shell::legacy::find_file_name`), with its NUL, to the start of the
buffer. A path that is its own file name is left as it is. The A form runs
the same rule on bytes (D314). Wine's golden agrees on every case of
`m11_shlwapi_url`: a root (`c:\`) and a drive alone stay whole, a trailing
backslash stays with the last component, `\\server\share` gives `share`.

## UrlEscapeW

The rules live in `shell::url` (host-tested):

- Default: spaces, controls, DEL and `<>"{}|\^[]` and backtick are
  escaped, upper-case hex; nothing after the first `?` or `#` is escaped.
  Characters 0x80 to 0xFF are escaped as one byte, characters above them
  are left as they are. `URL_ESCAPE_AS_UTF8` escapes everything past ASCII
  as UTF-8, a lone surrogate as U+FFFD.
- Schemes: `file:` reads `\` as `/`, escapes `#` and makes the slashes
  after the colon canonical (`file://localhost/` and one or three slashes
  give `file:///`); `http:` and `https:` read `\` as `/`; `mailto:` and a
  scheme whose text does not start with `/` escape `/`, and `mailto:` also
  `?` and `#`.
- `URL_ESCAPE_SEGMENT_ONLY` escapes `/`, `?` and `#` and never stops;
  `URL_ESCAPE_PERCENT` escapes `%`; `URL_ESCAPE_SPACES_ONLY` escapes only
  spaces; `URL_DONT_ESCAPE_EXTRA_INFO` is the default's stop.
- `URL_ESCAPE_ASCII_URI_COMPONENT` escapes every ASCII character outside
  RFC 3986's unreserved set, `%` included (Learn).
- Size: `S_OK` with the count without the NUL; a buffer too small is
  `E_POINTER` with the size needed, NUL included; a NULL pointer or a
  zero count is `E_INVALIDARG`.

Wine 11.23's golden (`m11_shlwapi_url`) agrees with every rule above but
one: Wine leaves `=`, `+` and, with the flag alone, `/ ? & % #` unescaped
under `URL_ESCAPE_ASCII_URI_COMPONENT`. Learn states the flag's rule
plainly, and the SDK depends on it to escape query values, so minwine
follows Learn and keeps those vectors in the self-checking case
`m11_shlwapi_url_learn`, out of the golden (D49).

## The version-info line: left as it is

At start-up `GoWR.exe` logs "ver::getVersionValue: Failed to get the
module version info. Error code 0x00000000." Its code takes
`GetFileVersionInfoW` of its own path into a 0x4000-byte buffer, then
`VerQueryValueA(buf, "\StringFileInfo\%04x%04x\ProductName")`, and logs
`GetLastError()` when that fails. The game's block is 832 bytes, so the
buffer holds the 2n + 4 room. Under D768, `VerQueryValueA` fails a
`\StringFileInfo` string on a block from the W functions, since their room
has no ANSI mark, and it sets no last error, hence 0.

What Windows does here is **not observed**: whether `VerQueryValueA`
converts a W block's string into its room, and which error it sets when it
fails. Changing it on inference would amend D768's rule, so minwine keeps
it, and the failure is logging only (the game goes on). A native probe of
`VerQueryValueA` on a `GetFileVersionInfoW` block (`StringFileInfo`
answers, the room after the call, `GetLastError` on a missing name)
settles it; proposed, not run.

## Rules out

- Buffering the whole body before sending: the declared length is known at
  the send, so the body streams.
- Following Wine for `URL_ESCAPE_ASCII_URI_COMPONENT` against Learn.
- Changing D768's `VerQueryValueA` rule without a native run.
