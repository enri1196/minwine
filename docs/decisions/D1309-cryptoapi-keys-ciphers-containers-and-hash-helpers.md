# D1309. CryptoAPI keys, ciphers, blobs, signatures and key containers, and the MD4 and MD5 helpers (amends D738, D747, D904)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1405, D1417, D1421
- **Superseded by:** —

advapi32's CryptoAPI has keys. `CryptGenKey`, `CryptDeriveKey`,
`CryptImportKey`, `CryptExportKey`, `CryptEncrypt`, `CryptDecrypt`,
`CryptSignHash`, `CryptVerifySignature` and the key, hash and provider
parameters work with real algorithms, and `CryptAcquireContext` opens,
creates and deletes key containers. The rules of the earlier entries that no
key exists (D747 section 2, D904) and that no container does (D738 item 6)
no longer apply. Decided by the agent that built the package P09, and flagged
for review in the pull request. Where a rule says *inferred*, no source states
it and a native run should settle it. *The native run* is run 51923981536 on
Windows Server 2025, the sections `providers` and `provider-keys` of
`docs/m11-evidence/base-api-waves/r1/probes/m11_waves_token_probe-stdout.txt`
(the 32-bit program printed the same).

## Where the parts are

- `crates/cng::capi` holds the tables, checks, session ciphers, blobs and
  padding, tested on the host. It reuses the crate's ciphers and hashes: RC2,
  RC4, DES, 3DES, AES, MD2 to SHA-512. No dependency is added.
- RSA is bcrypt.dll's, loaded at the first use with `LoadLibraryExW` from
  System32. advapi32 has no allocator for big numbers (D682 item 3) and its
  import table stays as it was. `CryptGenKey` calls bcrypt.dll's private export
  `minwine_generate_rsa_key`, as `BCryptGenerateKeyPair` makes no pair under
  512 bits and the CryptoAPI does.
- `MD4*`, `MD5*` and `A_SHA*` are forwarders to ntdll (D971, D1275).

## Containers

A container is a registry key of the prefix:
`HKCU\Software\Microsoft\Cryptography\UserKeys\<name>`, or with
`CRYPT_MACHINE_KEYSET` `HKLM\SOFTWARE\Microsoft\Cryptography\MachineKeys\<name>`.
Its values `Signature` and `Exchange` each hold a word of flags (may the key
be exported) and the `PRIVATEKEYBLOB`, encrypted with `CryptProtectData`
(D959). Windows keeps the containers in files under the profile; no documented
function shows where.

**This is no protection from somebody who can read the prefix.** The DPAPI
master keys are in the same prefix (D959 to D961), so whoever can read its files
can decrypt a private key. minwine is not a sandbox (D89).

A verification context's pairs are in memory and end with it.

The default providers are where Learn's `CryptSetProviderEx` text puts them,
under `Cryptography\Providers\Type nnn` for the user and
`Cryptography\Defaults\Provider Types\Type nnn` for the machine.

## Limits

| limit | what is missing |
|---|---|
| `crypt-types` | provider types other than `PROV_RSA_FULL` and `PROV_RSA_AES`: `NTE_PROV_TYPE_NOT_DEF` |
| `crypt-hash-algs` | `CALG_MAC`, although `PP_ENUMALGS` lists it as Windows does, and the TLS hashes: `NTE_BAD_ALGID` |
| `capi-user-protected` | `CRYPT_USER_PROTECTED` asks a person: `NTE_SILENT_CONTEXT`, or `ERROR_NOT_SUPPORTED` |
| `capi-cfb-bits` | OFB, CTS, and a CFB feedback other than 8 bits: `NTE_BAD_DATA` |
| `capi-long-hmac-key` | HMAC keys over 1024 bytes |
| `capi-blobs` | `OPAQUEKEYBLOB` and `SYMMETRICWRAPKEYBLOB`: `NTE_BAD_TYPE` |
| `capi-sign-formats` | `CRYPT_X931_FORMAT` and `CRYPT_TYPE2_FORMAT`: `ERROR_NOT_SUPPORTED` |
| `capi-prov-params` | provider parameters outside those the rows name: `NTE_BAD_TYPE` |

## What the native run shows

- `PP_ENUMALGS` and `PP_ENUMALGS_EX` list the algorithms of each provider in
  Windows' order, with its names ("SHA-1", "SSL3 SHAMD5", "3DES TWO KEY",
  "AES 128"), long names, sizes and `dwProtocols` (the signing flag for a hash
  that can be signed; IPsec and signing for RSA). A test of `cng` compares
  every line of the run with the tables.
- `CryptGenKey` makes RSA pairs from 384 bits, in steps of 8. 256 and 376 bits
  are `NTE_BAD_FLAGS`.
- A 40-bit RC2 or RC4 key made without a flag has an 11-byte zero salt with
  every provider, and none with `CRYPT_NO_SALT`. `CRYPT_CREATE_SALT`, also
  beside `CRYPT_NO_SALT`, makes an 11-byte salt with the Base and the Strong
  provider, for a 128-bit key too. A derived key's is the hash's bytes after
  the key's, then zeros. With the Enhanced and the AES provider the flag makes
  none, and a 40-bit key then has none either.
- Without a length the Base provider's RC2 and RC4 keys have 40 bits, the
  others' 128 and no salt unless one is made.
- An RC2 key's effective length is its length unless `KP_EFFECTIVE_KEYLEN`
  sets it. Asked of an RC4 key it is `NTE_BAD_KEY`.

## Inferred rules

- Every length outside the range that `PP_ENUMALGS_EX` gives is
  `NTE_BAD_FLAGS`, a session key's too: the run has only RSA sizes under the
  least. The Base provider's exchange pairs thus end at 1024 bits.
- `KP_EFFECTIVE_KEYLEN` of the ciphers other than RC2 and RC4 is `NTE_BAD_KEY`
  too.
- `KP_PERMISSIONS` is encrypt, decrypt, read, write, MAC and the two key
  exchange bits, and export when the key is exportable.
- An HMAC used before `HP_HMAC_INFO` is `NTE_BAD_HASH_STATE`.
- `CryptHashSessionKey` does not hash the salt.
- `CryptEncrypt` with OAEP takes no label (`KP_OAEP_PARAMS` is
  `NTE_BAD_TYPE`).
- A container name of 260 or more units, or with `\`, is
  `NTE_BAD_KEYSET_PARAM`. A damaged container is `NTE_BAD_KEYSET`.
- A key or hash of a released context is `NTE_BAD_UID`. It keeps its place
  until all 1024 of the process are taken; then the ones of released contexts
  make room for new ones.
- 32-bit and 64-bit programs share the containers.

## Test vectors

RFC 1319, 1320 and 1321 (MD2, MD4, MD5), RFC 2202 (HMAC), RFC 2268 (RC2),
RFC 6229 (RC4), RFC 7515 appendix A.2 (an RSA key and its PKCS #1 v1.5
SHA-256 signature), FIPS 81, FIPS 180-2 and SP 800-38A.

No Wine or ReactOS source was opened for this work.
