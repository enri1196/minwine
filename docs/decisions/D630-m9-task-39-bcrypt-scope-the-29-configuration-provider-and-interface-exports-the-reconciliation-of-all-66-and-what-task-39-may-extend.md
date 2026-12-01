# D630. M9 Task 39: bcrypt scope: the 29 configuration, provider and interface exports, the reconciliation of all 66, and what Task 39 may extend

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D635, D639
- **Superseded by:** —

**Decision.** Task 39 implements, in the guest `bcrypt.dll` with its
host-tested logic in `crates/cng`, the 29 exports plan Appendix B gives it:
the 22 configuration and provider functions (`BCryptCreateContext`,
`BCryptDeleteContext`, `BCryptConfigureContext`,
`BCryptQueryContextConfiguration`, `BCryptEnumContexts`,
`BCryptAddContextFunction`, `BCryptRemoveContextFunction`,
`BCryptEnumContextFunctions`, `BCryptConfigureContextFunction`,
`BCryptQueryContextFunctionConfiguration`,
`BCryptEnumContextFunctionProviders`, `BCryptAddContextFunctionProvider`,
`BCryptRemoveContextFunctionProvider`, `BCryptSetContextFunctionProperty`,
`BCryptQueryContextFunctionProperty`, `BCryptResolveProviders`,
`BCryptEnumRegisteredProviders`, `BCryptQueryProviderRegistration`,
`BCryptRegisterProvider`, `BCryptUnregisterProvider`,
`BCryptRegisterConfigChangeNotify`, `BCryptUnregisterConfigChangeNotify`),
the six provider-table exports (`GetCipherInterface`, `GetHashInterface`,
`GetAsymmetricEncryptionInterface`, `GetSecretAgreementInterface`,
`GetSignatureInterface`, `GetRngInterface`) and
`BCryptSetAuditingInterface`; and it reconciles all 66 ledger rows (D195's
64 plus `BCryptEncapsulate` and `BCryptDecapsulate`, D624). Recorded in
slice 1, before any code of the task. Every point Windows does not
document is marked **to check (probe, family)** and is settled by
`m9_bcrypt_config_probe` (D634) before the code that depends on it.

**Context** (slice 1, `master` at 3a71ff6, clean; Task 39's execution
record):
- `docs/m9-api-scope.tsv` gives Task 39 29 `bcrypt.dll` rows (rule
  `bcrypt-config-providers`), all `missing`, target and disposition M9.
  The other 37 rows are done: Tasks 35 to 37 `tested`, Task 38 two
  `tested` and six `partial` with recorded limits (D626 item 4, D629
  item 4); `BCryptGetProperty` and `BCryptSetProperty` (Task 35's rows)
  are `partial` with notes naming each task's extension.
- `exports.def` lists the 37 implemented names; the 29 are absent, so a
  static import gets the loader's fail-closed thunk (D568 item 3). Under
  minwine the slice 1 probe prints `observe missing` for each and its
  families that need them print `skipped`.
- Microsoft documents the 22 configuration functions in `bcrypt.h` and on
  Learn, except the four that are in the Cryptographic Provider
  Development Kit's `bcrypt_provider.h` only (`BCryptRegisterProvider`,
  `BCryptUnregisterProvider`, `BCryptAddContextFunctionProvider`,
  `BCryptRemoveContextFunctionProvider`, prototypes without a Learn page).
  The six `Get*Interface` functions and their tables are in
  `bcrypt_provider.h` (D633). `BCryptSetAuditingInterface` has no published
  prototype or page in any Microsoft source found (D633 item 5). Sources,
  as fetched and hashed: `target/m9/task-39/docs/` (`sources.txt`,
  `SHA256SUMS`).

**1. Scope.** The 29 exports with every interface, flag, table and mode
the headers define, as far as 26100 answers them. No export is added to
`exports.def` before its implementation and its tests exist (D568 item 3
stands); no success stub. `GetKeyDerivationInterface` and
`BCRYPT_KEY_DERIVATION_FUNCTION_TABLE` are in `bcrypt_provider.h` but not
in the export universe (`api/reference/exports-x64.tsv`); whether 26100's
`bcrypt.dll` exports it is **to check (probe, exports)**, and if it does
its owner is a question for the user, as `BCryptEncapsulate` was (D616
item 4).

**2. The reconciliation of all 66.** At the close-out every row has one
owner, a status, a positive or applicable negative test, native evidence
and its limits (instruction 4). The 37 done rows carry over as their
tasks closed them. For Task 35's two `partial` rows:
- `BCryptGetProperty`: its note names asymmetric keys "every family but
  the composites", while D626 item 1 records the composite keys'
  properties as implemented. The probe's `props` family asks every
  property name on Composite-ML-DSA and Composite-ML-KEM algorithm
  handles, pending keys and finalized keys of four parameter sets (**to
  check (probe, props)**); with that run it is promoted to `tested` or its
  note names what is left.
- `BCryptSetProperty`: stays `partial` for the three NUMS curves and
  explicit parameters no crate defines, left out by the user's decision
  (D626 item 4); the composite keys' setter answers are re-observed in the
  same family.

**3. What Task 39 may extend.** If 26100 shows that the configuration
changes what Task 35's exports answer (the provider list of
`BCryptEnumProviders`, which provider `BCryptOpenAlgorithmProvider` opens,
what a registered provider name opens to; **to check (probe, provider,
precedence)**), Task 39 extends those rows as named extensions with their
owners unchanged, as D579 and D608 did, and their notes say so.

**4. Not changed.** `bcryptprimitives.dll` and `ProcessPrng` stay M11
(D195): if 26100's tables point into `bcryptprimitives.dll`, minwine's
point into its own `bcrypt.dll` (D633 item 3). No crypto crate is added
for this task, and no other DLL's export moves.

**What this rules out.** Exporting an unimplemented name, a success stub
or a registration that changes nothing later queries see (instruction 3),
promoting a row without native evidence, and moving `ProcessPrng` as a
side effect.
