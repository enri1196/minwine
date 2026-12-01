# D644. M9 Task 39 slice 3c: router probe run r2 applied: open-time properties, object-buffer headers, images kept loaded, mixed handles and the NULL table (amends D641, D642, D643)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D645
- **Superseded by:** —

**Decision.** Router probe run r2 reached the test provider. This entry
applies what it shows, before slice 3c's code.
- Run: `docs/m9-evidence/task39-bcrypt-router-r2-windows/m9_bcrypt_router_probe/`,
  GitHub run 46749366337, windows-2025, 10.0.26100, built from d89cf3a.
- Result: 350 lines, exit 0, `done`, empty stderr.
- Registry: Configuration and Providers restored. The System32 copy was
  not removed (`copy-removed=no`).

Line references are r2's (`<family>-<key>`).

**1. Loading** (settles D643).
- An unsigned image loads from System32 [`image-bare`, every `-tp
  DllMain attach`].
- Rule (a) holds: only the file name counts. The bare name, the full
  System32 path, and a path through a missing directory all reach the
  provider [`image-bare`, `image-system-full`, `image-nodir-full`: each
  `GetHashInterface … -> 0x0`]. r1's path next to the program answers
  0xC0000135 [`image-progdir-full`].

**2. Properties asked at open** (amends D641 item 2).
- After the table's `OpenAlgorithmProvider` succeeds, the router asks the
  new handle for one DWORD property. It uses a 4-byte buffer and flags 0.
  - A hash table is asked `HashBlockLength` [`hash-tp GetProperty
    h=#4 prop=HashBlockLength out=4`].
  - An asymmetric encryption table is asked `PaddingSchemes` [`asym-tp …
    prop=PaddingSchemes out=4`].
  - Cipher, secret agreement, signature, RNG and key derivation tables are
    asked nothing [`cipher-open`, `agree-open`, `sign-open`, `rng-open`,
    `kdf-open`: no GetProperty before the first call of the program].
- A refusal makes the router call `CloseAlgorithmProvider(h, 0)`. The
  open then fails with the refusal's status [`hash-open-exact
  st=0xc00000bb`, `-tp CloseAlgorithmProvider h=#4 flags=0x0`].
- What is asked after an answered `HashBlockLength` or `PaddingSchemes`
  is to check (probe, hash and asym) in r3, once the test provider
  answers them.

**3. The table checks** (settles D641 items 1 and 2).
- A version 0.0 table fails with `STATUS_NOT_SUPPORTED`, and its open is
  never called [`unnamed-named-v0 st=0xc00000bb`, no `OpenAlgorithmProvider`
  record].
- `Get*Interface`'s failure is returned unchanged [`unnamed-named-notable
  st=0xc000000e`], and so is the provider's open's [`unnamed-named-fail
  st=0xc00000a3`].
- A version 1.0 hash table is accepted [`unnamed-named-v1 … v=1.0`].
- **A NULL table with success faults.** The named open raises
  `STATUS_ACCESS_VIOLATION` [`nulltable-named-open st=exc:0xc0000005`].
  minwine now reads the table's version word without checking for NULL,
  so it faults the same way. This replaces D641 item 2's
  `STATUS_NOT_SUPPORTED` for that case.
- The provider gets the registered provider name and the algorithm as the
  caller spelled it [`hash-tp GetHashInterface prov=Minwine Router
  Provider alg=minwinetoyhash` for both the lower-cased provider and the
  lower-cased algorithm]. It gets the caller's open flags unchanged [`flags=0x8`,
  `0x20`, `0x40`]. `Get*Interface` is called at every open.

**4. Images stay loaded** (amends D641 item 6).
- Once a provider image is loaded through the table export, 26100 keeps
  it loaded for the rest of the process:
  - after every handle is closed [`cipher-close … loaded=yes`];
  - after an open that failed past the load [`image-unregister-bare
    loaded=yes`];
  - after the registration is gone [`final loaded=yes`].
- minwine keeps the one loader reference of any module whose table export
  was found, whatever the open's outcome, and never unloads it.
  `Modules` becomes the set of kept modules, and an open of a kept module
  drops its extra loader reference.
- An image without the export is still unloaded at once. D639 item 5's
  rule is unchanged there, and r2 does not observe it.

**5. Object buffers** (amends D641 items 3 and 5).

*What r2 shows:*
- **A caller's buffer.** The router keeps the first 32 bytes of a
  caller's object buffer, and the provider gets the rest. A 126-byte
  buffer at `base+0` reaches `GenerateKey` as `base+32/94` [`cipher-tp
  GenerateKey … obj=base+32/94`]. At `base+2048` it reaches
  `DuplicateKey` as `base+2080/94` [`cipher-tp DuplicateKey`].
- **A NULL buffer.** The router first asks the algorithm handle's
  `ObjectLength`, with out=4 [`cipher-tp GetProperty h=#16
  prop=ObjectLength out=4`]. It then gives the provider a block of its own
  at offset 32, with the provider's length plus 30 [`GenerateKey …
  obj=ext/94`, `ImportKey … obj=ext/94`, `kdf-tp GenerateKey … obj=ext/94`].
- **`ObjectLength` as the caller sees it.** On a routed algorithm handle
  or secret, `BCryptGetProperty`'s `ObjectLength` is the provider's answer
  plus 62: the provider says 64 and the caller reads 126
  [`cipher-prop-objlen value=126`, `agree-secret-prop-objlen value=126`].

*What minwine does:* exactly this, for every entry that takes an object
buffer: `CreateHash`, `CreateMultiHash`, `DuplicateHash`, `GenerateKey`,
`ImportKey` and `DuplicateKey`.
- `DuplicateHash` and `DuplicateKey` with a NULL buffer ask the object
  they copy.
- The router's block is freed when the wrapper goes.
- The wrapper itself stays a process-heap block (D641 item 3). The
  caller's 32 bytes are reserved but not written.

*Still to check (probe, hash and cipher):*
- Whether 62 is a constant. r3's toy hash reports `ObjectLength` 100.
- What a buffer shorter than 32 bytes answers. minwine gives
  `STATUS_BUFFER_TOO_SMALL` without calling the provider.
- Whether the handle 26100 returns is the caller's buffer.
- The hash entries, which r2 never reached.

**6. Arguments naming another object** (amends D641 item 4).
- **Export and import keys.** For `ExportKey` and `ImportKey`, an export
  or import key that is not a wrapper of the same table answers
  `STATUS_INVALID_PARAMETER`, and the provider is not called
  [`mix-toy-export-aes st=0xc000000d`, `mix-toy-import-aes st=0xc000000d`,
  no record].
- **Secret agreement, routed private key.** With a routed private key, a
  public key that is not a wrapper of the same table goes to the provider
  as the caller gave it [`mix-tp SecretAgreement priv=#35 pub=foreign ->
  0xc0000008`].
- **Secret agreement, primitive private key.** A primitive private key
  with a routed public key answers `STATUS_INVALID_PARAMETER`
  [`mix-agree-ecdh-toy st=0xc000000d`].
- **Same provider, two handles.** A key from a second algorithm handle of
  the same provider is unwrapped [`mix-tp ExportKey k=#33 exp=#37`].
