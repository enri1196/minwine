# D635. M9 Task 39: config probe run r1 applied: the registry layout, statuses, query blocks, resolution, notification, and the six Get*Interface exports 26100 lacks (amends D630, D631, D632, D633, D634)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D638, D639
- **Superseded by:** —

**Decision.** Native run r1 of `m9_bcrypt_config_probe` settles the "to
check" points of D630 to D634 as listed below, and minwine's configuration
code follows it. The lines cited in brackets are r1's
(`docs/m9-evidence/task39-bcrypt-config-r1-windows/m9_bcrypt_config_probe/`,
GitHub run 46716818558, windows-2025, 10.0.26100, built from 8fb8705;
1949 lines, exit 0, `done`, empty stderr). The host tests read that file
with `include_str!`, so the byte-level answers below are checked against it,
not retyped. The runner's process is elevated (high integrity,
Administrators enabled, elevation type 1) [`token-process`].

**1. Exports, and the six that 26100 does not have.** 26100's `bcrypt.dll`
exports 60 of the ledger's 66 names, none of them forwarders or sharing an
address [`exports-count present=60`, `exports-entry`]. It does not export
`GetCipherInterface`, `GetHashInterface`,
`GetAsymmetricEncryptionInterface`, `GetSecretAgreementInterface`,
`GetSignatureInterface`, `GetRngInterface` or `GetKeyDerivationInterface`
[`missing Get*Interface`, `iface-present hash=no … kdf=no`]. The export
universe has the six because it is mingw-w64's import list
(`api/reference/exports-x64.tsv`), which still carries Vista's provider-side
names. That is why `ifcall` printed `skipped`: its gate needs
`GetHashInterface` and `GetRngInterface`. In 26100 these functions are
provider-side exports of the provider images (`bcryptprimitives.dll` is
the image the primitive provider's registration names, item 7), which
`bcrypt.dll`'s router calls (D636). minwine therefore does not add the six
to `bcrypt.dll`'s exports: exporting them would make `GetProcAddress`
succeed where 26100 fails. Their ledger rows are not tested or partial
rows Task 39 can close by implementing them. The scope change this needs
(the rows' target from M9 to `wontfix`, with an `api/scope.txt` rule
before D195's `plan bcrypt.dll * M9`) is **proposed, open for the user**.
Until the user answers, the rows stay `missing`. D633's table layouts stay
in force as the *router's* contract with third-party provider images
(D636), not as `bcrypt.dll` exports.

**2. Where the configuration lives** (D631's "to check (probe,
registry)"). Below `HKLM\SYSTEM\CurrentControlSet\Control\Cryptography`
[`registry-cfg-*`, `registry-prov-*`]:
- `Configuration\{Local,Domain}\<context>` holds `Flags` (REG_DWORD).
  `Domain\Default` exists with `Flags` 0. `Local` holds `Default` and `SSL`.
- `<context>\<interface>` is the identifier as eight hex digits
  (`00000002`, `00010002`). It holds `Functions` (REG_MULTI_SZ, the
  ordered list) and, in the seeded `Default` and `SSL`, an unnamed REG_SZ
  naming the interface (`CRYPT_HASH_INTERFACE`). A context made through the
  API gets no unnamed value [`registry-fn-*`].
- `<interface>\<function>` holds `Flags` (REG_DWORD) and `Providers`
  (REG_MULTI_SZ). Its `Properties` subkey holds one REG_BINARY per
  property, under the property's name.
- `Providers\<name>` holds `Aliases` (REG_MULTI_SZ, when there are any) and
  `UM` and/or `KM`. Each of these holds `Image` (REG_SZ) and
  `<interface>\{Flags, Functions}`, plus an unnamed interface name in the
  seeded ones. Some providers have a `Properties` subkey (`UXImage`).
  Nothing outside the prefix is involved. The seed (D631 item 2) is these
  two trees as r1 prints them, without the security descriptors: minwine's
  registry has no ACLs (D305). It has no `S-1-5-21` value either.
- **The cleanup digest.** `cleanup-digest cfg-restored=no` has one cause.
  `BCryptConfigureContext(CRYPT_LOCAL, NULL, &{CRYPT_EXCLUSIVE})` succeeds
  and configures `Default` [`ctx-configure-errors null-name=0x0`], and the
  probe did not undo it. `Local\Default\Flags` is 1 after the run and 0
  before [`registry-cleanup-cfg-value Local/Default`]. The probe's
  digests were right; its restore was incomplete. The fix (the probe saves
  `Default`'s flags and puts them back, and the sweep restores them) is in
  the probe for r2. The runner itself is discarded.

**3. Contexts** [`ctx-*`, `enum-*`]. Only `Flags` 0 or `CRYPT_EXCLUSIVE` is
accepted by create and configure. `CRYPT_OVERRIDE`, other bits and table
0 or 3 give `STATUS_INVALID_PARAMETER`, and `dwReserved` is ignored.
Creating a context:
- an existing name, in any case, or `Default`: `STATUS_OBJECT_NAME_COLLISION`;
- `CRYPT_DOMAIN`: succeeds;
- NULL, empty, or 305 characters: `STATUS_INVALID_PARAMETER`;
- a name with a backslash: succeeds.
A NULL or empty context name means `Default` for configure and query
(configure with NULL succeeds; query answers `Default`'s). Context names
are case-insensitive. Unknown contexts give `STATUS_NOT_FOUND`. Delete
removes the whole subtree, functions included. Delete with a NULL name
gives `STATUS_INVALID_PARAMETER`. `BCryptEnumContexts` with table 2
answers `Default`; tables 0, 3 and others give `STATUS_INVALID_PARAMETER`.
The process that creates a context lists it after the seeded ones
[`ctx-listed …Default,SSL,MinwineProbe39`]; another process lists the
registry's sorted order [`child-view contexts=…Default,MinwineProbe39,SSL`].
minwine always answers the registry's order, which is a recorded
difference for the creating process.

**4. Functions, configuration and properties** [`fn-*`].
- **Placing a function.** Position *n* inserts at index *n*; a position
  past the end appends. Adding a name already in the list, compared
  case-insensitively, removes it and inserts the new spelling.
- **Accepted interfaces.** Any name is accepted under interfaces 1 to 8
  and 0x10001 to 0x10004. Interface 0 or 9, or a NULL or empty name, gives
  `STATUS_INVALID_PARAMETER`.
- **Enumerating.** An interface with no functions gives `STATUS_NOT_FOUND`.
- **`BCryptConfigureContextFunction`.** Accepts flags 0 or `CRYPT_EXCLUSIVE`
  only. With a NULL configuration it succeeds; what that writes is to
  check in r2. On a function that is not in the list, or under another
  interface, it succeeds and creates `<interface>\<function>\Flags`
  without adding the name to `Functions`.
- **Function configuration query.** The query answers any function key
  that exists.
- **`BCryptSetContextFunctionProperty`.** Stores REG_BINARY `cbValue`
  bytes. Length 0 with a buffer gives `STATUS_INTERNAL_ERROR`
  (0xC00000E5). A NULL value with any length deletes the property:
  `STATUS_NOT_FOUND` when it is absent, success when it is present. It
  succeeds on a function that is not in the list. Property names are
  case-insensitive.
- **`BCryptAddContextFunctionProvider`.** Needs a registered provider, else
  `STATUS_NOT_FOUND`. It does not duplicate a provider already in the
  list, and it succeeds on a function that is not in the list.
- **`BCryptRemoveContextFunctionProvider` / `BCryptRemoveContextFunction`.**
  An absent provider gives `STATUS_NOT_FOUND`. `BCryptRemoveContextFunction`
  takes the name out of `Functions` and leaves the function key and its
  values in place [`registry-fn-removed-*`].

**5. Query blocks and two-pass sizing** (D632 items 1 to 3) [`*-size`,
`*-alloc`, `*-own`, `*-short`, `*-large`, `*-pcb-null`].
- **Sizing.**
  - Every size query (`ppBuffer` NULL) returns `STATUS_SUCCESS` with the
    size, not the `STATUS_BUFFER_TOO_SMALL` Learn documents.
  - `pcbBuffer` NULL gives `STATUS_INVALID_PARAMETER`.
  - With the provider allocating, the size on entry is ignored.
  - A caller's buffer too short gives `STATUS_BUFFER_TOO_SMALL` with the
    full size. Before failing it writes the block's first 8 bytes for
    lists, references and registrations, and nothing for the two
    configurations.
- **Layout.** One block:
  - an 8-byte header (count, then a 32-bit word);
  - the pointer array at offset 16;
  - for references and registrations, the structures;
  - then the strings, packed at 2-byte alignment with no tail padding.
  The size is exact.
- **The header's second word.** In lists, and the `dwReserved` of the
  configurations, it is a constant per kind:

  | Kind | Constant |
  |---|---|
  | contexts | 0x00010002 |
  | functions | 0x00010202 |
  | function providers | 0x00010302 |
  | context configuration | 0x00010004 |
  | function configuration | 0x00010204 |
  | registered providers | 0x00000003 |
  | registration | 0x00000002 |
  | references | 0x00020000 |

  minwine writes these constants. Other padding words carry bytes 26100
  does not set reproducibly (`registered-ms-hash-own same-layout=no`,
  `provider-resolve-ctx … 02000000ffffffff`); minwine writes zeros there
  and records the difference.
- **Allocation.** Allocated blocks are process-heap blocks of
  `max(size, 384)` bytes [`heap=384`, `heap=434`], freed by
  `BCryptFreeBuffer` (Task 35's export, unchanged).
- **Failures.** A query that fails while allocating sets `*pcbBuffer` to
  384 [`p=MinwineEmpty:0xc0000225:384`, `query-after=0xc0000225:384`].
  Whether every query kind does this is to check in r2.
- **Property size query.** It answered 8 for a 4-byte property
  [`fn-prop-size cb=8`], to check in r2 with other lengths.

**6. Registrations** [`provider-*`, `registered-*`].
- **`BCryptRegisterProvider`.**
  - Writes `Aliases`, `UM\Image` and `UM\<interface>\{Flags, Functions}`
    [`registry-provider-registered-*`].
  - An existing name gives `STATUS_OBJECT_NAME_COLLISION`.
  - `CRYPT_OVERWRITE` replaces the registration.
  - Flags other than 0 or 1, NULL arguments, an empty name, or neither
    image give `STATUS_INVALID_PARAMETER`.
- **Queries.**
  - `BCryptQueryProviderRegistration` finds a provider by an alias, and
    names are case-insensitive.
  - An interface the provider lacks answers the header with `pUM` NULL.
  - Mode: `CRYPT_UM` gives the user-mode image, `CRYPT_KM` the
    kernel-mode one (`STATUS_NOT_FOUND` when there is none), and
    `CRYPT_MM` and `CRYPT_ANY` both. Mode 0 or 5 gives
    `STATUS_INVALID_PARAMETER`. Interface 0 succeeds; interface 9 gives
    `STATUS_INVALID_PARAMETER`.
- **`BCryptUnregisterProvider`.** Removes the provider from every
  context's provider lists [`provider-unregister ctx-providers-after`]. An
  alias, an unknown name or a second call gives `STATUS_NOT_FOUND`.
- **`BCryptEnumRegisteredProviders`.** Lists the providers the way
  contexts are listed (item 3).

**7. Resolution and precedence** (D631 items 3 and 4) [`resolve-*`,
`fn-resolve`, `provider-resolve`, `precedence-*`, `child-open`].
- **Arguments.**
  - The mode must be 1, 2 or 3 (`CRYPT_ANY` and others give
    `STATUS_INVALID_PARAMETER`).
  - The flags must be within 3.
  - A NULL, empty or any-case `Default` context means `Default`; an
    unknown context gives `STATUS_NOT_FOUND`.
  - Interface 0 is inferred from the function. Interface 0 with no
    function, or interface 9, gives `STATUS_INVALID_PARAMETER`.
  - An empty function means none.
  - A provider filter is case-insensitive.
- **Answer.** `pUM` names the image and its flags; `pKM` is filled for
  `CRYPT_KM` and `CRYPT_MM`. The primitive provider's images are
  `bcryptprimitives.dll` and `cng.sys`, data only (D631 item 4). A
  function's providers are its context list first, then the registered
  providers that name the function. A registration resolves without any
  context entry [`provider-resolve registered-only`].
- **Fallback to `Default`.** A function or interface missing from a
  context resolves through `Default`. `CRYPT_ALL_FUNCTIONS` lists the
  context's functions and then `Default`'s.
- **Open and enumeration follow it.** `BCryptEnumProviders` follows the
  resolution order [`precedence-add enum=…Minwine…:Microsoft…`].
  `BCryptOpenAlgorithmProvider` with no provider name succeeds when the
  first provider's image is absent [`open-null=0x0`]. Naming that provider
  gives `STATUS_DLL_NOT_FOUND` [`open-prov=0xc0000135`], in this process
  and in a fresh one. So Task 35's `BCryptEnumProviders` and
  `BCryptOpenAlgorithmProvider` are extended (D630 item 3). Whether
  opening falls through every provider that fails, or only an absent
  image, is to check in r2 (D636 item 4).
- **Unexplained.** One resolution returned 0xC000003E
  (`STATUS_DATA_ERROR`): a function in a non-`Default` context that has
  the exclusive flag and a property [`fn-resolve sha256=0xc000003e`]. To
  check in r2.

**8. Notification** (D632 item 4) [`notify-*`].
- **The event.** Unnamed, `SynchronizationEvent` (auto-reset, contrary to
  Learn), `EVENT_ALL_ACCESS`, not inheritable; each registration makes
  its own.
- **What signals it.** Every change made through the API, in this
  process or another. Direct registry writes and unrelated writes do not.
- **Unregistering.** `BCryptUnregisterConfigChangeNotify` closes the
  handle it is given, even an event of the caller's own, and returns the
  close's status (`STATUS_INVALID_HANDLE` the second time). NULL gives
  `STATUS_INVALID_PARAMETER`.
- **minwine.** 26100's channel is not a registry watch, and nothing a
  program can see names it. minwine's: each process that registers
  starts one watcher thread in `bcrypt.dll`. It arms `NtNotifyChangeKey`
  (subtree) on `Configuration` and `Providers` and sets every registered
  event when either completes. A direct registry write therefore signals
  too, which is a recorded difference. The alternative, a minwine-private
  key or named object, would be visible to programs.

**9. Callers without administrator rights** (D632 item 5)
[`priv-restricted-*`, `child-token-*`]. Every read, notification and
`BCryptOpenAlgorithmProvider` succeeds. Every write gives
`STATUS_ACCESS_DENIED`, whether impersonating or in a process with that
token. The configuration keys grant Users read and Administrators and
SYSTEM full control. minwine's answer is the user's decision in D637.

**10. `BCryptSetAuditingInterface`** (D633 item 5) [`audit-*`]. It answers
`STATUS_PRIVILEGE_NOT_HELD` (0xC0000061) for NULL and for a table, and it
never calls into the table. That is the elevated administrator's answer,
whom minwine's processes are (D637), so minwine returns that status. The
row is `partial`: a caller holding the privilege is unobserved. The
privilege is not named by any source, and the administrator does not hold
it.

**11. Concurrency and composite properties.** 600 adds and removes racing
600 enumerations: every call succeeds, and every list is whole
[`concurrent-result`]. For the composite keys' properties [`props-*`],
26100 answers what D626 item 1 implemented, and `BCryptGetProperty`'s note
is corrected accordingly. This holds on the algorithm handles
(`KEMSharedSecretLength` 32 on Composite-ML-KEM, `PrimitiveType` 5 and 8),
on pending keys (`STATUS_INVALID_HANDLE` for everything but
`AlgorithmName`, `PrimitiveType` and the KEM secret length) and on
finalized keys. `BCryptSetProperty` on a finalized key answers
`STATUS_INVALID_HANDLE` for Composite-ML-DSA and `STATUS_NOT_SUPPORTED`
for Composite-ML-KEM's other names.

**12. For r2.** The probe gains, before any code depends on them:
- `Default`'s restore;
- property size queries of 1, 4, 9, 10 and 16 bytes;
- every query kind's failure `*pcbBuffer`;
- the 0xC000003E resolution taken apart (exclusive, property, case of the
  listed name);
- `BCryptConfigureContextFunction` with NULL;
- opening when the first provider's image exists but is not a provider,
  and when it is given as a full path (D636 item 4).

**What this rules out.** Exporting the six `Get*Interface` names from
`bcrypt.dll`, Learn's `STATUS_BUFFER_TOO_SMALL` for size queries, a
manual-reset notification event, and an unregistration that leaves the
handle open.
