# D904. M11: CryptoAPI key functions fail without keys, and crypt32 opens the registry's system stores

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D910, D1309, D1417
- **Superseded by:** —

**Decision.** For Clair Obscur: Expedition 33, whose import table names
them, advapi32 exports eight more CryptoAPI functions and crypt32 seven
more certificate-store functions:

- advapi32: `CryptEnumProvidersW` and `CryptGetProvParam` answer for the
  four providers D738 opens; `CryptSetHashParam` sets a hash's value
  (`HP_HASHVAL`). minwine's contexts are verification contexts with no key
  pair and nothing makes a key (D747 §2), so `CryptGetUserKey` and
  `CryptSignHashW` fail with `NTE_NO_KEY`, and `CryptDestroyKey`,
  `CryptExportKey` and `CryptDecrypt` with `NTE_BAD_KEY`, after the
  argument checks Learn names.
- crypt32: `CertOpenStore` (system stores, memory and collection stores),
  `CertOpenSystemStoreW` and `CertOpenSystemStoreA` open a store of the
  certificates the prefix's registry holds for that system store;
  `CertEnumCertificatesInStore`, `CertDuplicateCertificateContext`,
  `CertGetEnhancedKeyUsage` and `CertGetIntendedKeyUsage` work on the
  contexts of any store, D739's message stores included.

Nothing is faked: a key operation fails, a store holds exactly what the
registry holds, and no store can be written.

Sources. "doc" is a Microsoft Learn page, retrieved 2026-12-16:
`CryptEnumProvidersW`, `CryptGetProvParam`, `CryptGetUserKey`,
`CryptDestroyKey`, `CryptExportKey`, `CryptDecrypt`, `CryptSignHashW`,
`CryptSetHashParam`, `CertOpenStore`, `CertOpenSystemStoreW`,
`CertEnumCertificatesInStore`, `CertDuplicateCertificateContext`,
`CertGetEnhancedKeyUsage`, `CertGetIntendedKeyUsage` and "System Store
Locations". "inferred" is minwine's choice where Learn is silent and no
native run has shown Windows' answer. No Wine or ReactOS code was read. No
native run was made.

## 1. Providers and their parameters (advapi32, `crates/cng/src/capi.rs`)

- A context now records its provider as well as its type. A NULL provider
  name opens the type's default provider: "Microsoft Strong Cryptographic
  Provider" for `PROV_RSA_FULL`, "Microsoft Enhanced RSA and AES
  Cryptographic Provider" for `PROV_RSA_AES` (inferred from the
  `Defaults\Provider Types` values Windows 10 and 11 ship).
- `CryptEnumProvidersW(dwIndex, pdwReserved, dwFlags, ...)`: the four
  providers in the order of their registry keys' names (Base, Enhanced,
  Enhanced RSA and AES, Strong), with their types; the name's size in
  bytes with its NUL; `ERROR_MORE_DATA` for a short buffer;
  `ERROR_NO_MORE_ITEMS` past the last (doc). A reserved pointer is
  `ERROR_INVALID_PARAMETER`, a flag `NTE_BAD_FLAGS` (doc). The type is
  written on a size query too (inferred). Windows lists every installed
  provider (the DSS, SChannel and smart-card ones too): minwine lists the
  four it can open (`limit crypt-providers`).
- `CryptGetProvParam`: `PP_NAME` (ANSI, the provider opened), `PP_PROVTYPE`,
  `PP_IMPTYPE` (`CRYPT_IMPL_SOFTWARE`), `PP_VERSION` (0x200, version 2.0:
  inferred) and `PP_ENUMALGS`. `PP_ENUMALGS` lists the context's hashes
  (MD5, SHA-1, and SHA-256 on `PROV_RSA_AES`, D747 §2) as
  `PROV_ENUMALGS` records named "MD5", "SHA-1", "SHA-256" with their bit
  lengths; `CRYPT_FIRST` restarts; past the last `ERROR_NO_MORE_ITEMS`
  (doc). A size query, or a buffer too short, does not move the
  enumeration on (inferred). Windows' providers also list their ciphers,
  signatures and key exchanges, which minwine does not have; every other
  parameter (`PP_ENUMALGS_EX`, `PP_CONTAINER`, `PP_UNIQUE_CONTAINER`,
  `PP_KEYSPEC`, ...) is `NTE_BAD_TYPE` (`limit crypt-prov-params`). A flag
  on another parameter is `NTE_BAD_FLAGS`, a context that is not live
  `NTE_BAD_UID`, a NULL `pdwDataLen` `ERROR_INVALID_PARAMETER`.

