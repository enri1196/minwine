# D910. M11: crypt32 chains, writable memory stores and ncrypt for msquic (amends D904)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** For the msquic.dll that Clair Obscur: Expedition 33 ships,
crypt32 exports ten more functions and minwine gains an ncrypt.dll guest
DLL with two:

- crypt32 builds and checks certificate chains:
  - `CertCreateCertificateChainEngine` and `CertFreeCertificateChainEngine`;
  - `CertGetCertificateChain` and `CertFreeCertificateChain`;
  - `CertVerifyCertificateChainPolicy` for the base and SSL policies.
- Memory stores can be written: `CertCreateContext`,
  `CertAddCertificateContextToStore` and `CertSetCertificateContextProperty`.
  This amends D904's "no store can be written" for memory stores only.
- No certificate has a private key (D904):
  - `CryptAcquireCertificatePrivateKey` fails with `CRYPT_E_NO_KEY_PROPERTY`;
  - `PFXExportCertStoreEx` checks its arguments and then fails.
- ncrypt.dll exports `NCryptFreeObject` and `NCryptGetProperty`. Both
  answer `NTE_INVALID_HANDLE`: minwine has no key storage provider, so no
  NCrypt handle can exist.

Chains are built by the host-tested `certs` crate (`chain::build`,
`policy`) over the same signature checks as D884's Authenticode chains, so
a chain is trusted only when a real signature path reaches a trusted root.

Sources:

- "doc": a Microsoft Learn page, retrieved 2026-12-16, for each function
  named, `CERT_CHAIN_CONTEXT`, `CERT_TRUST_STATUS`,
  `CERT_CHAIN_POLICY_PARA`, `CERT_CHAIN_POLICY_STATUS` and
  `SSL_EXTRA_CERT_CHAIN_POLICY_PARA`.
- The structure layouts and constants come from llvm-mingw's `wincrypt.h`,
  `ncrypt.h`, `wininet.h` and `winerror.h`.
- How msquic calls these functions comes from msquic's MIT-licensed
  `src/platform/cert_capi.c` (main branch), read for behaviour only:
  - `CertGetCertificateChain` with a NULL engine, the leaf's own store as
    the additional store, and an OR match of the server- or
    client-authentication OID;
  - `CertVerifyCertificateChainPolicy(CERT_CHAIN_POLICY_SSL)` with
    `AUTHTYPE_SERVER` and the server name;
  - `CryptAcquireCertificatePrivateKey(SILENT | ONLY_NCRYPT)`, and
    `NCryptFreeObject` only after it succeeds.
- "inferred": minwine's choice where Learn is silent and no native run has
  shown Windows' answer.

No Wine or ReactOS code was read and no native run was made, so every
rule below that is not "doc" is inferred.

## 1. Engines (`guest-dlls/crypt32/src/chain.rs`)

- `CertCreateCertificateChainEngine` (doc for the fields):
  - a `cbSize` below the Windows 7 size (64) is `E_INVALIDARG` (inferred);
  - `hExclusiveRoot` replaces the trusted roots;
  - `hRestrictedRoot` narrows them to the certificates in both stores;
  - `hRestrictedOther` and the `rghAdditionalStore` stores add issuers;
  - `CERT_CHAIN_USE_LOCAL_MACHINE_STORE` takes the local machine's stores.
- `HCCE_CURRENT_USER` (NULL) and `HCCE_LOCAL_MACHINE` (doc) are the
  default engines. Their roots are the Root store's view (D904: Root plus
  .LocalMachine and .AuthRoot) and the pinned roots (D863). Their issuers
  are the CA and My stores (inferred: Windows also uses the Trust store,
  the chain cache and AIA retrieval).
- `limit crypt32-chain-engine`: no cache, cycle detection beyond D884's
  depth limit, URL retrieval or AIA fetching; the cache, timeout and
  exclusive-flags fields are read and ignored.

## 2. Chains

- One simple chain (`cChain` 1), the best path `chain::build` finds:
  - the issuers are taken from the engine's issuer stores and the
    additional store;
  - a trusted root ends it;
  - with no trusted root, the best untrusted path ends at a self-signed
    certificate (`CERT_TRUST_IS_UNTRUSTED_ROOT`) or at the last certificate
    whose issuer was not found (`CERT_TRUST_IS_PARTIAL_CHAIN`).
