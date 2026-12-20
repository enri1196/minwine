# D1015. M11: nested signatures and the strong signature policy for NVIDIA Streamline (amends D739, D954)

- **Status:** active
- **Recorded:** 2026-12-20
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

wintrust's `WinVerifyTrust` reads `WINTRUST_DATA.pSignatureSettings`. It
verifies the signature the settings name and applies the
`szOID_CERT_STRONG_SIGN_OS_1` or `szOID_CERT_STRONG_KEY_OS_1` policy when
`pCryptoPolicy` names one. It reports the file's number of secondary
signatures. crypt32 gains what Streamline uses to reach the nested
signer's key:
- `CryptMsgOpenToDecode` and `CryptMsgUpdate`;
- `CertOpenStore`'s `CERT_STORE_PROV_PKCS7` provider;
- `CryptDecodeObjectEx` with `CNG_RSA_PUBLIC_KEY_BLOB` and
  `CRYPT_DECODE_ALLOC_FLAG`.

This amends D739 §3 and §4 (crypt32's and wintrust's subsets) and D954
(the decoded message handles, `CryptDecodeObject`'s types).

## Why

God of War Ragnarök starts NVIDIA Streamline. Its `slInit` failed with
`sl::Result` 8 because `verifyEmbeddedSignature` rejected the plug-ins
`sl.common.dll`, `sl.dlss.dll`, `sl.dlss_g.dll`, `sl.pcl.dll` and
`sl.reflex.dll`. Streamline's check, in its open-source `security.cpp`
(read for behaviour only):
1. `WinVerifyTrust(WINTRUST_ACTION_GENERIC_VERIFY_V2)` with
   `WTD_REVOKE_NONE`, `WTD_STATEACTION_VERIFY` and settings
   `WSS_GET_SECONDARY_SIG_COUNT | WSS_VERIFY_SPECIFIC`, `dwIndex` 0, and
   the `szOID_CERT_STRONG_SIGN_OS_CURRENT` policy. It needs
   `ERROR_SUCCESS` and `cSecondarySigs` equal to 1.
2. It resolves ten crypt32 functions with `GetProcAddress`. Each must
   exist.
3. It walks the primary signer's unsigned attributes to
   `szOID_NESTED_SIGNATURE` (1.3.6.1.4.1.311.2.4.1). It decodes the value
   with `CryptMsgOpenToDecode` and `CryptMsgUpdate`, and opens its
   certificates with `CertOpenStore(CERT_STORE_PROV_PKCS7)`.
4. It finds the signer's certificate and decodes its key with
   `CryptDecodeObjectEx(CNG_RSA_PUBLIC_KEY_BLOB, CRYPT_DECODE_ALLOC_FLAG)`.
   It compares the blob with the RSA-3072 key it embeds and frees it with
   `LocalFree`.

The files' primary signatures are NVIDIA Corporation's (RSA-3072,
SHA-256) under DigiCert Trusted Root G4, timestamped under Entrust
(D1012). Their nested signature is by the self-signed "NVIDIA Corporation
NVS Root" (RSA-3072, SHA-256).

## Rules (Learn, and what is inferred)

From Learn:
- `WINTRUST_SIGNATURE_SETTINGS`'s members and flags.
- `CERT_STRONG_SIGN_PARA`'s choices, and both OS_1 policies: RSA keys of
  at least 2047 bits, ECDSA keys of at least 256 bits, and no DSA. The
  sign policy allows SHA-2 hashes only; the key policy also allows SHA-1.
- `CryptMsgOpenToDecode`'s `dwMsgType` 0 (the type from the header).
- `CERT_STORE_PROV_PKCS7`: both encodings, `pvPara` a `CRYPT_DATA_BLOB`.
- `CryptDecodeObjectEx`'s allocation: `LocalAlloc` unless
  `CRYPT_DECODE_PARA.pfnAlloc` is set; `*pcbStructInfo` gets the size.
- `CNG_RSA_PUBLIC_KEY_BLOB`: a `BCRYPT_RSAKEY_BLOB` with the exponent and
  the modulus big-endian, the prime sizes 0.

Inferred (minwine's reading, no native run):
- **Count.** `cSecondarySigs` counts every value of every
  `szOID_NESTED_SIGNATURE` attribute of the primary signer. It is
  written only with `WSS_GET_SECONDARY_SIG_COUNT`.
- **Index.** `dwIndex` is read only with `WSS_VERIFY_SPECIFIC`; without
  it the primary signature is verified. Index `n` is the `n`th value. An
  index past the last one gives `TRUST_E_NOSIGNATURE`.
  `dwVerifiedSigIndex` is written whatever the verdict.
- **Strong policy scope.** It checks the PE digest's hash, the signer's
  digest and signature algorithms and key, and each chain element's
  signature with its issuer's key, except a self-signed root's own
  signature. Timestamps are not checked.
- **Strong policy failure.** A refused algorithm or key gives
  `NTE_BAD_ALGID` (`certs::trust::STRONG_SIGN_FAILURE`). Learn names no
  status and the SDK headers have no code for it: this is minwine's
  choice. **It needs a native run.** The conformance case does not check
  it. NVIDIA's files do not reach it.
- **Bad arguments.** `E_INVALIDARG` for:
  - a settings structure shorter than 32 bytes, or a policy shorter
    than 16 bytes;
  - an unknown OID or choice;
  - `CryptMsgOpenToDecode` without the PKCS #7 encoding or with a
    recipient;
  - a PKCS7 store without both encodings or with a NULL `pvPara`;
  - `CryptDecodeObjectEx` with the allocation flag and a NULL output.
- **Message states.** Before the final `CryptMsgUpdate`,
  `CryptMsgGetParam` gives `CRYPT_E_STREAM_MSG_NOT_READY`. After it, a
  further update gives `CRYPT_E_MSG_ERROR`. A final content that is not a
  `SignedData` gives `CRYPT_E_INVALID_MSG_TYPE`; PKCS #7's other types
  give `ERROR_NOT_SUPPORTED` with a log line.
- **Key blob.** Leading zero octets of the modulus and the exponent are
  dropped (Learn's rule for `RSA_CSP_PUBLICKEYBLOB`'s modulus). A key that
  is not a DER `RSAPublicKey` gives `CRYPT_E_ASN1_BADTAG`. An exponent over
  64 bits gives `ERROR_NOT_SUPPORTED` (Learn: unsupported since 1903).
- **State.** The `WTD_STATEACTION_VERIFY` state of a secondary signature
  holds that signature's store, message, signer and chain.

## Limits (fail visibly)

- `limit wintrust-strong-sign`: a serialized policy
  (`CERT_STRONG_SIGN_SERIALIZED_INFO_CHOICE`) gives
  `HRESULT_NOT_SUPPORTED`.
- `limit wintrust-sealing`: `WSS_VERIFY_SEALING` gives
  `HRESULT_NOT_SUPPORTED`.
- `limit crypt32-msg-decode`: a named message type, streaming and
  detached messages, and PKCS #7's non-signed types give
  `ERROR_NOT_SUPPORTED`.
- `limit crypt32-crl-ctl`: a PKCS7 store holds the message's certificates
  only; its CRLs and CTLs are dropped.

## Tests

- `crates/certs/src/tests/nested.rs`: synthetic images of Streamline's
  shape, made with the existing offline helpers and no new dependency.
- `tests::real::streamline_plugins_verify_with_their_nested_nvidia_key`
  reads the five plug-ins when `MINWINE_STREAMLINE_DIR` names the game's
  folder. Each verifies under the strong policy with one secondary
  signature. The nested signer's blob is 411 bytes, with the SHA-256 of
  Streamline's constant (`0281432f…89c8`). The nested signature itself is
  `CERT_E_UNTRUSTEDROOT`: no store trusts NVIDIA's own root.
- The conformance case `m11_nested_signature` (`oracle = no`) runs
  Streamline's sequence on the synthetic image. Its fixtures come from
  `cargo test -p certs fixtures`.
