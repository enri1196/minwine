# D636. M9 Task 39: third-party providers are loaded and driven through their Get*Interface tables; the router design (amends D631)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D641, D642
- **Superseded by:** —

**Decision.** The user chose D631 item 5's option (b) on 2026-12-01 ("Load
and drive the DLL"). When a call resolves to a registered provider other
than "Microsoft Primitive Provider", `bcrypt.dll` loads that provider's
user-mode image through minwine's ntdll loader and drives it through its
`Get*Interface` tables, as Windows' router does. Every `bcrypt.dll` export
routes an object of that provider to the provider's table entry and wraps
the provider's handles. The router is in Task 39's scope. It comes as its
own slices after the configuration (slice 2), with its own evidence: a
test provider DLL built as a guest program, registered and used natively
against Windows' `bcrypt.dll` and under minwine. Recorded in slice 2,
before any router code.

**Context.**
- r1 (D635 item 7): `BCryptEnumProviders` and the resolution put a
  registered provider first when `Default` lists it first. Naming a
  provider whose image is absent gives `STATUS_DLL_NOT_FOUND`
  (0xC0000135) from `BCryptOpenAlgorithmProvider`, in a fresh process
  too. With no provider name, the open succeeds past it.
- In 26100 the six `Get*Interface` functions are exports of provider
  images, not of `bcrypt.dll` (D635 item 1). Their prototypes and tables
  are `bcrypt_provider.h`'s (D633).

**1. Which table.** By the algorithm's class: cipher `GetCipherInterface`,
hash `GetHashInterface`, asymmetric encryption
`GetAsymmetricEncryptionInterface`, secret agreement
`GetSecretAgreementInterface`, signature `GetSignatureInterface`, random
`GetRngInterface`, key derivation `GetKeyDerivationInterface`. The router
calls it as `(provider name, algorithm, &table, 0)`. The header defines no
table for interface 8 (KEM), so a provider registered only for it is
unsupported, with the status the test provider's native run shows. The
loader's version for each table is the newest `bcrypt.h` defines: 1.0,
and 2.0 for hash. A provider table passes when
`BCRYPT_IS_INTERFACE_VERSION_COMPATIBLE(loader, provider)` holds. Only
the entries that the provider's version defines are called; a hash table
of version 1 has no multi-hash entries. What 26100 answers to an older
version is to check (test provider, native).

**2. Loading.** The registration's `UM\Image` is loaded with ntdll's
`LdrLoadDll`. A bare name is searched in the guest's system directory;
whether 26100 takes a full path is to check in r2 (D635 item 12). The
loader's status is returned unchanged; an absent image gives
`STATUS_DLL_NOT_FOUND` as on 26100. A missing `Get*Interface` export, a
non-success from it, a NULL table or an incompatible version is mapped
to the status the native run shows. The image stays loaded while any of
its objects lives, and is cached per process by provider name.

**3. Wrapping.** An algorithm opened through a routed provider is a
`bcrypt.dll` algorithm object of a new kind. It holds the table, the
provider's handle and the interface. Hashes, keys and secrets made from it
are `bcrypt.dll` objects of the same kind, each wrapping the provider's
handle. A caller's object buffer goes to the provider unchanged, and the
wrapper is a separate process-heap block. Every export checks the kind
first and calls the matching table entry with the provider's handles; a
handle argument that is itself routed, such as an export key or the peer
of an agreement, is unwrapped. An export with no entry in that table
answers as 26100 does with the test provider. `BCryptGetProperty` and
`BCryptSetProperty` go to the table's GetProperty and SetProperty, and
`BCryptFreeBuffer` stays `bcrypt.dll`'s. The primitive provider is never
routed: it is `bcrypt.dll` itself (D631 item 4).

**4. Choosing a provider.** `BCryptOpenAlgorithmProvider` with a provider
name opens that provider or fails with its status. With no name it tries
the resolution order. r1 shows it passing an absent first image. Whether
it passes every failure or only some is to check in r2, with an image
that exists but has no tables, and with the test provider.

**5. Evidence.** The test provider `m9_bcrypt_testprov` is built by
`cargo xtask guest-progs` as a DLL. It exports `GetHashInterface` (and at
least one key interface) over a trivial deterministic algorithm of its
own, and logs every entry it is called through. A probe or case registers
it, puts it in a context and uses it. On the runner it is copied to the
system directory if r2 shows only bare names load. Run natively against
Windows' `bcrypt.dll` and under minwine, the same lines must match. The
native run's registration is undone as D634 item 2 requires.

**What this rules out.** A success stub for a third-party provider,
calling a table entry the provider's version does not define, routing the
primitive provider, and loading images from outside the guest.