- No lower-quality chains are returned (inferred: Windows may add them
  with `CERT_CHAIN_RETURN_LOWER_QUALITY_CONTEXTS`).
- Element 0's `pCertContext` is the caller's context, duplicated. The
  other elements get contexts that carry their store's properties
  (inferred).
- Per-element `dwErrorStatus` bits (doc names; which element carries them
  is inferred):
  - `NOT_TIME_VALID` at the given time or now;
  - `NOT_SIGNATURE_VALID`;
  - `INVALID_BASIC_CONSTRAINTS` for an issuer that is not a CA;
  - `UNTRUSTED_ROOT`, `PARTIAL_CHAIN`;
  - `NOT_VALID_FOR_USAGE` on each element whose own extended key usage,
    or whose issuers' or root's allowed usages, refuse the requested
    usages (AND or OR, doc). With no element to blame, the leaf carries it.
- `dwInfoStatus` bits (inferred placement):
  - `HAS_KEY_MATCH_ISSUER` or `HAS_NAME_MATCH_ISSUER` with
    `HAS_PREFERRED_ISSUER` for an element with an issuer;
  - `IS_SELF_SIGNED` for the root;
  - `IS_FROM_EXCLUSIVE_TRUST_STORE` for an exclusive engine.
- The chain's and the context's `TrustStatus` are the OR of the elements'
  errors, and their info is what every element has (doc for the OR).
