# D933. M11 installer slice 4b: EXE custom actions run in System32, and an Async action's exit code is ignored (amends D932)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Two of D932's rules are replaced by what Windows Server 2025 did in native run 49789757277 of `m11_msi_custom_action` (evidence in `docs/m11-evidence/msi-custom-action/`):
- **Current directory.** EXE custom actions of types 2, 18 and 50 run with System32 as their current directory: the `System64Folder` property, `C:\Windows\System32\`. D932 had them inherit the installing process's directory. Type 34 still runs in its Directory, as D932 says and the run confirmed. On Windows, System32 is the current directory of the installer service that runs the execute sequence. minwine runs the sequence in the installing process (D925), so it passes that directory to `CreateProcessW` instead. Type 18 was not run natively, because `ca.msi` installs no files. It gets the same directory because Windows starts it through the same service.
- **Async exit codes.** An Async action (0x80) without Continue is still waited for when its sequence ends. Its exit code is logged and ignored, so a nonzero code does not fail the install. In the run, the ASYNCFAIL install returned 0 although its Async action exited with 9. D932 had followed Learn's "Custom Action Return Processing Options", which says the code is checked.

The rest of D932 held in runs 49785920533 and 49789757277:
- types 2, 34 and 50 run;
- an exit code other than 0 fails a waited-for action with 1603;
- Continue ignores the exit code;
- Async with Continue (0xC0) is not waited for.

That the install waits for Async actions at the end of the sequence was not shown: the timings of the first fixture (1 s and 3 s) were shorter than the native install's own run time. The fixture now sleeps 8 s in the Async action and 30 s in the 0xC0 one, and the next native run checks the wait. If Windows does not wait, a new decision replaces that rule too.