- **Recorded difference: AES export with a routed export key.** A
  primitive AES key exported with a routed export key answers
  `STATUS_INVALID_HANDLE` with `*pcbResult` 0, as minwine does
  [`mix-aes-export-toy st=0xc0000008 res=0`]. First, though, 26100 asks
  the routed key's `BlockLength`. minwine does not ask.

**7. The open with no provider name.**
- Every unnamed open went to `Minwine Router Provider`, even with
  `Default` listing `V0`, `NoTable` or `Fail` first, or only `Fail`
  [`unnamed-top-*`, `unnamed-fail-only-open`: only `prov=Minwine Router
  Provider` records].
- This fits a per-process choice made at the first unnamed open of the
  algorithm. It equally fits an order other than `Default`'s.
  `BCryptEnumProviders` lists the six in registration order [`setup-enum`].
- minwine keeps D641 item 7 until r3, which runs each step in a fresh
  process (item 9). To check (probe, unnamed).

**8. Dispatch observed as D641 designed.**
- The cipher, secret agreement, signature, RNG and key derivation entries
  receive the provider's own handles.
- Sizes and flags pass unchanged [`cipher-tp Encrypt … iv=4 out=null/0`,
  `rng-tp GenRandom … flags=0x1`].
- A signature key given to `BCryptEncrypt` answers `STATUS_NOT_SUPPORTED`
  without a record [`sign-encrypt st=0xc00000bb`].
- `BCryptEnumAlgorithms` lists a registered provider's algorithm
  [`setup-enum algorithms=0x0:19 toy=yes`]. minwine still lists Task
  35's 18. This is a recorded difference until a later slice.

**9. The probe and the test provider for r3** (amends D642 and D643
item 2).

*Families in child processes.*
- The parent copies the DLL to System32 and registers the providers.
- It then runs each provider family as a child, `--child <family>`, and
  waits for it. The child's lines come back through a pipe, as
  `m9_bcrypt_config_probe`'s child does.
- After the last child the parent deletes the copy, which is no longer
  loaded anywhere.
- Each family thus meets a fresh router and its own image load.

*Unnamed steps.* The unnamed steps run in separate children, one
`Default` configuration each. A further child opens twice with
`Default` changed between the opens, to see a per-process choice.

*Provider changes.*
- The test provider answers `HashBlockLength` (16) and `PaddingSchemes`
  (1).
- A new variant `Minwine Router Provider NoProps` refuses them, to keep
  the failure path in view.
- Its hash `ObjectLength` becomes 100.

*New probe cases.* A 16-byte object buffer, and whether a returned handle
equals the caller's buffer.

**What this rules out.**
- Unloading a provider image while the process lives.
- Handing a provider the caller's first 32 bytes.
- Hiding the open-time property refusal.
- Answering a NULL table without touching it.
