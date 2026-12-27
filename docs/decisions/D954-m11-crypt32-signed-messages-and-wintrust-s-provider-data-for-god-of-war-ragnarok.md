# D954. crypt32's signed messages and WinTrust's provider data for God of War Ragnarök's signature checks

- **Status:** active
- **Recorded:** 2026-12-17
- **Milestone:** M11
- **Amended by:** D1000, D1015, D1027, D1362
- **Superseded by:** —

crypt32 verifies signed messages for real: `CryptVerifyMessageSignature` checks the signer's signature with the key of the signer's certificate and returns the content and that certificate's context. The game's other imports on this path are added with it: `CryptDecodeObject` (two time types), `CertVerifyTimeValidity`, `CryptMemAlloc`, `CryptMemFree` and `CertAddStoreToCollection`. `WinVerifyTrust`'s `WTD_STATEACTION_VERIFY` now keeps a real `CRYPT_PROVIDER_DATA`, which `WTHelperProvDataFromStateData`, `WTHelperGetProvSignerFromChain` and `WTHelperGetProvCertFromChain` read. The parsing, the checks and the provider block's layout live in `crates/certs` (`message.rs`, `trust::provider`, `layout.rs`) and are tested on the host. The exports are in `guest-dlls/crypt32` and `guest-dlls/wintrust`, over our ntdll and bcrypt. wintrust now imports crypt32, as it does on Windows: its import direction in xtask's `GUEST_DLLS` gains `crypt32.dll`. No dependency is added.

**Context (observed under minwine, not on Windows).** The game is God of War Ragnarök, Steam app 2322010. GoWR.exe imports these crypt32 functions: `CryptVerifyMessageSignature`, `CertGetNameStringA`, `CertGetEnhancedKeyUsage`, `CryptDecodeObject`, `CertVerifyTimeValidity`, `CertAddStoreToCollection`, `CertOpenStore`, `CertFreeCertificateContext`, `CryptMemAlloc` and `CryptMemFree`. It imports these wintrust functions: `WinVerifyTrust`, `WTHelperProvDataFromStateData`, `WTHelperGetProvSignerFromChain` and `WTHelperGetProvCertFromChain`. The launch stopped at `crypt32.dll!CryptVerifyMessageSignature is not implemented`. Temporary traces in headless runs, removed afterwards, show this sequence:
1. The game reads the PS PC SDK runtime's `PsPcSdk.dll` signature with imagehlp (D884).
2. It calls `CryptVerifyMessageSignature` with `cbSize` 32, `X509 | PKCS_7` encoding, no provider, no callback, signer 0 and the 10 408-byte certificate body, padding included. It asks for the size only and takes the signer's context.
3. It checks the signer's name with `CertGetNameStringA(SIMPLE_DISPLAY)` ("Sony Interactive Entertainment LLC") and its EKU with `CertGetEnhancedKeyUsage`.
4. It calls `WinVerifyTrust(GENERIC_VERIFY_V2, WTD_STATEACTION_VERIFY)` on `PsPcSdk.dll`.
5. It calls `WTHelperProvDataFromStateData`, then `WTHelperGetProvSignerFromChain(pd, 0, TRUE, 0)` (the timestamp countersigner) and `WTHelperGetProvCertFromChain(counter, 0)`.
6. It opens a collection store and adds a store to it with `CertAddStoreToCollection`.
7. It decodes the countersigner's `signingTime` attribute with `CryptDecodeObject("1.2.840.113549.1.9.5")`.
8. It checks the publisher certificate at that time with `CertVerifyTimeValidity` and frees the context.

No native Windows run was made for this entry.

## Rules

1. **Where the code goes.**
   - `certs::message` decodes the message and checks the signer.
   - `trust::provider` builds the signer's chain and the timestamp's (`Stamp`) for the state.
   - `layout::write_provider_data` lays out the block at its guest address, in the same arena style as the chain contexts (D910).
2. **Decoding (inferred where noted).**
   - A blob that is not a DER `ContentInfo` is `CRYPT_E_ASN1_EOD` when the data ends before the element does, and `CRYPT_E_ASN1_BADTAG` otherwise (inferred).
   - Bytes after the `ContentInfo` are ignored, as a `WIN_CERTIFICATE`'s alignment padding is (inferred; the game passes them).
   - A `ContentInfo` of another type is `CRYPT_E_UNEXPECTED_MSG_TYPE`.
   - A signer index past the last signer is `CRYPT_E_NO_SIGNER` (Learn).
3. **The check.**
   - The message-digest attribute must equal the digest of the content's value octets, else `CRYPT_E_HASH_VALUE`.
   - The signature covers the signed attributes, or the content when there are none. A wrong signature is `NTE_BAD_SIGNATURE`, and an algorithm minwine does not verify is `NTE_BAD_ALGID`.
   - The content-type attribute is not compared to the content's type (inferred).
   - The chain and the certificate's validity time are not checked (Learn).
4. **The content handed out.** An OCTET STRING content gives its octets. Any other content gives its whole encoding, so Authenticode's `SpcIndirectDataContent` comes back as the 78-byte SEQUENCE the game received (inferred, as `CMSG_CONTENT_PARAM` hands out such content).
5. **The signer's certificate.**
   - Without `pfnGetSignerCertificate`, the certificate is looked up by issuer and serial number among the message's certificates (Learn). None there is `CRYPT_E_NOT_FOUND` (inferred).
   - With a callback, the callback gets a `CERT_INFO` that holds the issuer and the little-endian serial, and the message's certificates as a memory store. A NULL return keeps the callback's last error (inferred).
   - The context is the caller's to free.
