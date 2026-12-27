# D1360. M11: gameux is typed, and one program changes its list at a time

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** gameux.dll is converted as setupapi was (D1359): its exports, its methods, its imports and its own functions say in their types what a pointer, a handle, an interface or an error is, where they took a `u64`. The user approved the conversion on 2026-12-27. The list of registered games is now used by one thread of one program at a time. It amends D1209 and D1264.

**Types.**
- `Games` is the list of games while this thread has it. `Games::lock()` gives it, and dropping it gives it back. Looking for a game, registering one and removing one are its methods, so none of them can be done without the lock.
- `Game` is a registered game, `Scope` for whom it is registered, `Key` an open registry key that is closed when dropped.
- `HResult` is what a method answers, and `Win32` a system error code. One becomes the other through `From` only.
- `Object<IGameExplorer>` is the object. Its method table is a `static` of typed functions, so a method with other arguments than its place in the table has does not compile. The tables were made on the heap at the first use. Assertions check each place against `nt_types`' tables.

**The race.** `AddGame` and `InstallGame` looked whether a game was registered and then registered it, and every search went through the registry's keys by index. Nothing kept others out. Seen with the old DLL:
- Two threads or two programs that registered the same game at once got two instance IDs in 74 to 94 of 100 cases, and the game was in the list twice. `RemoveGame` and `UninstallGame` remove one of them.
- While another thread or program registered and removed other games, one of about ten searches did not find a game that was there. `AddGame` then registered it again under another instance ID.

**The lock** is a named mutex, `minwine.GameUX.Games`, because every program of a prefix uses the same registry. If a program ends while it has the list, the next one gets it: within 0.3 seconds in a test that killed one 60 times in each width. Whether a file has a game definition is looked at before the lock is taken. `VerifyAccess` and `CheckAccess`, which games call at each start, do not take it.

**What programs see, besides.** `InstallGame` without a folder takes the file's. For a path with `/` it stored an empty folder, and for a file in the root `C:` in place of `C:\`. Both are the folder now (inferred).

**What stays the same.** The order of the checks, every answer and what is in the registry.

**What is left.** The registry has no transactions. A program that ends between making a game's key and writing its two values leaves a key that is no game's: it is passed over, as before.

**What it rules out.** An SRW lock in the DLL. It keeps this program's other threads out, but not another program.

**Checks.**
- Cases `m11_gameux_edges` and `m11_wow64_gameux_edges` have 20 checks each in four groups. With the old DLL 8 fail in each width.
- A throwaway program made 4,000 random calls in each of four runs, and compared each answer and the registry after it. All 16,000 are the same as the old DLL's. So are the 62 lines that `m11_gameux probe` prints in each width.
- To register a game and remove it takes 43 to 59 µs, and took 38 to 72; with 20 other games 323 to 479 µs, and took 306 to 531.
- Nothing new was run on Windows. Run 51756426351 shows results only (D1264).
