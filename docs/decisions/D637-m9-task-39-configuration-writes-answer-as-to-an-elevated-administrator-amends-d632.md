# D637. M9 Task 39: configuration writes answer as to an elevated administrator (amends D632)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The user chose D632 item 5's option (a) on 2026-12-01: for
the CNG configuration, minwine's processes are an elevated administrator,
as they are for D305's registry. Configuration writes succeed, and later
queries in every process of the prefix see them.
`BCryptSetAuditingInterface` gives the elevated administrator's answer,
`STATUS_PRIVILEGE_NOT_HELD` (D635 item 10).

**Context.** On 26100 (D635 item 9) every read succeeds for a caller
without administrator rights, while every write gives
`STATUS_ACCESS_DENIED`. That holds both impersonating a restricted token
and in a process started with one. The keys' security descriptors give
Users read access and Administrators and SYSTEM full control. minwine has
no access check on registry keys (D305). Its tokens carry a medium label
(D543), but nothing checks that label against a key.

**Consequences.** `bcrypt.dll` performs no token check of its own. A write
fails only where minwine's registry fails it, and such a failure is
returned as the NTSTATUS the registry gives. The non-elevated answers stay
recorded in r1 and D635 item 9, for the day minwine models other
identities. The `m9_bcrypt_config` case's writes therefore succeed under
minwine. On the native runner, which is elevated, they succeed too.

**What this rules out.** A token check in `bcrypt.dll` that the registry
does not make, and a configuration that programs can read but not write
under minwine.
