# D639. M9 Task 39: config probe run r2 applied; the six Get*Interface rows out of scope; the Azure HSM registration out of the seed; notification, open and cross-process writes (amends D630, D633, D635, D638)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D640, D643, D1342
- **Superseded by:** —

**Decision.** This entry records two decisions and applies native run r2.
The user takes the six `Get*Interface` rows out of scope (2026-12-01).
The Azure Integrated HSM registration leaves the seed under D607. r2
settles what D635 and D638 left open: `docs/m9-evidence/task39-bcrypt-config-r2-windows/m9_bcrypt_config_probe/`,
GitHub run 46728267302, windows-2025, 10.0.26100, built from 2bec83d,
1552 lines, exit 0, `done`, empty stderr, every digest `restored=yes`.
Slice 2b's notification, configuration-following open and enumeration,
and cross-process writes are designed here, before their code.

**1. The six `Get*Interface` rows.** The user, 2026-12-01: "if windows
does not have these functions then we obviously do not need to implement
them."
- 26100's `bcrypt.dll` lacks them (r1 `exports-count present=60`,
  `missing Get*Interface`; D635 item 1).
- `api/scope.txt` gains a rule before D195's `plan bcrypt.dll * M9` that
  gives `GetCipherInterface`, `GetHashInterface`,
  `GetAsymmetricEncryptionInterface`, `GetSecretAgreementInterface`,
  `GetSignatureInterface` and `GetRngInterface` the target `wontfix`. The
  ledger regenerates them as `wontfix-kept`, still in Task 39's family.
  `api-status --check` passes, and the ledger generator reports no errors.
- minwine does not export them.
- Task 39's universe becomes the 60 names 26100 exports.
- D633's tables remain the router's contract with provider images
  (D636), which export these names. This amends D630 item 1 and D633.

**2. The Azure Integrated HSM KSP leaves the seed** (D638 item 7).
Microsoft's Azure Integrated HSM overview
(https://learn.microsoft.com/azure/security/fundamentals/azure-integrated-hardware-security-module-overview,
read 2026-12-01) says the guest driver and key service provider are
installed from the AziHSM-Guest repository on supported Azure VMs. Neither
r1 nor r2 shows the provider to be an inbox component (the probes print
only the registered image name, `azihsmksp.dll`). It is therefore a value
of the runner's virtual-machine image (D607), and it is removed: the
generator `docs/m9-cng-config-seed.awk` excludes the provider's key, and
drops its name from `Local\Default\00010001\Providers`, so the seed shows
the registrations an inbox system has. The replay tests allow exactly
these differences.

