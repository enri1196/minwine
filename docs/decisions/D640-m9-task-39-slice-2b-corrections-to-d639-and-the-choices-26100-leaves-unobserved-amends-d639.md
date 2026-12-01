# D640. M9 Task 39 slice 2b: corrections to D639, and the choices 26100 leaves unobserved (amends D639)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Slice 2b's code (0c9f9e9) follows r2 where D639 misread it,
and makes some choices that neither r1 nor r2 observes. This entry records
the corrections, the choices, the reconciliation of Task 35's two
`partial` rows (D630 item 2), and why prefixes seeded at level 10 by
2bec83d keep a registration the seed no longer has.

**1. `BCryptConfigureContextFunction` with NULL on an absent function**
(corrects D639 item 3). It answers `STATUS_NOT_FOUND`, not success
[`r2-configure-fn-null … null-absent-fn=0xc0000225`]. On a function
whose key exists, NULL deletes the key, as D639 says.

**2. The 0xC000003E resolution** (corrects D639 item 3's wording). r2's
step-by-step build (`r2-resolve-steps`) does not produce it. r2's `fn`
family still answers it, as r1's did [`fn-resolve sha256=0xc000003e` in
both runs]. It is reproducible on 26100 but unexplained. minwine does not
model it, and it stays a recorded difference. The `m9_bcrypt_config` case
masks that one line and names the status only in words, because
`m9-check` refuses absolute values in stdout.

**3. A named provider that does not serve the algorithm.**
`BCryptOpenAlgorithmProvider` with the name of a registered provider whose
`UM` registration does not list the algorithm answers `STATUS_NOT_FOUND`.
It loads nothing (`cng::config::open::serves`). This follows Task 35's
matrix observation that a provider naming no such algorithm answers
`STATUS_NOT_FOUND` (Task 35 probe run r7, `pcp=0xc0000225`).
Unobserved on 26100: whether a registered third-party provider that lists
some *other* function of the interface is loaded before that answer.

**4. Choices 26100 leaves unobserved.**
- **Interface 8 (KEM).** It has no table in `bcrypt_provider.h`, so a
  provider registered only for it answers `STATUS_ENTRYPOINT_NOT_FOUND`
  from the open: there is no export to look up.
- **Property references.** A resolution's `CRYPT_PROPERTY_REF`s come from
  the function's key in the resolving context, then from `Default`'s
  when the context has none.
- **The notification watcher.** It waits 50 ms with no further change
  before signalling. It skips changes this process made itself, which
  already set its events directly (D639 item 4). This fixed a race in
  which one change signalled an event twice. 26100 signals each change
  once [r1 `notify-create-context e1-again=timeout`].
- **Handle reuse.** `BCryptUnregisterConfigChangeNotify` closes the handle
  it is given (r1). If the program's next object reuses that handle value
  before the watcher sees the removal, that object may be signalled once.
  The window is the watcher's next wakeup. 26100's behaviour here is not
  observable.

**5. Prefixes seeded at level 10 by 2bec83d.** Seeds never remove what a
prefix holds (`crates/registry/src/seed.rs`), so a prefix created between
2bec83d and 0c9f9e9 keeps the Azure Integrated HSM registration that D639
item 2 took out of the seed. No superseding seed rule is added:
- Such prefixes existed only on development machines, for a few hours.
  No release or user prefix carries the level-10 seed.
- A rule deleting that key could also delete a registration a program
  made under the same name.
- D607 governs what minwine reports in prefixes it creates, which the
  regenerated seed now satisfies. A development prefix is recreated to
  drop it.

**6. Task 35's two `partial` rows** (D630 item 2).
- `BCryptGetProperty` stays `partial`. Its one remaining gap is
  `ParameterSetNameList` on a Composite-ML-DSA algorithm handle. 26100
  answers a 216-byte list [r1/r2 `props-alg-Composite-ML-DSA
  ParameterSetNameList=len:216`]; minwine answers `STATUS_NOT_SUPPORTED`.
  It is a Task 38 extension left for a later code slice. The composite
  keys' answers are as 26100 gives them (D635 item 11).
- `BCryptSetProperty` stays `partial` for the NUMS curves and undefined
  explicit parameters, which the user left out (D626 item 4).
- `BCryptOpenAlgorithmProvider` becomes `partial` while the router hook
  answers `STATUS_NOT_IMPLEMENTED` for an image that has its table
  (D639 item 5, D636). Its owner stays Task 35.
