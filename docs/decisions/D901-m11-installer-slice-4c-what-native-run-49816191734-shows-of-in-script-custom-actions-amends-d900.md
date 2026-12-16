# D901. M11 installer slice 4c: what native run 49816191734 shows of in-script custom actions (amends D900)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Native run 49816191734 of `m11_msi_custom_action` on Windows Server 2025 (evidence in `docs/m11-evidence/msi-custom-action/run-49816191734/`) passes all 38 checks. The Learn rules D900 took hold, and the points D900 left to the probe are settled as follows. minwine follows each of them. The user asked for the probe on 2026-12-16 and approved the run.

**D900's rules that held.**
- Deferred actions run after every immediate action, in script order, with the `CustomActionData` of their scheduling: a later change of the property did not reach them.
- The commit action runs after the last deferred action. Rollback actions do not run when the script succeeds.
- When a deferred action fails, the install returns 1603, and the rollback actions written before it run. The one sequenced after it and the commit action do not.
- `MsiGetMode` is TRUE only for SCHEDULED in a deferred action, ROLLBACK in a rollback action and COMMIT in a commit action. In an immediate action it is FALSE for all three.
- A deferred action reads `ProductCode` and `MsiGetLanguage` (1033), and gets an empty value for another property (`ProductName`).
- NoImpersonate, an impersonated (plain 0x400) and a TSAware action all ran with the same rights.
- The Target of in-script EXE actions is formatted when they are scheduled: a type 34 action ran `[CAEXE]`, which is not in the deferred session. A type 34 action ran in its directory, a type 50 one in System32, as D899 has for immediate ones.
- A deferred action sequenced after `InstallFinalize` fails the install with 1603 (Windows logs error 2762, "Unable to schedule operation").

**What the probe showed** (D900 left these open):
- **`MsiSetProperty`** in every in-script action returns 6 (`ERROR_INVALID_HANDLE`), and nothing is set. minwine returns the same.
- **`MsiGetActiveDatabase`** gives 0 in every in-script action. minwine does the same.
- **`MsiFormatRecord`** in every in-script action gave nothing back: the buffer stayed empty, though the template had literal text. The return code was not recorded. minwine returns `ERROR_INVALID_HANDLE` without writing (inferred), and the next native run records the code. If it differs, a new decision replaces this rule. `MsiProcessMessage` still writes the action's message to the log.
- **`UserSID`** is set in every session, the immediate one included. minwine's msi.dll adds it to the system properties as the text form of the process token's `TokenUser` SID.
- **A commit action's session** has no `ProductCode`, and `MsiGetLanguage` gives 0 there. Deferred and rollback actions have both.
- **Rollback order.** Rollback actions run in reverse script order.
- **A failing commit action** makes the install return 1603, and every rollback action written so far runs in reverse order, the one sequenced after it included. That one never runs when a deferred action fails before reaching it.
- **`ERROR_NO_MORE_ITEMS`** from a deferred action ends the script: the later deferred action did not run, and the install returned 0. minwine skips the remaining operations and then runs the commit actions as after any successful script (inferred: the probe had no commit action in that install). From a rollback or a commit action, it counts as success (inferred).
- **An asynchronous deferred EXE** (0x80 with 0x400) is accepted. It had run before the install returned, so the install waited for it. minwine waits for it when the script ends, whether the script succeeded or failed, and logs and ignores its exit code, as D899 has for immediate Async actions (the exit code is inferred: the probe's EXE exited with 0). Async with Continue, and Async on a rollback, commit or DLL in-script action, still fail visibly: Learn forbids async rollback actions, and the rest were not observed.

**Seen but outside 4c.** In an immediate action, Windows' `MsiGetMode` is also TRUE for `MSIRUNMODE_OPERATIONS` (5), `MSIRUNMODE_CABINET` (8) and `MSIRUNMODE_ZAWENABLED` (13). minwine answers FALSE for them, as before. No target is known to read them, so they are left for when one does.

The rollback of file and registry operations against rollback actions was not probed: `ca.msi` installs nothing. minwine keeps D900's single undo stack.

This rules out property writes from in-script actions, a database handle in them, and running the rest of the script after `ERROR_NO_MORE_ITEMS`.
