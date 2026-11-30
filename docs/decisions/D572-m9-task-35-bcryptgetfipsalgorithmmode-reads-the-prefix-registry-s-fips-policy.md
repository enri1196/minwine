# D572. M9 Task 35: BCryptGetFipsAlgorithmMode reads the prefix registry's FIPS policy

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D574
- **Superseded by:** —

**Decision.** `BCryptGetFipsAlgorithmMode` reports the Windows FIPS
policy as the prefix's registry holds it: the REG_DWORD value `Enabled`
of `HKLM\System\CurrentControlSet\Control\Lsa\FipsAlgorithmPolicy`, read
through ntdll's `NtOpenKey` and `NtQueryValueKey` (Tasks 18 and 19, D304
to D308) at each call. Nonzero reports TRUE; zero, an absent value or an
absent key report FALSE. It never reads a host kernel flag
(`/proc/sys/crypto/fips_enabled`), an environment variable or an
algorithm name, and minwine makes no FIPS 140 validation claim. The user
named the registry policy on 2026-11-30.

**Context.**
- "BCryptGetFipsAlgorithmMode function (bcrypt.h)"
  (https://learn.microsoft.com/en-us/windows/win32/api/bcrypt/nf-bcrypt-bcryptgetfipsalgorithmmode):
  `pfEnabled` receives zero when FIPS compliance is not enabled and
  nonzero when it is; STATUS_INVALID_PARAMETER when `pfEnabled` is not
  valid. The page does not say where the setting comes from.
- "System cryptography: Use FIPS compliant algorithms for encryption,
  hashing, and signing" (Windows 10 security policy reference,
  https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-10/security/threat-protection/security-policy-settings/system-cryptography-use-fips-compliant-algorithms-for-encryption-hashing-and-signing):
  the policy is Disabled by default on clients and stand-alone servers,
  and changes take effect without a restart. The page names the policy,
  not its registry value; the value's name is the user's (above) and the
  probe lists what the runner's key holds.
- "Federal Information Processing Standard (FIPS) 140 validation"
  (https://learn.microsoft.com/en-us/windows/security/security-foundations/certification/fips-140-validation):
  since the April 2024 updates Windows runs its self-tests without the
  legacy policy, which now mainly affects BitLocker; the MDM equivalent is
  the Cryptography CSP's `AllowFipsAlgorithmPolicy`.

**1. Reading.** Each call opens the key with `KEY_QUERY_VALUE` and reads
`Enabled`; there is no cache, because the policy page says changes apply
without a restart. A value of another type or size reports FALSE
(**to check (probe, fips)** only as far as the runner shows its own
value; the runner's policy is never changed). `MDMEnabled` or any other
value the probe's listing shows under the key is recorded in the entry
that applies the run and is not read until then.

**2. Arguments.** A NULL `pfEnabled` returns Windows' answer (**to check
(probe, fips)**; documented STATUS_INVALID_PARAMETER, possibly a fault).
The written value is 0 or 1 (`BOOLEAN`); which nonzero value Windows
writes is **to check (probe, fips)**.

**3. The prefix seed.** If the runner's registry has the key with
`Enabled` = 0, the prefix registry seed gains the same key and value
(`crates/registry`, D304), so a fresh prefix reads as a default Windows
does; otherwise nothing is seeded and the absent key reports FALSE.

**4. What it does not mean.** minwine's algorithms are not a validated
module. With the policy on, `bcrypt.dll` still offers every advertised
algorithm (D570); it does not refuse algorithms or change behaviour
because of the flag, which matches the documented legacy role of the
policy. Whether Windows' primitive provider refuses anything in that mode
cannot be observed on the hosted runner without changing its security
policy, which the native workflows never do; it stays a documented open
point owned by Task 48's native matrix.

**What this rules out.** A FIPS answer from the host kernel, the
environment or an algorithm name; caching the policy; claiming FIPS 140
validation; changing the runner's security settings to observe it.