- `pApplicationUsage` of each element is the usages its own EKU and every
  issuer above it allow, or NULL for any usage (doc's meaning).
- Revocation: `limit crypt32-revocation`. minwine fetches no CRL and
  speaks no OCSP. A `CERT_CHAIN_REVOCATION_CHECK_*` flag marks the
  elements it covers `REVOCATION_STATUS_UNKNOWN | OFFLINE_REVOCATION`, the
  answer Windows gives when it cannot reach a server (doc names), which
  msquic and Learn's callers treat as ignorable.
- `CertFreeCertificateChain` frees the block and the element contexts.
  NULL is accepted.

## 3. Policies (`crates/certs/src/policy.rs`)

- `CERT_CHAIN_POLICY_BASE` maps the first error to its HRESULT:
  `TRUST_E_CERT_SIGNATURE`, `CRYPT_E_REVOKED`, `TRUST_E_EXPLICIT_DISTRUST`,
  `CERT_E_UNTRUSTEDROOT`, `CERT_E_CHAINING`, `CERT_E_EXPIRED`,
  `CERT_E_WRONG_USAGE`, `TRUST_E_BASIC_CONSTRAINTS`, and then
  `CRYPT_E_NO_REVOCATION_CHECK` / `CRYPT_E_REVOCATION_OFFLINE` (doc
  names).
  - The order and the element index reported are inferred.
  - The `CERT_CHAIN_POLICY_IGNORE_*` and `ALLOW_UNKNOWN_CA` flags skip
    their errors (doc).
  - Success sets `dwError` 0 and both indexes to -1 (inferred).
- `CERT_CHAIN_POLICY_SSL`: the base checks, with `fdwChecks`'
  `SECURITY_FLAG_IGNORE_*` mapped onto the base flags (inferred).
  - For `AUTHTYPE_SERVER` with a server name, the leaf must name the
    server, or the policy fails with `CERT_E_CN_NO_MATCH` at element 0.
    The leaf's subjectAltName dNSNames are checked, or its CN when it has
    none (inferred, RFC 6125's rule).
  - A `*.` wildcard matches one leftmost label and needs two labels after
    it. Case and a trailing dot are ignored.
  - `IGNORE_CERT_CN_INVALID` or `CERT_CHAIN_POLICY_IGNORE_INVALID_NAME_FLAG`
    skips the name check.
- Every other policy OID is `ERROR_NOT_SUPPORTED` with FALSE:
  `limit crypt32-chain-policies` (Authenticode, EV, Microsoft root and the
  rest).

## 4. Writable memory stores (`guest-dlls/crypt32/src/write.rs`)

- `CertCreateContext(CERT_STORE_CERTIFICATE_CONTEXT, X509, ...)` (doc):
  - it makes a context in a hidden store, which the context keeps alive;
  - `CERT_CREATE_CONTEXT_NOCOPY_FLAG` calls `pfnFree` when the context is
    freed, or at once on failure;
  - a non-X509 encoding is `E_INVALIDARG`, undecodable bytes
    `CRYPT_E_ASN1_BADTAG` (inferred);
  - CRL and CTL contexts are `ERROR_NOT_SUPPORTED`
    (`limit crypt32-crl-ctl`).
- `CertAddCertificateContextToStore` honours all seven dispositions (doc),
  with two choices of minwine's:
  - a match is the same issuer and serial number (inferred);
  - a replaced context stays valid for its holders but leaves the store's
    enumeration.

  The INHERIT_PROPERTIES variants merge the properties (doc). A refused
  add is `CRYPT_E_EXISTS`, and the out pointer is NULLed first.
- Only memory stores opened without `CERT_STORE_READONLY_FLAG` take adds.
  System and collection stores answer `E_ACCESSDENIED`
  (`limit crypt32-store-writes`; Windows would write the registry).
- `CertSetCertificateContextProperty` (doc) stores the properties a
  context's entry holds, and NULL data deletes one:
  - `CERT_KEY_PROV_INFO_PROP_ID`, `CERT_KEY_CONTEXT_PROP_ID` and
    `CERT_KEY_PROV_HANDLE_PROP_ID` with data are `ERROR_NOT_SUPPORTED`
    (`limit crypt32-key-props`);
  - on a system store, a property is set only in memory, with
    `CERT_SET_PROPERTY_INHIBIT_PERSIST_FLAG` or `..._IGNORE_PERSIST_ERROR_FLAG`,
    and is otherwise `ERROR_NOT_SUPPORTED` (inferred).
  - `CertGetCertificateContextProperty` returns a stored property first.

## 5. Private keys

- No certificate carries `CERT_KEY_PROV_INFO_PROP_ID`, and none can be
  given one (§4). After its argument checks, `CryptAcquireCertificatePrivateKey`
  therefore fails with `CRYPT_E_NO_KEY_PROPERTY`, which Learn names for a
  certificate without that property. Its outputs are left untouched
  (inferred).
- `PFXExportCertStoreEx`:
  - a NULL store or blob is `E_INVALIDARG`;
  - `EXPORT_PRIVATE_KEYS | REPORT_NO_PRIVATE_KEY` with any certificate is
    `CRYPT_E_NO_KEY_PROPERTY` (doc's flag);
  - anything else is `ERROR_NOT_SUPPORTED` (`limit crypt32-pfx`: no PKCS #12
    encoder).
- msquic's servers need a key; its clients, Clair Obscur's case, do not.

## 6. ncrypt.dll: a guest DLL, not an absent DLL

- msquic imports `NCryptFreeObject` and `NCryptGetProperty` statically,
  so the image needs an ncrypt.dll that loads. Two ways were possible:
  - a D735 absent DLL would bind fail-closed thunks;
  - minwine can give the answers Windows gives for every handle that can
    exist here.
- minwine takes the second, since both answers are defined:
  - no key storage provider is exported (no `NCryptOpenStorageProvider`);
  - `CryptAcquireCertificatePrivateKey` never hands out a key (§5).
  - So every handle a program can pass is invalid, and
    `NTE_INVALID_HANDLE` is the documented answer (doc), not a success
    stub.
- The DLL imports nothing and is based at `0x3FF8_4600_0000`
  (`docs/abi.md`). Every other ncrypt function is absent from it:
  - a static import binds a logging thunk (invariant 5);
  - `GetProcAddress` returns NULL.
- Checking the handle before the other arguments is inferred.

## Tests

- `certs::tests::chains` (host).
- `tests/conformance/m11_cert_chains`, `oracle = no`: Wine's crypt32
  differs and no native run was made (D49).
  - It uses an OpenSSL-made EC P-256 root and leaf valid from 2026 to 2125.
  - It covers every rule above that a program can see, except the
    collection-store refusal.

## What this rules out

- Faking a trusted chain: a chain without a real signature path to a
  trusted root carries the error, and no policy flag is set for the
  caller.
- Faking a key: no handle, no PFX bytes.
- Writing the registry's system stores; that would need its own decision.
