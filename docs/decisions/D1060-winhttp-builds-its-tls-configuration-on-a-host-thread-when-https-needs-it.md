# D1060. M11: WinHTTP builds a session's TLS configuration on a host thread, when an HTTPS connection needs it (amends D751)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

A session's rustls configuration is built when its first HTTPS connection
needs it, on a short-lived host thread whose result wakes the request's task,
as a name lookup does (D750 item 3). Plain HTTP requests build none. The user
asked for this on 2026-12-22.

This replaces the part of D751 item 1 that built it on the submitting guest
thread before every first send or receive.

## Why

- An asynchronous `WinHttpSendRequest` should not read files on the program's
  thread, and it did so for plain HTTP too.
- Building it only for HTTPS targets on the guest thread is not enough: a
  redirect from HTTP to HTTPS connects on the reactor's thread, which also
  serves file I/O and timers and must not do that work.

## Measured

Release build, 2026-12-22, a 172 KB host bundle of CA certificates:

- the first configuration of the process: 0.93 ms with the bundle in the page
  cache; reading it uncached took 0.2 to 0.5 ms more;
- each later session: 0.02 ms.

The gain is small. The reason for the change is that no thread that must not
wait does this work.

## Consequences

- The wait for the configuration is not under any WinHTTP timeout. A cancel or
  a close ends it.
- Requests that start together on a new session may each build one. The bundle
  is still read once per process, and the last one built is kept.

## What this rules out

Building the configuration on a guest thread or on the reactor's thread.
