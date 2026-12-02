# D648. M9 Task 39 close-out: the router case's native run r2 applied, the 60-name universe, the 13 partial rows, and the inferences that remain (amends D647)

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Task 39 closes on this entry. It applies native run r2 of the
`m9_bcrypt_router` case and fixes bcrypt.dll's export universe, the rows
that stay `partial` with the limit of each, and every choice minwine makes
where 26100 shows nothing. None of these choices is presented as observed.
The release ci (`cargo xtask ci --release` on 5640457) passed every build,
lint and test step and stopped at `decisions --check` on the Task 40
session's then-unindexed D650 in the shared checkout; every step after it
passed on a clean checkout of 5640457 plus these records (the Task 39
record gives each command).

**1. The cases' native evidence.**
- **`m9_bcrypt_router`.** Native run r2 replayed router probe run r4 in
  full and printed `m9 bcrypt router: pass`, exit 0, with no FAIL line.
  - Run: GitHub run 46765447872, m9-inherit-windows, windows-2025,
    10.0.26100, built from 2b8faf8.
  - Filed in 5640457 as `docs/m9-evidence/task39-bcrypt-router-case-r2-windows/m9_bcrypt_router/`.
  - It is the case's `windows-evidence`, and `m9-check --profile
    native-windows` passes.
  - Run r1 (46758963262, built from 88951ff, filed in 272a13d) passed
    against r3's families before the case moved to r4 (D647 item 7).
- **`m9_bcrypt_config`.** Native run r2 passed (`m9 bcrypt config: pass`,
  exit 0).
  - Run: GitHub run 46738021928, built from 8774c5e, filed in 73d5ec9.
  - It is the case's `windows-evidence`, and `m9-check` passes.
  - Run r1 (46736824004, built from 0c9f9e9, filed in dede358) passed but
    was refused by `m9-check` for printing the masked status; 8774c5e fixed
    that (D640 item 2).
- **The probes behind them**, each filed unedited:

  | Probe run | GitHub run | Built from | Filed in |
  |---|---|---|---|
  | config r1 | 46716818558 | 8fb8705 | 7ec889a |
  | config r2 | 46728267302 | 2bec83d | 5d5ec76 |
  | router r1 | 46746990065 | 85187a0 | 01bf71c |
  | router r2 | 46749366337 | d89cf3a | 44f70d9 |
  | router r3 | 46753451967 | b762484 | 1cc8c60 |
  | router r4 | 46761946949 | 413b8dc | 9ef6e6c |

  Every run is windows-2025, build 26100.

**2. The universe: 60 names.**
- These are the names 26100's `bcrypt.dll` exports [config r1
  `exports-count present=60`]. minwine's `exports.def` exports exactly
  them.
- The six `Get*Interface` names make up D195's other six of 66. They are
  `wontfix-kept` by the user's decision of 2026-12-01 (D639 item 1): 26100
  does not export them. They remain the router's contract with provider
  images (D633, D636).
- Ledger, `docs/m9-api-scope.tsv`: 47 `tested`, 13 `partial`, and the six
  `Get*Interface` names with status `missing` and disposition
  `wontfix-kept`. No other `bcrypt.dll` row is `missing` or `stub`.

**3. The 13 `partial` rows and their limits.**

Seven rows carry over. The task text accepts Task 38's six partial rows
"with their limits recorded":
- `BCryptGenerateKeyPair`, `BCryptFinalizeKeyPair`, `BCryptImportKeyPair`,
  `BCryptSignHash`, `BCryptVerifySignature` and `BCryptSecretAgreement`:
  the NUMS curves and undefined explicit parameters, left out by the
  user's decision, and PSS over a non-hash length and even-modulus RSA
  encryption, kept as recorded differences (D626 item 4, D629 item 4).
- Task 35's `BCryptSetProperty`: the NUMS curves (D626 item 4, D640
  item 6).

Task 39's six rows are recorded differences or cases no run can observe:
- `BCryptEnumContexts`: list order. 26100 lists a context the process made
  after the seeded ones (D635 item 3), most likely by its key's last-write
  time (D647 item 6).
- `BCryptEnumRegisteredProviders`: list order. 26100 lists a new
  registration last (D638 item 4), most likely by the same key time
  (D647 item 6).
- `BCryptQueryProviderRegistration`: no run observes the block for
  interface 0 (D635 item 6).
- `BCryptRegisterConfigChangeNotify`: a program's direct registry write
  signals too, because 26100's own channel cannot be observed (D639
  item 4).
- `BCryptResolveProviders`: r1's and r2's 0xC000003E resolution is not
  reproduced; 26100 answers it but it stays unexplained (D639 item 3,
  D640 item 2).
- `BCryptSetAuditingInterface`: no run observes a caller that holds the
  privilege (D635 item 10, D637).

**4. Inferences that remain: minwine's choices, not 26100's observed
behaviour.**

*Configuration (D637 to D640):*
- Configuration writes answer as for an elevated administrator (D637, the
  user's choice).
- The writers' named mutant in `\BaseNamedObjects` (D639 item 6).
- The notification watcher waits 50 ms, skips this process's own writes,
  and may signal a reused handle once (D640 item 4).
- A KEM-only registration answers `STATUS_ENTRYPOINT_NOT_FOUND` (D640
  item 4).
- Property references come from the context's key, then from Default's
  (D640 item 4).
- Whether a provider that lists another function of the interface is
  loaded before `STATUS_NOT_FOUND` (D640 item 3).
- Level-10 development prefixes keep the Azure HSM registration (D640
  item 5).

*Router (D641 to D647):*
- A failed provider `Close` or `Destroy*` keeps the wrapper (D641 item 5).
- No serialization of a provider's objects (D641 item 8).
- The forwarder in a caller's buffer is written only when the buffer is
  8-aligned; how 26100 treats an unaligned buffer is unobserved (D645
  item 3).
- Keys and secrets count in the deferred close like hashes (D645 item 4).
- `BCryptHash` and `BCryptDeriveKeyCapi` use the router's own blocks
  (observed); an AES target or `BCRYPT_CAPI_AES_FLAG` is taken as the
  primitive provider's rule (D645 item 5).
- The PBKDF2 block is the provider's length plus 14, seen for one provider
  length (D647 item 2).
- Asymmetric signing and verifying with padding information or flags
  other than none are unobserved, because the test provider cannot form
  such signatures (D647 item 3).
- The registry gives each key its own write time, where 26100 gives one
  per registration. The order of registrations is the same (D647 item 6).
- `BCryptEnumProviders`' registration order follows key times, as do the
  resolution and the unnamed open; `BCryptEnumRegisteredProviders` and
  `BCryptEnumContexts` do not yet (item 3).
- The 64-module table and its `STATUS_NO_MEMORY` (D641 item 6).

**5. Completion items.**
- **All 66 exports are accounted for.** 60 implemented with tests and
  native evidence, 6 `wontfix-kept`. The 13 `partial` rows each name their
  limit (item 3), as the task text accepts for Task 38's six.
- **Configuration and interfaces have authoritative ABI and observable
  effects.**
  - The tables come only from `bcrypt_provider.h` (D633).
  - The configuration follows config probes r1 and r2. The router follows
    router probes r1 to r4.
  - Both cases passed natively (item 1).
- **No RNG-only closure, fabricated private ABI or false `tested`
  promotion.**
  - No table offset is invented, and the six names are not exported.
  - `BCryptSetAuditingInterface` follows observation alone.
  - Every `tested` row cites a case, or host tests against filed evidence.

**What this rules out.**
- Reading any item 4 choice as Windows' behaviour.
- Promoting a `partial` row of item 3 without the evidence its limit names.
