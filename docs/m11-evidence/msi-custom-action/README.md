# Native runs of m11_msi_custom_action (installer slices 4a and 4b, D930, D931, D932)

Each run of `.github/workflows/m11-three-games-windows.yml` is filed unedited under
its run id, with the workflow's own SHA256SUMS lines for those files.

- 49773614630 (cc1d437): failed in the build job. The pinned llvm-mingw's
  winreg.h lacks `RRF_SUBKEY_WOW6464KEY`, so the checker did not compile and
  nothing ran on Windows. Fixed in 38250e6.
- `run-49774766281/` (38250e6): every install of ca.msi returned 1603 on
  Windows Server 2025, the SKIPCA one included. 15 of 22 checks failed. The
  checker printed no reason, so the next run prints the Windows log's failing
  lines.
- `run-49778615815/` (1eb17df): the log lines show why: CostInitialize
  stops with error 2728, "Table definition error: Feature". ca.msi's
  Feature table lacked the standard Description and Directory_ columns
  (and its Component table KeyPath). A fixture bug, not one of D932's
  rules. minwine does not check table definitions, so it installed the
  package. The fixture now has the standard columns.
- `run-49785920533/` (d30de05): 20 of 22 checks pass on Windows. Two
  contradict D932: `exe-binary-current-directory` (a type 2 EXE does not
  run in the caller's current directory) and `async-fail-1603` (an Async
  action exiting with 9 did not make the install return 1603). The run
  printed neither the directory nor the return; the next run does.
- `run-49789757277/` (afb01b3): types 2 and 50, waited for or Async, ran
  in System32; type 34 in its directory. The ASYNCFAIL install returned 0:
  an Async action's exit code is ignored. `exe-no-wait-not-waited-for`
  failed too: the install took more than the 3 s the no-wait EXE slept, so
  the 1 s and 3 s timings were too short to tell anything. Recorded as D933;
  the fixture now waits 8 s and 30 s.
- `run-49793174197/` (7deea50): all 22 checks pass on Windows Server 2025,
  exit 0. D933's rules hold, and the Async action (8 s) is waited for at
  the end of the sequence while the 0xC0 one (30 s) is not. This is the
  native run that closes slice 4b (D932, D933).
- `run-49816191734/` (dea86e3): installer slice 4c's probe (D934), before
  the engine change. All 38 checks pass on Windows Server 2025, exit 0.
  Deferred actions run after the immediate ones in script order with the
  `CustomActionData` of their scheduling. The commit action runs after the
  script; rollback actions run in reverse order after a failure, every one
  written so far after a failing commit action. Recorded as D935 with what
  the open points showed: `MsiSetProperty` returns 6 there, `UserSID` is set
  in every session, a commit action sees no `ProductCode` and language 0,
  `ERROR_NO_MORE_ITEMS` ends the script with success, and an asynchronous
  deferred EXE is waited for. The `deferout` install printed its log lines,
  because the checker expected 0 where Windows returns 1603 (error 2762);
  those lines carry Windows Installer's own process and thread numbers.
- `run-49822832112/` (db8a8da): installer slice 4c with the engine change
  (D934, D935). All 52 checks pass on Windows Server 2025, exit 0: the
  probe's observations, now checks, hold. `MsiFormatRecord` returns 6
  (`ERROR_INVALID_HANDLE`) in every in-script action, the code D935 had
  inferred and minwine returns. This is the native run that closes slice 4c.
