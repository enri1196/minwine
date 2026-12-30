# D1638. M11: the steam.exe helper lasts until the last process of the game has ended (amends D837, D900)

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine's `steam.exe` keeps the signs of a running client
(`ActiveProcess\pid`, `Apps\<appid>\Running`, the events and the window) and
stays alive until the program it started **and every process that descends from
it** have ended. Its exit code stays the first process's own.

**Context.** D837 and D900 waited for the first process only. A game whose first
process starts a launcher or itself again, and ends, was then left without a
client. `m11_steam_descendants.exe` shows it: a process that outlives the first
one found `pid` 0, `Running` 0 and no window. Batman: Arkham City does this from
Steam (observed: a second `BatmanAC.exe` starts `steam.exe`, which logs that the
game could not be started, error 2). That this is why it does so is inferred; the
game has not been started with this change.

**How the processes are followed** (`steam_abi::helper::Tree`, host-tested):
- The helper waits on a handle to each process of the game, so an end is seen at
  once, and looks at the system's process list (toolhelp: ids and creators) at
  each end and every 100 ms.
- It marks who has ended before it takes the list. A process has started its last
  child when it ends, so the list has every child of one that is gone.
- A process whose creator was never seen, because that one began and ended
  between two looks, is the game's if no process of another program is in the
  prefix. If there is one, it may be that one's, and is not waited for.
- Process ids are not used again while a prefix is in use (D537), so an id names
  one process.
- Job objects were not used: minwine's do not list their processes and cannot be
  waited on (D798).

**A second `steam.exe` in the game's tree** (a game that runs the client's
program itself) takes the signs over while it runs, and gives `pid` back when it
ends if the first one still runs. It clears `Running` only when no other one runs.

**Consequences.**
- `minwine run --steam` ends with the last process, not the first. Under
  `steam-compat` that is no change: it already waited until every process of the
  run had closed its output (D866).
- A program the game leaves behind keeps the run alive, and Steam shows the game
  as running until it ends. This was so before too, for the reason above, in the
  install-script step (D1611) as well.

**Rules out.**
- A list of launchers, or anything for one game.
- Waiting for processes of the prefix that are not the game's.
- Handling of `steam://` links and `-applaunch`: the helper still takes what
  follows its name as a program to start, and fails with exit code 1.
