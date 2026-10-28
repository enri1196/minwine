# Task 10 implementation plan

Starting point: `2b00751`, branch `m8b-corpus-runner`, with Task 09's three
documentation files uncommitted. Preserve those changes. Do not commit/push.

1. Implement binary32/binary64 exact operations in safe `crt::math`, with
   explicit rounding, result bits and semantic exception/error information.
   Use integer significands for rounding/decomposition/residuals and a bounded
   exact integer accumulator for software FMA. Keep instruction access behind
   the safe provider interface. No production host math dependency.
2. Add SSE2 square-root and environment providers in the existing permitted
   guest intrinsic file and host `sys`; preserve caller controls and flags.
   Add default-off glibc references in `sys` and the D122-authorized target-only
   `crt` dev dependency. Keep reference symbols distinct from implementation.
3. Test independent exact boundary vectors and the D122 seeded reference
   design in all four modes and both precisions. Persist worst-error witnesses,
   special-value/effect failures and reference/library/toolchain identities.
4. Connect the Task 10 exports/aliases in UCRT, the retained ntdll exact subset,
   and msvcrt's frexp/ldexp with independent state. Test guest ABI, errors,
   rounding, denormals, preserved environment, aliases and exceptions. Keep
   honest partial status for any unvalidated behavior; do not hide failures.
5. Add reference execution to host CI. Regenerate API status through xtask,
   run focused tests, guest binary checks and the task validation contract.
   Record evidence and exactness arguments, then mark done only if criteria pass.

Task 11 retains transcendentals, complex/internal primitives and other D122
families; it is not implemented by this task. No third-party dependency or
unsafe lint exception is introduced.