## 2. Keys and signatures

- `CryptGetUserKey`: `NTE_NO_KEY` on a live context (doc: "The key
  requested by the dwKeySpec parameter is nonexistent"); `NTE_BAD_UID`
  otherwise.
- `CryptDestroyKey`, `CryptExportKey`, `CryptDecrypt`: `NTE_BAD_KEY` for
  every handle, since none names a key (doc lists `NTE_BAD_KEY`; choosing
  it over `ERROR_INVALID_HANDLE` for a never-valid handle is inferred).
- `CryptSignHashW`: the hash is checked first (`NTE_BAD_HASH`,
  `NTE_BAD_UID` for a released context's hash, D747 §7), then the flags
  (`CRYPT_NOHASHOID`, `CRYPT_TYPE2_FORMAT`, `CRYPT_X931_FORMAT`; any other
  `NTE_BAD_FLAGS`), the key spec (`AT_KEYEXCHANGE` or `AT_SIGNATURE`, else
  `NTE_BAD_ALGID`, doc), then `NTE_NO_KEY`, for a size query too (a
  signature's size is its key's). This order and a NULL `pdwSigLen` as
  `ERROR_INVALID_PARAMETER` are inferred.
- `CryptSetHashParam`: `HP_HASHVAL` replaces the value with the hash's
  size of bytes from `pbData` and finishes the hash, so `CryptHashData`
  after it is `NTE_BAD_HASH_STATE` (doc's "already marked finished") and
  `CryptGetHashParam(HP_HASHVAL)` returns it. A flag is `NTE_BAD_FLAGS`;
  `HP_HMAC_INFO` (these hashes are never HMAC ones) and every other
  parameter is `NTE_BAD_TYPE` (inferred); a NULL `pbData` for
  `HP_HASHVAL` is `ERROR_INVALID_PARAMETER` (inferred). Setting a finished
  hash's value again is allowed (inferred).

## 3. System stores (crypt32)

- **Where the certificates are.** A system store's physical stores are
  registry keys, `<root>\<path>\<name>\Certificates\<SHA-1>\Blob`, the
  serialized element D739 §5 and D863 read (`certs::roots::store_element`).
  Which physical stores make up a logical store is Learn's "System Store
  Locations" tables (doc):
  - current user (`HKCU\Software\Microsoft\SystemCertificates`): `Root` is
    the user's own and the local machine's `Root`; `Trust` and `CA` add the
    user's group policy (`HKCU\Software\Policies\Microsoft\
    SystemCertificates`) and the local machine's;
  - local machine (`HKLM\SOFTWARE\Microsoft\SystemCertificates`): `Root`
    adds `AuthRoot` (where D863 puts the host's CA bundle) and, with
    `Trust` and `CA`, the machine's group policy
    (`HKLM\SOFTWARE\Policies\Microsoft\SystemCertificates`) and enterprise
    stores (`HKLM\SOFTWARE\Microsoft\EnterpriseCertificates`; the path is
    inferred: Learn names the location, not its key);
  - the three group-policy and enterprise locations read their own key;
  - every other store name is its location's own key only (inferred:
    Learn lists `MY`, `Root`, `Trust`, `CA` and `UserDS`).

  `.SmartCard` physical stores hold nothing (no smart cards). Duplicates
  across physical stores are kept, as a collection's siblings are
  (inferred).
- **Opening.** `CertOpenSystemStoreW/A(hProv, name)` is
  `CertOpenStore(CERT_STORE_PROV_SYSTEM, 0, hProv,
  CERT_STORE_NO_CRYPT_RELEASE_FLAG | CERT_SYSTEM_STORE_CURRENT_USER,
  name)` (doc: current user only), the A name in the ANSI code page.
  `CertOpenStore` takes the provider by number or by name
  (`CERT_STORE_PROV_MEMORY` 2 or "Memory", `CERT_STORE_PROV_SYSTEM_A` 9,
  `CERT_STORE_PROV_SYSTEM_W` 10 or "System", `CERT_STORE_PROV_COLLECTION` 11
  or "Collection"). Memory and collection stores open empty: no add
  function is exported, so they stay empty. A system store whose keys are
  all absent is `ERROR_FILE_NOT_FOUND` with
  `CERT_STORE_OPEN_EXISTING_FLAG` (doc), else an empty store (Windows
  would create its key: minwine never writes a store, `limit
  crypt32-stores`). Another provider is `ERROR_FILE_NOT_FOUND`
  (inferred). `CERT_STORE_DELETE_FLAG`, `CERT_STORE_CREATE_NEW_FLAG`, the
  services' and users' locations and names with a `\` (service, user or
  computer prefixes) are refused: `ERROR_NOT_SUPPORTED`, `E_INVALIDARG`
  for the names and for location 0 (`limit crypt32-stores`; the codes are
  inferred).
- **Read only.** The certificates are read once, at the open; changes to
  the registry later are not seen by an open store (inferred: Windows'
  registry stores notice changes only through `CertControlStore`).
- **Contexts.** A store holds a list of encoded certificates and, per
  certificate, its usage property; a context block is made at the first
  use and counted (D739 §3's scheme, now for any number of certificates,
  up to 4096 per store). D739's message stores keep their certificates
  in this list.
- `CertEnumCertificatesInStore(store, prev)`: the next certificate's
  context, `prev` freed (doc); past the last NULL with
  `CRYPT_E_NOT_FOUND` (doc). It is `CertFindCertificateInStore` with
  `CERT_FIND_ANY`, so a `prev` of another store, or a handle that is no
  store, is `E_INVALIDARG` as there (inferred).
- `CertDuplicateCertificateContext`: the same pointer with one more
  reference (doc); NULL gives NULL.

## 4. Key usages (`crates/certs/src/usage.rs`)

- `CertGetEnhancedKeyUsage(ctx, flags, ...)`: Learn's rules (doc). Flags
  0: neither the extension nor the store entry's
  `CERT_ENHKEY_USAGE_PROP_ID` present is zero purposes with last error
  `CRYPT_E_NOT_FOUND` (good for all uses); one present gives its list;
  both give the purposes on both lists, and an empty intersection is zero
  purposes with last error 0. `CERT_FIND_EXT_ONLY_ENHKEY_USAGE_FLAG` (2)
  and `CERT_FIND_PROP_ONLY_ENHKEY_USAGE_FLAG` (4) read one source; that
  source missing is `CRYPT_E_NOT_FOUND`, both flags `E_INVALIDARG`, a
  malformed source `CRYPT_E_ASN1_BADTAG` (all inferred). The block is
  `CERT_ENHKEY_USAGE` with its pointer array and dotted OIDs in the same
  buffer, with the size protocol of D739 §3 (`ERROR_MORE_DATA`). A
  context of a message store has no property.
- `CertGetIntendedKeyUsage(enc, pCertInfo, pb, cb)`: the
  `szOID_KEY_USAGE` (2.5.29.15) extension's bit-string octets, at most
  `cb` of them, the rest of the buffer zeroed, TRUE; without it the buffer
  zeroed, FALSE and last error 0 (doc). `szOID_KEY_ATTRIBUTES`
  (2.5.29.2) is not read (`limit crypt32-key-usage`). A malformed value is
  `CRYPT_E_ASN1_BADTAG` (inferred).

## What this rules out

- Keys of any kind in the CryptoAPI (`CryptGenKey`, `CryptImportKey`,
  key containers): still `limit crypt-keysets` (D738) and D747 §2.
- Writing to a store (`CertAddEncodedCertificateToStore`,
  `CertDeleteCertificateFromStore`), physical-store registration and
  remote stores.

## Evidence

- Tests: `cng::capi` unit tests (`providers_and_their_params`, `no_keys`,
  `a_set_hash_value`), `certs` test `enhanced_and_intended_key_usages`,
  and the self-checking cases `m11_capi_keys` and `m11_cert_stores`. In
  the conformance prefix of 2026-12-16, the current user's `ROOT`, the
  machine's `Root` and its `AuthRoot` each enumerated the host bundle's
  113 certificates (a one-off diagnostic run, not part of the case).
- A native run of both programs would check the inferred items above.
