# D1342. M11: bcrypt counts configuration writes, so no change is lost

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The writes to the CNG configuration are counted across the processes of a prefix, and the watcher of `BCryptRegisterConfigChangeNotify` tells another process's change by that count. This replaces the part of D639 item 4 that told it by timing. The user asked on 2026-12-26 for the race that D1341 reports to be fixed.

**What was wrong.** Another process's change was lost in two cases:

- **After a write of this process.** The watcher waits until the registry is quiet for 50 ms, because one write is several registry changes. If this process had written meanwhile, it set no event, because the write had set them already. A write of another process in the same 50 ms was lost with it.
- **After a registration.** The first registration starts the watcher's thread and returns. A change made before the thread watched the registry was not seen.

`tests/guest-progs/m11_bcrypt_notify_race.c` forces both. Of 8 changes each, the event was set for 0 after a write and for 2 after a registration, in every one of four runs.

**The count.** It is the count of a named semaphore, `\BaseNamedObjects\minwine-bcrypt-cng-configuration-writes`, beside the writers' mutant (D639 item 6), and nobody waits on it. A writer adds one with the mutant held, before it changes the registry. Each process also counts its own writes, so the rest are the other processes'. The registration reads the count before it starts the watcher, and hands it over. The watcher reads it once the registry is quiet, with the mutant held, so that no write is half done. It sets the events if another process wrote.

**In the types.** `Writer::lock()` takes the mutant and gives a guard, and only the guard counts a write or reads the count. Neither can be done without the lock. The types would not have found this fault: every access was locked, and the reasoning about time was wrong.

**What stays.**

- One write sets an event once.
- A direct registry write is not counted. It sets the events unless this process wrote in the same moment. Windows never sets them for one, so this stays the recorded difference of D639.
- Two changes of another process that are more than 50 ms apart set the events twice, as they are two changes.

**Ruled out.** A counter in the registry would leave a value there that Windows does not have, and that outlives its processes. Comparing the keys' last-write times would read the whole tree after every write.

**Also changed.** `m9_bcrypt_config` accepts `ext` for a word that is text. The probe prints a word as `ext` when it is the address of mapped memory, and the text "er" is the number 0x720065, which is mapped in some runs. The case failed then for no fault of the DLL.

**Checks.** The new case passes in both widths, idle and with twelve programs at once on four processors. `m9_bcrypt_config` passed in 8 of 8 runs, where it had failed in 10 of 10, and in 11 of 12 on the loaded machine; the twelfth got the second of a child's two changes as a signal of its own. The code of every other DLL is the same byte for byte.