**3. What r2 settles.**
- **Property size query** (D638 item 5's open point, D635 item 5). It
  answers `max(length, 8)`: 8 for lengths 1 to 8, and the length itself
  from 9 up [`r2-prop-sizes`]. The allocation and the caller's buffer use
  the exact length.
- **Failure `*pcbBuffer`** (D638 item 2). Every query kind that fails
  with `STATUS_NOT_FOUND` while allocating writes 384 [`r2-fail-cb`].
  `STATUS_INVALID_PARAMETER` and every failing size query leave it
  untouched.
- **`BCryptConfigureContextFunction` with NULL.** It deletes the function's
  key, with its flags, providers and properties. The name stays in
  `Functions`. Later queries answer `STATUS_NOT_FOUND`. NULL on an absent
  function succeeds [`r2-configure-fn-null`, `registry-r2-ctx-*`]. This
  corrects 2a's "writes nothing".
- **A function's own flag.** A function whose key carries
  `CRYPT_EXCLUSIVE` and no providers resolves to `STATUS_NOT_FOUND`,
  without falling back to `Default` or the registrations
  [`r2-resolve-steps provider-removed=0xc0000225`]. This is what
  `CRYPT_CONTEXT_FUNCTION_CONFIG`'s Learn page says: the function is
  limited to the providers registered for it.
- **The 0xC000003E resolution.** r1's one `STATUS_DATA_ERROR` is not
  reproduced by r2's step-by-step build of the same state. Every step
  answers success or `STATUS_NOT_FOUND`. minwine does not model it, and
  it stays a recorded difference.
- **Property references.** The resolution answers a function's
  properties as `CRYPT_PROPERTY_REF`s, in the 8-aligned layout D638
  item 1 describes [`r2-resolve-aes … props=1 prop=…KeyLength:4:…80000000`].
  minwine adds them.
- **An image without tables.** Naming a provider whose image exists but
  exports no table gives `STATUS_ENTRYPOINT_NOT_FOUND` (0xC0000139), by
  bare name or full path. A full path that does not exist gives
  `STATUS_DLL_NOT_FOUND`. With no provider name, the open succeeds past
  both [`r2-open-*`]. So 26100 takes a full path. The open falls through
  any failing provider; whether it would also pass a provider whose open
  itself fails is the router's (slice 3).
- **The 0x10002 list** (D638 item 5). The filter is the group policy
  `HKLM\SOFTWARE\Policies\Microsoft\Cryptography\Configuration\SSL\00010002`.
  Its `Functions` is a REG_SZ comma list of 10 suites, and it also holds
  `EccCurves` [`registry-policy-*`]. That is the runner image's policy,
  not an inbox default, so nothing of it is seeded. minwine reads the
  policy key when it exists: for interface 0x10002 in any context, the
  comma list replaces the stored list in enumeration and resolution. A
  fresh prefix has no policy, so it answers the stored list, and the
  replay of r1/r2's 0x10002 lines runs with the policy loaded.

**4. Notification** (D635 item 8). `BCryptRegisterConfigChangeNotify`
does the following:
- It creates an unnamed `SynchronizationEvent` with `EVENT_ALL_ACCESS`,
  not inheritable, and records it in a process list.
- On the first registration it starts one watcher thread. The thread arms
  `NtNotifyChangeKey` (subtree, any change) on `Configuration` and
  `Providers`, with an event of its own, and sets every recorded event
  each time either completes.
`BCryptUnregisterConfigChangeNotify` takes the handle out of the list
when present and returns `NtClose`'s status for it, as r1 shows. That
means closing a handle the list never held too. NULL gives
`STATUS_INVALID_PARAMETER`.

Every write through the configuration exports also sets this process's
events at once. Another process's writes reach them through the watcher.
A program's direct registry write signals as well, a recorded difference:
26100's channel cannot be seen, and a private key or object would be one
more difference a program could see.

**5. Open and enumeration follow the configuration** (D635 item 7;
named extensions of Task 35's rows, owner unchanged, D630 item 3).
- `BCryptEnumProviders(alg)` answers the providers of `Default`'s
  resolution of the algorithm, all providers, in order, each name once.
- `BCryptOpenAlgorithmProvider` with a provider name: the primitive
  provider by any case of its name, as now. A registered provider has its
  `UM\Image` loaded through `LdrLoadDll` (a bare name from the guest
  system directory, or a full path), and its interface's `Get*Interface`
  export is looked up:
  - the loader's failure is returned unchanged (`STATUS_DLL_NOT_FOUND`);
  - a missing export gives `STATUS_ENTRYPOINT_NOT_FOUND`;
  - an image that has the export answers `STATUS_NOT_IMPLEMENTED` until
    slice 3's router drives it, the one place the router plugs in.
- With no name, the open tries the resolution order and returns the first
  success, or the first failure's status when none succeeds.
- A loaded image that fails is unloaded again.

**6. Writes across processes.** The writer lock becomes a named mutant in
the prefix's shared named-object namespace (D532), created by `bcrypt.dll`
through `NtCreateMutant` and held around each read-modify-write.
- It is abandon-safe: a writer that dies frees it, and the next owner
  gets `STATUS_ABANDONED`, which counts as acquired.
- It is cross-process within the prefix.
- It leaves nothing in the registry.
- minwine has no registry transactions (`*Transaction*` is `wontfix` in
  `api/scope.txt`), and a lock key would survive a crashed writer.
The name sits in `\BaseNamedObjects` with a `minwine` prefix. It is one
more object than 26100 makes there; Windows serializes in its own
component.

**What this rules out.** Exporting the six names, seeding the Azure HSM
registration or the runner's Schannel policy, a manual-reset or
registry-only notification, opening a third-party image without its
loader status, and a writer lock that works only within one process.
