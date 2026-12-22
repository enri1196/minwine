# D863. M11: the host's CA bundle becomes the prefix's AuthRoot store, trusted for code signing (amends D739)

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D1061
- **Superseded by:** —

**Decision.** wintrust trusts three sets of roots:
- every root of the host's CA bundle;
- D739 §5's four pinned roots, which are kept;
- the prefix's machine `ROOT` store, as before.

`minwine run` copies the host's bundle into the prefix's
`HKLM\SOFTWARE\Microsoft\SystemCertificates\AuthRoot\Certificates` store
before the program starts. wintrust reads that store beside `ROOT` at each
verification. A host root is trusted for every usage.

The user made this call on 2026-12-13: "Trust the whole list, I think each
Linux os has those roots in a package, we should use it." It reverses
D739 §5's rejection of the host's store ("Rejected: the host's store
alone …; the host's store and the pinned list together …"). It amends §5's
trust store, and the `limit wintrust-stores` text that said `AuthRoot` is
not read.

## Why

Hogwarts Legacy's Denuvo layer checks the Authenticode signature of
`Engine/Binaries/ThirdParty/Steamworks/Steamv165/Win64/steam_api64.dll`
(Steamworks SDK 1.65, Valve's DigiCert-signed copy) through wintrust
before it loads the DLL.

In minwine run r16
(`target/game-analysis/hogwarts/runs/r16-nttrace/minwine.log`):
- line 7: the game reads the file;
- line 12: wintrust opens
  `\Registry\Machine\SOFTWARE\Microsoft\SystemCertificates\ROOT\Certificates`,
  which is absent (`0xc0000034`);
- line 16: wintrust (base `0x3FF8_2400_0000`) is unloaded;
- line 20: wintrust is loaded again;
- lines 22 and 23: the game looks for `steam_api64.dll` in its root
  folder, which has none;
- line 37: the game draws "Failed to load SteamAPI".

The log does not show WinVerifyTrust's return value.

The signature has two chains, and both end at DigiCert Trusted Root G4,
which none of D739's four pinned roots is:
- the signer: Valve Corp. → DigiCert Trusted G4 Code Signing RSA4096
  SHA384 2021 CA1 → DigiCert Trusted Root G4;
- the RFC 3161 timestamp: DigiCert SHA256 RSA4096 Timestamp Responder
  2025 1 → DigiCert Trusted G4 TimeStamping RSA4096 SHA256 2025 CA1 →
  DigiCert Trusted Root G4.

Microsoft's `authroot.stl` lists that root (SHA-1
`ddfb16cd4931c973a2037d3fc83a4d7d775d05e4`). It was downloaded on
2026-12-13 and is byte-for-byte D739's: `authrootstl.cab` SHA-256
`4d388bef75f08c984ced335976f7549936c82335e5071c1067092d9028bec81e`,
`authroot.stl` SHA-256
`8944b786cafe3ce419d86d1e4f9b855104aa8ae159d990406adc517a6e2a0e32`.
- **Usages.** Its entry gives client authentication, code signing,
  e-mail, server authentication and time stamping.
- **Hash.** Its 1.3.6.1.4.1.311.10.11.98 value equals the certificate's
  SHA-256, `552f7bdcf1a7af9e6ce672017f4f12abf77240c78e761ac203d1d9d20ac89988`.
- **No date restriction.** It has no 1.3.6.1.4.1.311.10.11.126 or .127
  attribute.

So on Windows the file verifies. That is inferred from the CTL; no native
run has checked it.

Pinning one more root per game would repeat D739's procedure for every
publisher. The host's bundle is the list the user's own Linux programs
already trust, and the distribution keeps it current.

## Verdicts

- **Before.** With the four pinned roots and an empty prefix store,
  minwine's verdict on the user's copy is `TRUST_E_TIME_STAMP`
  (0x80096005). The timestamp is checked first (D739 §4 step 6), and its
  chain is not trusted. The signer's chain on its own is
  `CERT_E_UNTRUSTEDROOT` (0x800B0109).
- **After.** `ERROR_SUCCESS`, through the host bundle's DigiCert Trusted
  Root G4. This host's bundle, `/etc/ssl/cert.pem`, holds 113 roots.
- **Evidence.**
  - The host test
    `hogwarts_legacy_steam_api64_verifies_through_the_host_bundle` in
    `crates/certs/src/tests/real.rs` checks all three verdicts. It is
    `#[ignore]`, because it reads the user's Steam library and the host's
    bundle.
  - A throwaway guest program that calls WinVerifyTrust on the file under
    `minwine run` printed `0x80096005` in a prefix with no bundle
    (`SSL_CERT_FILE` naming a missing file), and `0x00000000` with the
    host's bundle.

## How

- **Finding the bundle.** `SSL_CERT_FILE`, when it is set and not empty,
  as OpenSSL reads it. Otherwise the first of these that exists:
  1. `/etc/ssl/certs/ca-certificates.crt` (Debian, Ubuntu; a link on Arch);
  2. `/etc/pki/tls/certs/ca-bundle.crt` (Fedora, RHEL);
  3. `/etc/ssl/ca-bundle.pem` (openSUSE);
  4. `/etc/ca-certificates/extracted/tls-ca-bundle.pem` (Arch);
  5. `/etc/ssl/cert.pem` (Alpine and others).

  The list is `certs::pem::HOST_BUNDLES`. Note that cargo sets
  `SSL_CERT_FILE` for the processes it runs (through openssl-probe), so
  under `cargo test` the bundle is the one it names.
- **Reading it.** Each `CERTIFICATE` block of the PEM text that decodes
  to one X.509 certificate is taken. Other blocks and broken blocks are
  skipped. The parsing is `certs::pem`, with no new dependency.
- **The store.** `crates/cli/src/host_roots.rs` writes each certificate
  in the machine hive:
  - the key is `AuthRoot\Certificates\<SHA-1, upper-case hex>`;
  - its `Blob` value is `REG_BINARY`;
  - the value is a serialized certificate element of one
    `CERT_CERT_PROP_ID` (32) record, the form D739 §5 reads.

  The key name, the value type and the element form follow Windows'
  system stores (inferred). Windows' own entries carry more properties.
- **No usage record.** No `CERT_ENHKEY_USAGE_PROP_ID` record is written,
  so wintrust trusts each host root for every usage.
- **Keeping it in step.** The store follows the bundle. An entry the bundle
  no longer has is deleted, a new one is added, and an unchanged bundle
  commits nothing. On this host the import adds about 1 ms to a run
  (15 interleaved runs, median 9.8 ms against 8.6 ms, release build).
- **No usable bundle.** A missing or unreadable bundle, or one without
  certificates, leaves the store as it is and logs one line
  (`minwine: host roots: …`). In a new prefix the store is then empty, and
  wintrust trusts the pinned four and `ROOT`.
- **Where it lives.** Windows keeps the Trusted Root Program's roots, the
  ones downloaded as needed, in the `AuthRoot` store (inferred). That is
  why the host's bundle goes there, and not into `ROOT`, which stays the
  administrator's (D739 §5, `t46_trust`).
- **No new interfaces.** No new NT call, bridge operation or guest ABI.
  The host writes the prefix's registry through `crates/registry`, and the
  guest wintrust reads it with the NtOpenKey, NtEnumerateKey and
  NtQueryValueKey calls it already used. Its per-store entry limit rises
  from 256 to 1024.

## Differences from Windows (known)

- **Usages.** Windows restricts each root's usages through
  `authroot.stl`. A PEM bundle carries no trust bits, and the host's
  `objsign-ca-bundle.pem` is empty (D739 §5). So every host root is
  trusted for code signing and time stamping, and for every other usage,
  where Windows may trust it for server authentication only.
- **Which roots.** The host's list is Mozilla's, not Microsoft's.
  - Roots Microsoft trusts only for code signing or time stamping are
    missing unless pinned. GlobalSign Code Signing Root R45 and
    GlobalSign Timestamping Root R45 (Notepad++ and `t46_trust`) are such
    roots, which is why D739's four pinned roots stay.
  - Roots only in Mozilla's list are trusted where Windows would not trust
    them.
- **No date restrictions.** No date-restriction attributes are modelled,
  as in D739.

## Consequences

- Any program whose chains end at a root in the host's bundle now
  verifies. Its signature is then accepted where Windows might refuse a
  usage.
- winhttp's TLS trust (D750 item 7) already uses the host's bundle, through
  `rustls-native-certs`. That crate looks for the bundle by its own list,
  and also reads `SSL_CERT_DIR`. The two lists may pick different files on
  an unusual host.
- `t46_trust` is unchanged. Its test root still comes from the `ROOT`
  store, and its untrusted case stays untrusted.

Rejected:
- **One more pinned root, DigiCert Trusted Root G4.** It was prepared
  first, then dropped by the user's call above.
- **The whole `authroot.stl`.** That would put Microsoft data in the
  repository and still need updating.
- **The host bundle read by the guest DLL.** A guest DLL reads no host
  files.
