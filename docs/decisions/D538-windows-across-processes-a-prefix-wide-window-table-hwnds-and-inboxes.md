# D538. Windows across processes: a prefix-wide window table, HWNDs and inboxes

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M10
- **Amended by:** D539, D540, D543, D1316
- **Superseded by:** —

**Decision.** Windows and messages reach across the processes of a prefix
through the prefix region (D537). The design is Draft C of
`docs/launcher-plan.md` §9, which the user approved as written on
2026-11-27, including its four points:
1. 32-bit HWNDs, unique in the prefix and allocated from the region;
2. changes to another process's window refused;
3. plain-value messages and `WM_COPYDATA` only, in v1;
4. the table limits.

It amends:
- D234, for HWND identities;
- D334, for message scope;
- D537, for the region's layout, now version 3.

## HWNDs

An HWND is the window table slot plus 1 in bits 0 to 15 and the slot's
16-bit generation in bits 16 to 31, like Windows' own handles. Only the low
32 bits of an HWND argument are read; 0 is no window. A process in a region
allocates every HWND there; a process without one (unit tests) uses a local
allocator of the same format. Local window state stays per process, indexed
by the same slot.

## The window table

It is in the region and holds 16,384 entries. Every entry has:
- its state and generation;
- the owner member, Windows process id and thread id;
- the parent HWND and style bits.

4,096 text entries hold the class name and title of top-level windows, up
to 256 UTF-16 units each. Other processes see longer text cut there, a
recorded difference from Windows. Only the owner writes its entries, under
the region lock: at create, destroy, `SetWindowText`, show and hide, and
reparent. The sweep frees a dead member's entries (D272).

## Another process's window

- **Reads.** `IsWindow`, `GetWindowThreadProcessId`, `IsWindowVisible`,
  `GetParent`, and the text and class name of a top-level window come from
  the table, with no message. `FindWindow(Ex)` and `EnumWindows` see the
  table's windows too.
- **Changes.** A call that changes another process's window, or reads its
  local state, is `ERROR_ACCESS_DENIED`, with one diagnostic per call kind.

## Messages

- **The inbox.** Every thread that owns a window has an inbox in the
  region: message records, and a family event that its message waits
  include (D272, D331).
- **Posts** move into the receiver's queue at its next look, in each
  sender's order. `HWND_BROADCAST` posts reach every top-level window of
  the prefix.
- **Sends** carry a reply slot. The sender waits on its own inbox while it
  serves its own incoming sends, so a send back to a sender that is itself
  waiting is delivered, as Windows does. The receiver runs the message as a
  local sent message (D329) and replies through the slot.
  `SendMessageTimeout` frees the slot when its time is up.
- **Data.** Plain-value messages pass as they are. `WM_COPYDATA` data is
  copied through a pool in the region: at most 64 KiB per message and
  4 MiB in all. Other pointer messages across processes are
  `ERROR_MESSAGE_SYNC_ONLY`, with a diagnostic.
- **Death.** A send to a process that dies ends with 0 and
  `ERROR_INVALID_WINDOW_HANDLE`. A record whose sender died is discarded by
  the generation check of its reply slot.

## Rules out

- One process calling another's window procedure, or writing its windows.
- 64-bit or process-local HWND values in a region.
- Cross-process hooks, DDE, focus or activation, and child-window text
  (none of them in v1).

## Order of work

1. The HWND format and its allocation from the region.
2. The table and its lookups.
3. Inboxes and posts.
4. Sends, `SendMessageTimeout` and `WM_COPYDATA`.
5. Native runs for rules not yet observed.
