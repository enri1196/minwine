# D1352. M11: wininet is typed and shares winhttp's host code

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1417
- **Superseded by:** —

**Decision.** wininet.dll is converted as winhttp was (D1351): its exports, its imports and its own functions say in their types what a pointer or a handle is, where they took a `u64`. What the two DLLs both had as copies is one guest crate now, `guest-dlls/http-host`. The user approved the conversion on 2026-12-27.

**The shared crate.** `http-host` has the host's sessions and requests of `MinwineHttp` as types that close what they own, the header lines, the parsed answer, the URLs in guest memory, and the strings on the process heap. Each DLL links its own copy of it, as with `machine-roots`. A host operation fails with a `Failure`, which has the error and the faults of the certificate. It does not become a plain error by itself, so each DLL has to say what it makes of it: winhttp gives the error, and wininet has an error for each fault (D835 item 6).

**Handles.** An `HInternet` and the program's `Context` are types of their own. The table of the live objects is locked in the open, `HANDLES.lock()`, with a lookup for each kind: `session(h)`, `connect(h)`, `request(h)`. An object has a `Key`, its handle with a number that is never given again, and knows the key of what it was made from. A child is found by its parent's key, where it was found by the parent's address, which can be another object's later. A new object goes into the table only if its parent is still there, in one step.

**One call at a time uses a request.** `HttpSendRequest` is several host operations, and `InternetReadFile` can be. Each claims the request for the whole call and gives it back when it returns. Another send or read meanwhile gets `ERROR_INTERNET_INCORRECT_HANDLE_STATE`, which the host already answered for a single operation (D751).

**What programs see.**
- A download whose connection broke looked complete: the read after the error answered the end of the body, and a read that got some bytes before the error did not tell of it. The host keeps the error now, and every later read gives it until the request is sent again.
- An `HttpSendRequest` that was refused because the response was still being read lost that response, and kept the refused call's headers. It changes nothing now.
- A timeout that the host refused was recorded in the DLL. Two threads that set timeouts, or added headers, could undo each other's.
- Two threads that read one request could each get parts of the body with a gap between them.
- When a synchronous call's answer was ready but its thread had not taken it yet, another operation on the same request threw it away, and the first thread waited without end. The host refuses that other operation now. This was so for a synchronous winhttp request too.
- `InternetSetOption` read a user agent past the length it was given, up to the next NUL, and could crash the program.
- Out of memory, some allocations ended the process, and now fail the call with `ERROR_NOT_ENOUGH_MEMORY`.

**What it rules out.** No function keeps an `HINTERNET` alone from one lock of the table to the next where it matters which object it is, and neither DLL calls `MinwineHttp` past `http-host`.

**Checks.** Cases `m11_wininet_threads` and `m11_wow64_wininet_threads` have 26 checks. With the old DLL and the old host, eleven of the first 21 fail, and then the program waits without end. With the old DLL and the new host nine fail, and the program crashes at the user agent. With both new, all pass, in 24 runs of 24. Two host tests fail without the fixes: `a_body_that_is_cut_off_never_looks_ended` and `an_answer_not_taken_yet_keeps_the_request_busy`. A close that hit another object's child, because the address was given again, was seen in the code and not provoked. The lack of memory was not tested. There is no run on Windows yet. Throwaway programs called every export with good, missing, wrong and too small arguments: 7391 lines of results for wininet and 1268 for winhttp. The old and the new DLLs gave the same results in both widths.
