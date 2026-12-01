# D641. M9 Task 39 slice 3: the router: table versions, wrapped objects, dispatch, handle unwrapping, buffer ownership, module lifetime, open fall-through and threads (amends D636)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D643, D644, D645
- **Superseded by:** —

**Decision.** D636 chose the router: a registered provider's image is
loaded through minwine's ntdll loader and driven through its
`Get*Interface` tables. It left eight points open. This entry closes them
before slice 3's code. Where Windows documents nothing, the point is
marked "to check (probe, <family>)"; the families are those of
`m9_bcrypt_router_probe` (D642), and its native run settles them in the
slice after.

**Context.**
- The tables, their entries and their prototypes are `bcrypt_provider.h`'s
  (D633; `target/m9/task-39/docs/cpdk-bcrypt_provider-*.h`, SHA-256
  `f293f1ed…`). `bcrypt.h` defines `BCRYPT_INTERFACE_VERSION` as two
  USHORTs (major, minor), version 1.0 of every interface,
  `BCRYPT_HASH_INTERFACE_VERSION_2` (2.0), and
  `BCRYPT_IS_INTERFACE_VERSION_COMPATIBLE(loader, provider)` as
  `loader.MajorVersion <= provider.MajorVersion`.
- The hash table's last two entries (`CreateMultiHash`,
  `ProcessMultiOperations`) are "only in version 2 & higher" (the
  header's comment). The key derivation table is the header's too, with
  `BCRYPT_KEY_DERIVATION_INTERFACE_VERSION_1` (1.0).
- No table names a `BCryptFreeBufferFn`, although the header declares the
  type.
- Slice 2b's hook: `cng::config::open::open_registered` loads the image,
  finds the export and answers `STATUS_NOT_IMPLEMENTED` (D639 item 5,
  D640 item 6).

**1. Table versions.** A table passes when its major version is 1 or
more: the compatibility macro with the loader at 1.0, for every interface.
- The hash table's `CreateMultiHash` and `ProcessMultiOperations` are
  called only when its major is 2 or more. A version-1 hash table has nine
  entries, and nothing after them is read.
- The minor version is not looked at.
- A major of 0 fails the open with `STATUS_NOT_SUPPORTED` (to check
  (probe, unnamed)).
- Key derivation (interface 7) is routed through the header's key
  derivation table, version 1.0.

This corrects D636 item 1's "the loader's version ... 2.0 for hash". With
the macro, a loader at 2.0 would refuse every version-1 hash provider. A
provider written before Windows 8.1 has only the first nine entries.

**2. The open.** The export is called as `(registered provider name,
algorithm as the caller spelled it, &table, 0)`; `GetRngInterface` takes
no algorithm.
- The registered name is the provider's key in `Providers`, as an alias
  or another case resolves to it.
- A non-success status from the export is returned unchanged.
- Success with a NULL table, an incompatible version (item 1) or a NULL
  `OpenAlgorithmProvider` entry gives `STATUS_NOT_SUPPORTED`.
- Then the table's `OpenAlgorithmProvider(&handle, algorithm, dwFlags)`
  is called with the caller's flags unchanged, and its status is returned
  unchanged.
- The export is called at every open. Nothing is cached across opens.

To check (probe, hash and unnamed): which spellings reach the provider,
whether 26100 filters the flags, whether it caches tables, and the
statuses of a NULL table or an incompatible version.

**3. Wrapped objects and dispatch.**

**The wrapper.** A routed object is a 48-byte process-heap block. Its
first word is minwine's tag `cRTE` (`cng::tag::ROUTED`), written last.
Then come:
- its kind: algorithm, hash, key or secret;
- the interface and the table's version;
- the table;
- the provider's handle;
- the module (item 6);
- for a hash, the provider's algorithm handle it was made from.

**Which calls make one.** An algorithm handle comes from a routed open. A
hash comes from `CreateHash`, `CreateMultiHash` or `DuplicateHash`. A key
comes from `GenerateKey`, `ImportKey`, `DuplicateKey`, `GenerateKeyPair`
or `ImportKeyPair`. A secret comes from `SecretAgreement`. The provider
writes its new handle to a local. bcrypt.dll writes the wrapper to the
caller's pointer only after the provider succeeds. If the wrapper cannot
be allocated, the provider's object is destroyed again and the call
answers `STATUS_NO_MEMORY`.

**Dispatch.** An export whose object argument is a pointer with that tag
goes to the object's table before any check that reads its handle. The
checks an export makes before touching its handle stay first, so
non-routed calls answer exactly as before:
- `BCryptSignHash`'s and `BCryptExportKey`'s NULL `pcbResult`;
- `BCryptGenRandom`'s flags;
- `BCryptDeriveKeyPBKDF2`'s arguments.

Each export maps to one entry:

| Export | Entry and tables |
|---|---|
| `BCryptCloseAlgorithmProvider` | `CloseAlgorithmProvider(h, dwFlags)` |
| `BCryptGetProperty`, `BCryptSetProperty` | the object's table's `GetProperty` and `SetProperty`, any kind |
| `BCryptCreateHash`, `BCryptHashData`, `BCryptFinishHash`, `BCryptDuplicateHash`, `BCryptDestroyHash` | the hash table |
| `BCryptCreateMultiHash`, `BCryptProcessMultiOperations` | the hash table, major 2 or more |
| `BCryptGenerateSymmetricKey`, `BCryptImportKey`, `BCryptDuplicateKey` | the cipher and key derivation tables |
| `BCryptExportKey`, `BCryptDestroyKey` | every table that has the entry: cipher, asymmetric encryption, secret agreement, signature, key derivation |
| `BCryptEncrypt`, `BCryptDecrypt` | the cipher and asymmetric encryption tables |
| `BCryptGenerateKeyPair`, `BCryptFinalizeKeyPair`, `BCryptImportKeyPair` | the asymmetric encryption, secret agreement and signature tables |
| `BCryptSignHash`, `BCryptVerifySignature` | the asymmetric encryption and signature tables |
| `BCryptSecretAgreement`, `BCryptDeriveKey`, `BCryptDestroySecret` | the secret agreement table |
| `BCryptGenRandom` with a routed RNG handle | `GenRandom(h, buffer, length, dwFlags)`; a NULL handle stays the primitive provider's |
| `BCryptKeyDerivation` | the key derivation table |

**Errors.**
- An object of the wrong kind for the export is `STATUS_INVALID_HANDLE`,
  as the primitive provider answers for an object of another kind.
  Examples: a hash given to `BCryptEncrypt`, a key given to
  `BCryptCreateHash`.
- A table without the entry, below the version that defines it, or with a
  NULL entry answers `STATUS_NOT_SUPPORTED` (to check (probe, sign and
  hash)).

**Argument checks.** The router checks only what it uses itself: a NULL
out-pointer for a new handle is `STATUS_INVALID_PARAMETER`, and the
provider is not called (to check (probe, hash)). The provider checks every
other argument.

**Compositions.** Three exports have no entry of their own:
- `BCryptHash` on a routed algorithm handle runs `GetProperty`
  (`ObjectLength`), then `CreateHash` into a process-heap buffer of that
  length, then `HashData`, `FinishHash` and `DestroyHash`, and frees the
  buffer.
- `BCryptDeriveKeyPBKDF2` with a routed HMAC algorithm handle computes RFC
  8018's PBKDF2. Each PRF call is `CreateHash` keyed with the password
  (with no object buffer), then `HashData` and `FinishHash`. The block
  length is `GetProperty`'s `HashDigestLength` (`BCRYPT_HASH_LENGTH`).
- `BCryptDeriveKeyCapi` on a routed hash answers `STATUS_NOT_SUPPORTED`.
  Its expansion depends on which hash algorithm it is (D585 item 1), and a
  provider's handle does not say that.

All three are to check (probe, hash).

**Unchanged exports.**
- `BCryptEncapsulate` and `BCryptDecapsulate` have no table (D640 item 4).
  A routed key given to them is no KEM key: `STATUS_INVALID_HANDLE`, as
  today.
- `BCryptEnumAlgorithms` keeps Task 35's list. Whether 26100 adds a
  registered provider's algorithms is to check (probe, setup).

**4. Arguments naming another object.** These are `hExportKey`,
`hImportKey` and the public key of `BCryptSecretAgreement`.
- NULL passes as NULL.
- A wrapper of the same table passes its provider handle.
- A primitive provider's handle, or a wrapper of another table, is
  `STATUS_INVALID_HANDLE`, and the provider is not called (to check
  (probe, mix)).
- The opposite mix, a primitive object given a routed argument, keeps
  Tasks 37 and 38's answers: a wrapper is no primitive key, so the answer
  is `STATUS_INVALID_HANDLE`.

**5. `BCryptFreeBuffer` and object buffers.**
- A caller's `pbHashObject` or `pbKeyObject` and its length go to the
  provider unchanged, NULL and 0 included (D636 item 3). What the provider
  keeps in them, or allocates instead, is its own.
- No table entry returns a buffer for the caller to free, so
  `BCryptFreeBuffer` stays bcrypt.dll's process-heap free.
- A wrapper is never handed out as a buffer.
- A wrapper is freed when the provider's `Destroy*` or
  `CloseAlgorithmProvider` succeeds. When the provider fails, the status
  is returned and the wrapper stays valid. A failed close is not
  observable with the test provider, so it stays an inference.

**6. Module lifetime.** bcrypt.dll keeps a process table of provider
modules, each with a count of live wrappers.
- The open's `LdrLoadDll` reference becomes the table's when the module
  is new. A further open of a module already in the table drops its extra
  loader reference at once, so each module holds exactly one loader
  reference while any wrapper of it lives.
- Each wrapper counts once. When the last one is destroyed or closed,
  bcrypt.dll calls `LdrUnloadDll`. That holds even when the algorithm
  handle is closed before its hashes, which keep the image loaded.
- A failed open unloads what it loaded (D639 item 5).
- The table holds 64 modules. A 65th gives `STATUS_NO_MEMORY` and unloads
  the module again.

To check (probe, lifetime): when 26100 unloads the image (the test
provider's `DLL_PROCESS_DETACH`), and whether a hash outlives its closed
algorithm handle.

**7. An open with no provider name.** It tries the providers of
`Default`'s resolution in order. A provider fails if any step fails: the
load, the export, `Get*Interface`, the table check, or its own
`OpenAlgorithmProvider`. A failed provider is passed over and the next is
tried. The first success wins. If none succeeds, the first failure's
status is returned. This extends D639 item 5, which observed only load and
export failures, to the router's own statuses (to check (probe,
unnamed)).

**8. Threads.** bcrypt.dll adds no serialization of a provider's objects.
- Entries are called on the caller's thread.
- No lock is held across a provider call or a loader call.
- The module table takes a spin lock (compare-and-swap with
  `NtYieldExecution`, as the hash objects' busy word) only around its
  counts.
- A wrapper does not change once its tag is written.
- Destroying or closing clears the tag by compare-and-swap before the
  provider is called. A racing second destroy then answers
  `STATUS_INVALID_HANDLE`, and a failed provider call puts the tag back.
- Two threads using one hash or key at once reach the provider
  concurrently. The provider's own rules apply, as with Windows' router,
  which documents none of its own.

**What this rules out.**
- Refusing version-1 hash providers, or calling an entry beyond a
  provider's version.
- Caching provider objects or tables across opens.
- Copying or replacing a caller's object buffer.
- Handing a provider another provider's or the primitive provider's
  handle.
- Holding a lock across provider code.
- Routing the primitive provider.
