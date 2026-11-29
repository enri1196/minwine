# D555. M9 Task 34 slice 3: the engine thread and operation 115 as built (amends D550)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D560
- **Superseded by:** —

**Decision.** Six points of D550 change with slice 3's first end-to-end
path (`guest-dlls/xaudio2_9`, `crates/runtime/src/xaudio2.rs`). They were
settled while the code was written, not before it, and are recorded here
for the main session's review with the code (Task 34's execution record,
slice 3). None changes what a program observes of Windows' answers in D554.

1. **The engine thread owns the mastering voice and the engine's end**
   (amends D550 item 9). The mastering voice is created and destroyed by
   commands that run on the engine's thread, and that thread itself runs
   operation 115 `ENGINE_RELEASE` (FAudio_Release) after it leaves its
   loop. The program thread that made the last Release asks the thread to
   quit, waits for it at most 10 s (a line is logged and the engine left if
   it does not end) and frees the object. So the runtime's per-engine pass
   lock (the mastering voice) is only ever taken by the engine's thread,
   and no thread waits on another's pass there. A thread a callback ended
   (below) runs nothing; the last Release then ends the engine from the
   releasing thread.
2. **UnregisterForCallbacks from a callback takes effect at once**
   (amends D550 item 7's deferral). The DLL walks its engine-callback list
   holding the list's SRW lock shared on the engine thread; an
   Unregister from inside a callback clears the entry without the lock
   (other writers wait for the walk), so the walk skips it and the object
   gets no call after Unregister returns. An Unregister on another thread
   waits for the walk in progress, which is Windows' documented wait for
   the processing thread.
3. **CreateSourceVoice from a callback** answers `XAUDIO2_E_INVALID_CALL`
   (D550 item 7's "otherwise"): r1 did not try it, and no host test shows
   FAudio's voice walk takes a voice added during the pass. **To check**: a
   later probe run (a CreateSourceVoice in OnProcessingPassStart) and a
   `sys` host test.
4. **XAudio2Create does not start the platform's audio part** (amends
   D550 item 9's `START`): FAudio's core needs nothing of SDL's audio (D553),
   and the mastering voice's client starts it through mmdevapi. What
   Windows' XAudio2Create answers with no audio device is **to check** (a
   run with `audio=none`).
5. **One quantum per buffer and per PASS** (amends D550 item 2's "as many
   whole quanta as the free space holds go through GetBuffer, PASS and
   ReleaseBuffer"): the engine thread loops GetBuffer(one quantum), PASS,
   ReleaseBuffer while the free space holds a quantum, and stops at once
   when a callback stopped or released the engine or destroyed the
   mastering voice (r1 `lifetime-cb-passes-after-release 0`; with several
   quanta per PASS, minwine gave one more pass).
6. **A guest exit inside a callback** (D550 item 6). The pass stops making
   callbacks, FAudio finishes the quantum, and operation 115 ends the gate
   call with `GateResult::Exit` or `GateResult::ExitThread`. A callback
   that calls ExitThread ends the engine's thread (no pass follows); one
   that calls ExitProcess ends the process with its code. `m9_xaudio2`
   checks both (the second gives the program's own exit code).

**What this rules out.**
- A program thread waiting on the runtime's pass lock.
- Passes after a callback stopped or released the engine.
