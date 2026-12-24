# D72. Process exit with threads running (decided before M6)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** D1106
- **Superseded by:** —

Answered by the user. Windows' `ExitProcess` first ends every other thread, then runs `DLL_PROCESS_DETACH` on the exiting thread alone, then ends the process; detach code may rely on that. Ending another thread is a non-goal (plan §1), but exit needs the effect, so the other threads are parked:

1. **`NtTerminateProcess(NULL)`.** The broker cancels every other thread's waits: the workers stop without replying. From then on the broker serves only the exiting thread's slot.
2. **Parking at a safe point.** The runtime sends every other host thread a reserved real-time signal.
   - A thread in guest code parks inside the handler, in `sigsuspend` for good.
   - A thread inside the gate (host code) only sets a flag in the handler, and parks when it leaves the gate. A thread parked while holding a runtime lock would deadlock the detach that follows.
   - A thread blocked on its slot is parked already, since no reply will come.

   The exiting thread waits at most about 100 ms for the acknowledgements, then goes on.
3. **Detach, then exit.** `DLL_PROCESS_DETACH` runs on the exiting thread. Then comes `NtTerminateProcess(-1)` with D67's rule (no slot is served after the recorded exit, and the child is killed one second later if it lingers), then `exit_group`.

When the child dies, the supervisor cancels every engine wait, then wakes the workers as in M5.
