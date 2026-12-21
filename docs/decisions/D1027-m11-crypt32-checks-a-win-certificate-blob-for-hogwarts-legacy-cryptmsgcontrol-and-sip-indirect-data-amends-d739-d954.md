# D1027. M11: crypt32 checks a WIN_CERTIFICATE blob for Hogwarts Legacy: CryptMsgControl and SIP_INDIRECT_DATA (amends D739, D954)

- **Status:** active
- **Recorded:** 2026-12-21
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

crypt32.dll takes a PKCS #7 SignedData as well as a PE's embedded signature
in `CryptQueryObject`, from a `CRYPT_DATA_BLOB` as well as a file. It answers
`CMSG_CONTENT_PARAM` and `CMSG_INNER_CONTENT_TYPE_PARAM`. It checks a
signer's signature in `CryptMsgControl` (`CMSG_CTRL_VERIFY_SIGNATURE` and
`CMSG_CTRL_VERIFY_SIGNATURE_EX`) through `crates/certs` and bcrypt.dll. It
decodes Authenticode's `SpcIndirectDataContent` into a `SIP_INDIRECT_DATA`
in `CryptDecodeObject(Ex)`. It exports `CertFindExtension` and
`CryptHashCertificate2`. This amends D739 §3, which made a blob
`ERROR_NOT_SUPPORTED` and named only the embedded signature, and D954,
whose `CryptDecodeObject` decoded the time types only.

## Context

Hogwarts Legacy (Steam 990080) stops with "Failed to load SteamAPI".
Before it loads `steam_api64.dll` it resolves its crypt32 functions by
walking crypt32's export name table, then checks that DLL's Authenticode
signature itself. Under minwine, `CryptQueryObject(CERT_QUERY_OBJECT_BLOB)`
answered `ERROR_NOT_SUPPORTED`, and `CryptMsgControl`, `CertFindExtension`
and `CryptHashCertificate2` were not exported.