6. **Out parameters.**
   - `*ppSignerCert` is set to NULL first. On any failure `*pcbDecoded` is 0 (inferred).
   - The size protocol is Learn's: a NULL `pbDecoded` gives the size, and a short buffer gives `ERROR_MORE_DATA` with the size (the signer context is then freed, inferred).
   - A wrong `cbSize`, or an encoding without `PKCS_7_ASN_ENCODING`, is `E_INVALIDARG` (Learn). A NULL `pVerifyPara` is too (inferred).
7. **`CryptDecodeObject`.**
   - `PKCS_UTC_TIME` and `szOID_RSA_signingTime` decode a UTCTime or GeneralizedTime to a `FILETIME`, in the size protocol.
   - Any other struct type is `ERROR_NOT_SUPPORTED` and logs a `minwine[guest]:` line (`limit crypt32-decode`).
   - An encoding type with neither ASN.1 flag is `ERROR_FILE_NOT_FOUND` (no decoder, inferred).
   - A NULL `pcbStructInfo` is `E_INVALIDARG` (inferred).
8. **The helpers.**
   - `CertVerifyTimeValidity` returns -1 before `NotBefore`, 1 after `NotAfter` and 0 otherwise. A NULL time means now (Learn).
   - `CryptMemAlloc` returns a process-heap block, zeroed (zeroing inferred). `CryptMemFree` frees it and ignores NULL.
9. **Collections.**
   - `CertAddStoreToCollection` records the sibling with its priority.
   - Before a find or an enumeration, a collection mirrors its siblings' certificates, higher priority first. A certificate added to a sibling later is mirrored then too. Nested collections are followed to depth 8.
   - A store that is not a collection, a sibling that is not a store, or a collection added to itself is `E_INVALIDARG` (inferred). Adding the same sibling twice changes nothing (inferred).
   - Writes through a collection stay `limit crypt32-store-writes` (D910).
10. **WinTrust's state.**
    - `WTD_STATEACTION_VERIFY` builds a `CRYPT_PROVIDER_DATA` of 240 bytes, in the Windows SDK layout with `pSigState` and `pSigSettings`. The offsets up to `dwUIStateFlags` were checked against mingw-w64's `wintrust.h` with a compiled probe.
    - `hWVTStateData` is the block's address, so `WTHelperProvDataFromStateData` returns it unchanged (inferred).
    - The block holds `pWintrustData`, the action GUID, 38 step-error slots, the message's store (`pahStores[0]`) and handle from `CryptQueryObject`, the encoding, one signer, `fRecallWithState`, the current time, the provider flags and `dwFinalError` (the verdict).
    - `WTD_STATEACTION_CLOSE` frees the block, the certificate contexts, the store and the message.
    - `psPfns`, `pPDSip` and `pChainContext` are NULL (`limit wintrust-provider-data`).
11. **The signer and its timestamp.**
    - The signer's `sftVerifyAsOf` is the time its chain is checked at: the timestamp's time, else now, as `WinVerifyTrust`'s verdict uses (D739). Its `pasCertChain` holds the chain, leaf first. Its `dwError` is the verdict when that is a failure.
    - An RFC 3161 timestamp token's signer, or a PKCS #9 countersignature, is the signer's countersigner 0. That countersigner has `dwSignerType = SGNR_TYPE_TIMESTAMP`, `sftVerifyAsOf` equal to the timestamp's time, and its own chain, built for time stamping at that time.
    - That RFC 3161 tokens appear here is inferred. Learn documents the members, not which timestamps fill them, and the game asks for countersigner 0 of a file whose only timestamp is an RFC 3161 token.
12. **`CRYPT_PROVIDER_CERT` (inferred).**
    - Each element's context is a `CertCreateContext` copy.
    - `fTrustedRoot` is set on the last element when an anchor is reached. `fSelfSigned` comes from the chain's self-signed bit.
    - `dwConfidence` has the signature, time, time-nesting and authority-key-identifier bits as the chain shows them.
    - `dwError` is `TRUST_E_CERT_SIGNATURE`, `CERT_E_UNTRUSTEDROOT` or `CERT_E_EXPIRED` from the element's error bits.
13. **The helpers' bounds (Learn).** An index past the signers, the countersigners or the chain gives NULL, and so does a NULL argument.

## Consequences

- The game passes its signature checks of `PsPcSdk.dll` under minwine. They are real checks: nothing is skipped or forced, and no game or Sony file is changed.
- The next stop is not about signatures. `PsPcSdk.dll` imports `NTDSAPI.dll` and `tbs.dll`, which minwine neither has nor lists as absent (D735). `LoadLibrary` of the runtime fails with `ERROR_MOD_NOT_FOUND` (126), observed with a probe in the scratch prefix, and the game shows "PlayStation(R) PC SDK Runtime is missing".
- Tests: host tests in `crates/certs/src/tests/message.rs`, and the conformance case `m11_crypt_verify_message`. That case is self-checking (`oracle = no`) because no native run has been made and Wine's crypt32 differs (D910). Its `root.cer` and `stamped.bin` are copies of `t46_trust`'s.

## Ruled out

- A fake "valid", a skipped check, or a patched or re-signed Sony file.
- Answering an unsupported `CryptDecodeObject` type with success.
- A provider block that leaves a member the game reads unset. It reads the countersigner and its certificate, and those are filled.
