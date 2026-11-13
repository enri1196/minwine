# D223. Namespace boundary: parent and descendant processes

- **Status:** active
- **Recorded:** 2026-11-07
- **Milestone:** —
- **Amended by:** D273, D284
- **Superseded by:** —

Recorded 2026-11-07 from the user's M9 plan (§4).

- Each Windows application process has its own NT dispatch. There is no broker,
  wineserver or retired runtime child split; `CreateProcess` starts another
  application runtime in the same prefix.
- Objects are shared between a process and its descendants (inherited handles
  and named lookup within that tree) only once Task 13 implements the shared
  state. Until then that sharing is not claimed.
- Independent root launches remain separate live NT object namespaces. Parent or
  child tests do not show cross-root named-object interoperability.
- Persistent registry and file-sharing metadata coordinate across all processes
  in a prefix.

Rules out: claiming named-object interoperability between independent roots
without a separately reviewed decision that widens the namespace.
