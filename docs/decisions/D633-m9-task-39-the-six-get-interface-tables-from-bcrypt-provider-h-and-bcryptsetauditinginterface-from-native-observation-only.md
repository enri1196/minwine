# D633. M9 Task 39: the six Get*Interface tables from bcrypt_provider.h, and BCryptSetAuditingInterface from native observation only

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D635, D639
- **Superseded by:** —

**Decision.** `bcrypt.dll`'s six `Get*Interface` exports return function
tables with the layouts, versions and entry signatures of the
Cryptographic Provider Development Kit's `bcrypt_provider.h`, each entry
a function of minwine's own `bcrypt.dll`; the versions, the answers for
unsupported providers and algorithms, and how a table's handles relate to
the `BCrypt*` exports' are taken from 26100. `BCryptSetAuditingInterface`
has no published prototype, so its behaviour is taken from 26100 alone.
No offset, version or behaviour is invented, and none is taken from Wine.
Recorded in slice 1, before any code.

**Context.**
- `bcrypt_provider.h` as microsoft/win32metadata republishes it
  (`generation/WinSDK/RecompiledIdlHeaders/um/cpdk/bcrypt_provider.h`, main
  at a40ed31, SHA-256 `f293f1ed…`, identical to its `AdditionalHeaders`
  copy; `target/m9/task-39/docs/`). Microsoft's own download of the kit
  (`cpdksetup.exe`, download id 30688, 1281504 bytes) was not fetched: it
  is an installer, and the header is the same text.
- Prototypes: `GetCipherInterface`, `GetHashInterface`,
  `GetAsymmetricEncryptionInterface`, `GetSecretAgreementInterface`,
  `GetSignatureInterface` take `(LPCWSTR pszProviderName, LPCWSTR
  pszAlgId, <TABLE> **ppFunctionTable, ULONG dwFlags)`; `GetRngInterface`
  `(LPCWSTR pszProviderName, BCRYPT_RNG_FUNCTION_TABLE **, ULONG)`.
- Each table starts with `BCRYPT_INTERFACE_VERSION` (two USHORTs; on x64
  four bytes of padding follow, so entry *i* is at 8 + 8*i), then:
  cipher 11 entries (OpenAlgorithmProvider, GetProperty, SetProperty,
  CloseAlgorithmProvider, GenerateKey, Encrypt, Decrypt, ImportKey,
  ExportKey, DuplicateKey, DestroyKey); hash 9 in version 1 and 11 in
  version 2 (CreateHash, HashData, FinishHash, DuplicateHash, DestroyHash,
  then CreateMultiHash, ProcessMultiOperations); asymmetric encryption 13;
  secret agreement 12; signature 11; RNG 5 (GenRandom); key derivation 10
  (`GetKeyDerivationInterface`, not in the export universe, D630 item 1).
  `bcrypt.h` defines version 1.0 for each and `BCRYPT_HASH_INTERFACE_VERSION_2`
  (2.0), and `BCRYPT_IS_INTERFACE_VERSION_COMPATIBLE(loader, provider)` as
  the loader's major not above the provider's.
- Every entry type matches the export of the same name, except
  `BCryptOpenAlgorithmProviderFn`, which has no implementation-name
  argument: `(BCRYPT_ALG_HANDLE *, LPCWSTR pszAlgId, ULONG dwFlags)`.

**1. Layout and version.** Each table is a static, read-only block of
`bcrypt.dll` in the header's layout. The version each 26100 table reports
(hash 1.0 or 2.0 and the others), and the words after the documented
entries, are **to check (probe, iface)**; minwine reports the same version
and fills exactly the entries that version defines.

**2. Which tables exist.** The provider and algorithm names each export
accepts (the primitive provider, NULL, empty, another case, an unknown
provider, an algorithm of the wrong class, an unknown algorithm), its
flags, a NULL output, whether two calls return the same table, and
whether one table serves every algorithm of a class are **to check (probe,
iface)**. Unsupported versions in the sense of the header (a loader asking
a provider) do not arise through these exports, which take no version.

**3. What the entries point at.** On 26100 the probe names, for each
entry, the module it falls in and whether it equals a `bcrypt.dll` export
(**to check (probe, iface)**). minwine's entries point into its own
`bcrypt.dll`: to the export of the same name where the probe shows
Windows' table handles are accepted by the exports and the exports'
handles by the table (`ifcall` family: a hash made through the table, a
table handle given to `BCryptCreateHash` and `BCryptGetProperty`, a
`BCryptOpenAlgorithmProvider` handle given to the table's GetProperty, the
RNG table with and without a handle), and to provider-level functions over
their own object kind where it shows they are distinct. The
OpenAlgorithmProvider entry is always its own function (its signature
differs). If 26100's entries fall in `bcryptprimitives.dll`, minwine's
falling in `bcrypt.dll` is a recorded difference: that DLL stays M11
(D630 item 4).

**4. Algorithms.** A table answers for the algorithms of its class in the
26100 matrix (D589); the probe asks hashes, MACs and XOFs, ciphers, RSA,
the KEMs, agreement and signature algorithms through each export.

**5. `BCryptSetAuditingInterface`.** No Microsoft header, page or sample
gives its prototype or meaning. The probe calls it with NULL (and three
zero arguments, harmless under the x64 convention), then with a table of
32 pointers to counting stubs, runs key generation, hashing, random
generation and algorithm opening, and reports each status and which stubs
were called, then NULL again (**to check (probe, audit)**). minwine
implements what that shows: the statuses, and calls into the table only if
26100 makes them, with the arguments the observation can establish; if
26100 calls into the table in ways a probe cannot establish, the export
stays `partial` with that limit named.

**What this rules out.** Table layouts, versions or entry counts not in
the header or not shown by 26100, Wine's tables or behaviour, entries
pointing outside `bcrypt.dll`, a `bcryptprimitives.dll` made for this
task, and a meaning given to `BCryptSetAuditingInterface`'s arguments
that 26100 does not show.