The game's sequence was read from a Proton `+crypt,+wintrust` trace
(`target/hog-work/runs/p1/steam-990080.log`, not committed: it is Wine's
behaviour, not Windows'). Calls made from inside Wine's own wintrust and
crypt32 were told apart by their order and left out. What the game itself
calls, in order:

1. `WinVerifyTrust(GENERIC_VERIFY_V2)` on the file, then the close.
2. It reads the whole DLL and finds the security directory itself.
3. `CryptQueryObject(CERT_QUERY_OBJECT_BLOB, {11416, bCertificate},
   CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED, CERT_QUERY_FORMAT_FLAG_BINARY, 0,
   NULL, NULL, NULL, &store, &msg, NULL)`. The size is the directory entry's,
   padding included; the DER is 11408 bytes.
4. `CryptMsgGetParam` for `CMSG_SIGNER_COUNT_PARAM`, then
   `CMSG_SIGNER_INFO_PARAM` (size, then data).
5. `CertFindCertificateInStore(CERT_FIND_SUBJECT_CERT)` with the signer's
   issuer and serial.
6. `CryptMsgControl(msg, 0, CMSG_CTRL_VERIFY_SIGNATURE_EX, para)`. The trace
   does not show the signer type; Wine imports the certificate's public key
   info, which fits `CMSG_VERIFY_SIGNER_CERT` or `_PUBKEY`.
7. `CryptMsgGetParam(CMSG_CONTENT_PARAM)`, size then data (78 bytes, the
   whole `SpcIndirectDataContent`).
8. `CryptDecodeObjectEx(X509 | PKCS7, SPC_INDIRECT_DATA_OBJID, content, 78,
   CRYPT_DECODE_ALLOC_FLAG, NULL, &p, &cb)`.
9. `CryptMsgClose`, `CertCloseStore`. Later it runs
   `CryptQueryObject(CERT_QUERY_OBJECT_FILE, 0x500)` on the same file and
   reads the signer's `CertGetNameStringW(CERT_NAME_SIMPLE_DISPLAY_TYPE)`
   ("Valve Corp.").

The game never calls `CryptHashCertificate2` in the trace, and every
`CertFindExtension` call there comes from inside Wine. They are exported and
implemented because the game resolves them by name and would fail if they
were missing.

## The rules

Learn's documented rules are followed. Everything marked "inferred" below
is minwine's reading, with no native run behind it yet. Each is also
labelled in the code.

1. **`CryptQueryObject`.**
   - Learn:
     - `CERT_QUERY_OBJECT_BLOB` reads the `CRYPT_DATA_BLOB` at `pvObject`.
     - `CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED` matches a SignedData and
       reports `CERT_QUERY_CONTENT_PKCS7_SIGNED` (8).
     - With both content flags, a PE's embedded signature comes first, so a
       file keeps D739's `CERT_QUERY_CONTENT_PKCS7_SIGNED_EMBED`.
   - Inferred:
     - Bytes after the `ContentInfo` are ignored. This was already D954's
       rule for a `WIN_CERTIFICATE`'s padding, and the game depends on it.
     - A blob with a NULL `pbData` and a nonzero size is `E_INVALIDARG`.
     - A blob larger than 1 GiB is `ERROR_NOT_ENOUGH_MEMORY`.
     - Content that does not match is `CRYPT_E_NO_MATCH`, or
       `ERROR_NOT_SUPPORTED` when the flags also ask for types minwine does
       not recognise (D739's rule).
2. **`CryptMsgGetParam`.**
   - Learn: `CMSG_CONTENT_PARAM` gives the inner content. For a type other
     than data it is "the encoded BLOB that requires further decoding": the
     whole `SpcIndirectDataContent` TLV, as D954 rule 4 already gave
     `CryptVerifyMessageSignature`. `CMSG_INNER_CONTENT_TYPE_PARAM` gives the
     dotted OID with its NUL.
3. **`CryptMsgControl`.**
   - Learn:
     - `CMSG_CTRL_VERIFY_SIGNATURE`: `pvCtrlPara` is the signer's
       `CERT_INFO`. Its issuer and serial pick the signer, and none is
       `CRYPT_E_SIGNER_NOT_FOUND`. The serial is little-endian in
       `CERT_INFO`, and minwine compares it as an integer (D739 §3).
     - `CMSG_CTRL_VERIFY_SIGNATURE_EX`: signer `dwSignerIndex`, checked with
       `CMSG_VERIFY_SIGNER_PUBKEY` (a `CERT_PUBLIC_KEY_INFO`), `_CERT` (the
       context's `SubjectPublicKeyInfo`) or `_CHAIN` (the first element's
       certificate of the first simple chain). `hCryptProv` is not used.
     - The check is the one `CryptVerifyMessageSignature` makes (D954): the
       message-digest attribute, then the signature over the attributes,
       or over the content when there are none. A failure is the signature's
       status (`NTE_BAD_SIGNATURE`, `CRYPT_E_HASH_VALUE`); a key kind minwine
       does not verify with is `NTE_BAD_ALGID`.
     - `dwFlags` is ignored, since Learn uses it only for decryption.
   - Inferred:
     - A NULL `pvCtrlPara`, or a `cbSize` short of the 32-byte structure, is
       `E_INVALIDARG`.
     - An index past the last signer is `CRYPT_E_INVALID_INDEX`.
     - An unknown signer type, or a NULL or empty signer, is `E_INVALIDARG`.
     - A control type `wincrypt.h` does not name is `CRYPT_E_CONTROL_TYPE`.
       Learn lists the error; minwine infers when it applies.
     - A dead handle is `E_INVALIDARG`, and a message before its final
       update is `CRYPT_E_STREAM_MSG_NOT_READY`, as `CryptMsgGetParam`'s are
       (D1015).
   - Limit `crypt32-msg-control`: `CMSG_VERIFY_SIGNER_NULL` and the other
     named control types (decryption, adding and deleting signers,
     certificates, CRLs, attributes) are `ERROR_NOT_SUPPORTED` with a log
     line.
4. **`CryptDecodeObject(Ex)`.**
   - `SPC_INDIRECT_DATA_OBJID` and `SPC_INDIRECT_DATA_CONTENT_STRUCT` (2003)
     decode to a `SIP_INDIRECT_DATA` (`mssip.h`, 64 bytes): `Data`'s OID and
     the value's whole encoding, `DigestAlgorithm`, and `Digest`.
   - Windows' crypt32 reaches wintrust's decoder through the OID function
     registry. minwine's decodes it itself, since there is no OID function
     registry yet.
   - The structure is laid out for the address it is written at, followed
     by what it points to (`certs::layout`, as D739's blocks). With
     `CRYPT_DECODE_ALLOC_FLAG` that address is the allocated block.
   - Inferred: the order and the 8-byte alignment of the parts after the
     structure, and `CRYPT_E_ASN1_BADTAG` for a malformed encoding.
5. **`CertFindExtension`.**
   - Learn: returns the first `CERT_EXTENSION` of the array whose OID string
     equals `pszObjId`, else NULL.
   - Inferred: the last error is left as it was, since Learn names no
     error, and a NULL `pszObjId` or array matches nothing.
6. **`CryptHashCertificate2`.**
   - Learn: hashes the bytes with the CNG algorithm named, through
     bcrypt.dll (`BCryptOpenAlgorithmProvider`, `HashDigestLength`,
     `BCryptHash`). Learn says the errors are bcrypt's.
   - Inferred:
     - bcrypt's `NTSTATUS` is passed through as the last error.
     - The size protocol: a NULL `pcbComputedHash` is `E_INVALIDARG`, a
       NULL `pbComputedHash` gives the size, and a short buffer is
       `ERROR_MORE_DATA` with the size. Learn says only that the count is
       in and out.
     - `dwFlags` and `pvReserved` are ignored.

## Consequences

- `certs` gains:
  - `PublicKey::from_parts` and `crypto::verify_key`: a key from a
    `CERT_PUBLIC_KEY_INFO`'s parts;
  - `trust::check_signer_key` and `Message::verify_key`;
  - `message::content_of`, `signer_index` and `key_of_info`;
  - `IndirectData::data_value`;
  - `layout`'s `SipIndirectData` and `CmsgCtrlVerifySignatureExPara`
    writers.

  `check_signer` and `verify_data` now delegate to the key-based functions,
  so wintrust's checks do not change.
- The guest case `m11_authenticode_blob` (`oracle = no`) runs the game's
  walk on `t46_trust`'s signed image. Its `valid.bin` is checked byte for
  byte by `cargo test -p certs fixtures`.
- In the headless run `r22` (`target/hog-work/runs/`), the game makes the
  whole sequence above with every call succeeding, loads
  `steam_api64.dll` and reaches the Steam client. It then stops with
  "Unable to initialize SteamAPI", after `SteamUtils011`, which is not
  bridged yet (D787). That is outside crypt32.
- Not done: detached content for `CryptMsgControl` (D1015's
  `crypt32-msg-decode` limit already refuses detached messages); the
  OID function registry (`CryptGetOIDFunctionAddress`); and a native run of
  the case.
