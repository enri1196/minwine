# D49. Self-checking cases for what the oracle lacks (M3)

- **Status:** active
- **Recorded:** —
- **Milestone:** M3
- **Amended by:** —
- **Superseded by:** —

Wine 11.20 does not export `RtlInitStringEx`, `RtlInitUTF8String(Ex)`, `RtlFreeUTF8String`, `RtlUTF8StringToUnicodeString`, `RtlUnicodeStringToUTF8String`, `RtlIsZeroMemory`, `RtlValidateUnicodeString` or `RtlGetCriticalSectionRecursionCount`. It also ignores `RtlFindCharInUnicodeString`'s documented case-insensitive flag. So no golden can be recorded for them.

A conformance case may say `oracle = no`. Its program checks its own results against the documented Windows behaviour, prints `FAIL <check>` for each failure, and exits with the number of failures. `cargo xtask oracle` skips it, and `cargo xtask conformance` requires exit 0. That is an assertion-based test, not a hand-written golden, so the rule that goldens come only from the oracle stands. `ntdll_selfcheck` is the first such case.
