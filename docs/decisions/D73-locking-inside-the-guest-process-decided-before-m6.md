# D73. Locking inside the guest process (decided before M6)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** D791, D1425
- **Superseded by:** —

Answered by the user. The hot locks never reach the broker.

- **Thread parking.** `NtWaitForAlertByThreadId` and `NtAlertThreadByThreadId` are `Local` calls on a per-thread futex word kept in runtime (host) memory, not in the TEB, with `FUTEX_PRIVATE`. The synthetic thread id is looked up in the runtime's thread table.
- **Address waits.** `RtlWaitOnAddress`, `RtlWakeAddressSingle` and `RtlWakeAddressAll` in ntdll: a hash table of waiter lists whose threads park through the calls above, as Windows does since Windows 8. Critical-section contention (the `Rtlp*` waits moved to M6 in D48), SRW locks, condition variables, `InitOnce` and `WaitOnAddress` are built on them.
- **The heap** gets a lock per heap (a critical section, as on Windows) that honours `HEAP_NO_SERIALIZE`; this lifts D48's "nothing is serialized until M6". The PEB lock is a critical section.
- **The loader lock** is a runtime-side re-entrant lock (owner thread id, count, condvar) held across the whole of `LdrLoadDll`, unload, shutdown and thread attach and detach, guest callbacks included. It is re-entrant because `DllMain` may load libraries itself (D52), and it deadlocks exactly where Windows' loader lock does.
- **TLS arrays** have a fixed capacity of 256 entries (the module limit, D46), so they never move. A DLL with a TLS directory that loads later gets a block in every live thread, under the loader lock, as Windows does since Vista (completes D55).
- **The VA manager** keeps its mutex (D43).
- **The broker** is not locked during waits (D69).
