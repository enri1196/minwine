# D1614. The log names each program of Steam's install-script step and how it ended

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The host setup (D837) has a switch, `report_programs`. With it, the
log gets one line for each program that ends and one for each that does not
start:

```
program VCRedist_x86.exe ended with exit code 0 (0x00000000)
program setup.exe did not start: status 0xc000007b
```

Children inherit the switch. The CLI turns it on for Steam's install-script step
(D1611) and for nothing else.

**Context.** Valve's program ends with status 0 whatever its installers did, and
its own log does not name them. Without these lines a game that lacks a runtime
gives no hint that the runtime's setup failed.

**Consequences.**
- A program writes its own line, before its exit is visible to the one that
  started it, so the line is there even if the starter ends at once. A program
  that another one kills writes none.
- The line gives the exit code and does not judge it: 3010 and 1638 are no
  failures. It names the program by its file name.
- The lines go where the run's diagnostics go: under Steam, into
  `compatdata/<appid>/minwine/logs/`.

**Ruled out.** The lines in every run: a test's or a game's children end with
codes of their own, and the output of a run is compared in the conformance cases.
