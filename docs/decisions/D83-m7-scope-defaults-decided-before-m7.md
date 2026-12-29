# D83. M7 scope defaults (decided before M7)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** D1192, D1431
- **Superseded by:** —

Answered by the user.

- **Extended context:** the legacy part only. `GetEnabledXStateFeatures` and `RtlGetEnabledExtendedFeatures` report x87 and SSE, so the `InitializeContext`, `CopyContext`, `LocateLegacyContext` and extended-context family works for legacy state. AVX state (`CONTEXT_XSTATE`) moves to later.
- **Windows error reporting** (`RtlReportException`, `RtlReportExceptionEx`, `RtlWerpReportException`): wontfix.
- **`RtlGuardCheckLongJumpTarget`** accepts every target. minwine does not enforce Control Flow Guard.
- Dispatching stack overflow (D76), Windows' possible catching of exceptions in `DllMain` (D79), and reading or setting another thread's context (D78, plan §1) stay outside M7.
