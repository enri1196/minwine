# D739. M9 Task 46 step 3: crypt32's signed-message subset and wintrust's Authenticode verification (amends D735)

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** D863, D1012, D1015, D1027, D1207, D1362, D1417, D1631, D1635
- **Superseded by:** —

**Decision.** crypt32.dll and wintrust.dll become guest DLLs and leave
D735's absent list. crypt32 exports exactly the ten functions SumatraPDF
3.6.1 and Notepad++ 8.9.9 import: `CryptQueryObject`,
`CertFindCertificateInStore`, `CertFreeCertificateContext`,
`CertCloseStore`, `CertGetNameStringA`, `CertGetNameStringW`,
`CertNameToStrW`, `CertGetCertificateContextProperty`, `CryptMsgGetParam`
and `CryptMsgClose`. wintrust exports `WinVerifyTrust`. Both parse the
file's PKCS #7 data for real, and `WinVerifyTrust` verifies the
Authenticode signature for real: the PE digest, the signer, the chain to a
trusted root, the code-signing usage and the time, the countersignature's
time included. Nothing is answered without being computed. Decided by the
user on 2026-12-07 ("a minimal real subset" for crypt32, "real Authenticode
verification" for wintrust). The trust store, the revocation rule and the
dependencies below are this entry's choices, made with a recommendation as
the user asked; they are marked as such.

Sources. "doc" means a Microsoft Learn page (retrieved 2026-12-07 from
`MicrosoftDocs/sdk-api` and `MicrosoftDocs/win32`: the page of each
function named, `WINTRUST_DATA`, `WINTRUST_FILE_INFO`, `CertStrToName`'s
X.500 key table, and "Example C Program: Verifying the Signature of a PE
File"). "spec" means Microsoft's "Windows Authenticode Portable Executable
Signature Format" and RFC 3161 / PKCS #7 / PKCS #9. "inferred" means a
reading of how Windows behaves that no native run has shown, kept as
minwine's choice until a run checks it. No Wine or ReactOS code was read.
No native run was made (none is authorised for this step).

## 1. Why the programs call these functions

**Notepad++ 8.9.9** (`PowerEditor/src/MISC/Common/verifySignedfile.cpp`,
tag v8.9.9). `SecurityGuard::checkModule` runs in release builds with
`_securityMode == sm_certif`, so it calls `verifySignedBinary`:
1. `WinVerifyTrust(NULL, WINTRUST_ACTION_GENERIC_VERIFY_V2, &data)` with
   `WTD_UI_NONE`, `WTD_CHOICE_FILE` (a `WINTRUST_FILE_INFO` with the path
   only), `WTD_STATEACTION_VERIFY`, `fdwRevocationChecks =
   WTD_REVOKE_NONE` (`_doCheckRevocation` is false) and `dwProvFlags =
   WTD_CACHE_ONLY_URL_RETRIEVAL`; then the same call with
   `WTD_STATEACTION_CLOSE`. Any nonzero result fails the check.
2. Then `CryptQueryObject(CERT_QUERY_OBJECT_FILE, path,
   CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED, CERT_QUERY_FORMAT_FLAG_BINARY,
   0, ...)`, `CryptMsgGetParam(CMSG_SIGNER_INFO_PARAM, 0)` twice (size,
   then data), `CertFindCertificateInStore(CERT_FIND_SUBJECT_CERT)` with
   the signer's issuer and serial number, `CertNameToStrW(X509_ASN_ENCODING,
   subject, CERT_X500_NAME_STR)`, `CertGetCertificateContextProperty(
   CERT_KEY_IDENTIFIER_PROP_ID)` and `CertGetNameStringW(
   CERT_NAME_SIMPLE_DISPLAY_TYPE)`, and compares them with its constants:
   display name `NOTEPAD++`, subject `C=FR, S=Île-de-France, L=Paris,
   O="NOTEPAD++", CN="NOTEPAD++", E=don.h@free.fr`, key id
   `CC0D94922CDA3A18A7D286138525AF9C3942E9E7`.

Where: at every start, on `updater\gup.exe` (`winmain.cpp`): a failure
only means the auto-updater is not launched, and a line "VerifyComponent:
trust verification failed" is appended to
`%LOCALAPPDATA%\Notepad++\log\nppComponentCertErrors.log` (written
whatever `doLogCertifError` says). In Plugins Admin (`pluginsAdmin.cpp`)
on `plugins\Config\nppPluginList.dll` and `gup.exe`: a failure hides the
plugin list. Under minwine without wintrust the process ended at the
first call (D738).

**SumatraPDF 3.6.1** (`src/utils/WinUtil.cpp`, tag 3.6.1rel).
`GetExecutableSignerTemp` makes the same calls up to
`CertGetNameStringA(CERT_NAME_SIMPLE_DISPLAY_TYPE)`, without wintrust,
and returns the signer's name or NULL. It runs at start-up:
`InstallCrashHandler` → `BuildSystemInfo` → `GetProgramInfo`, for the
"Signer:" line of a crash report; NULL prints "(not signed)". Its
`IsPEFileSigned` (wintrust) is not linked into the 3.6.1 build (the
executable imports no wintrust).

The signatures: Notepad++'s files are RSA/SHA-256 signed by "NOTEPAD++"
under GlobalSign GCC R45 CodeSigning CA 2020, timestamped (RFC 3161,
SHA-384) by GlobalSign's TSA under GlobalSign Timestamping Root R45 (its
certificate cross-signed by GlobalSign Root R6 in the message).
SumatraPDF's is RSA/SHA-256 signed by "Krzysztof Kowalczyk" under Certum
Code Signing 2021 CA, anchored at Certum Trusted Network CA 2, timestamped
(RFC 3161, SHA-384) under Certum Timestamping 2021 CA, whose message
carries Certum Trusted Network CA 2 cross-signed by Certum Trusted Network
CA. The leaves expire on 2028-10-09 (Notepad++) and 2026-12-31
(SumatraPDF); with the timestamps they stay valid after that.

## 2. Structure

- **`crates/certs`** (new, `no_std`, no `alloc`): DER reading, X.509
  certificates, names to strings, the PKCS #7 SignedData and its signer,
  the Authenticode PE digest, timestamps, chain building and the
  `WinVerifyTrust` verdict, the pinned roots, and the byte layouts that
  crypt32 hands out (`CERT_CONTEXT` with its `CERT_INFO`,
  `CMSG_SIGNER_INFO`), written for a given guest address into a caller's
  buffer. Host-tested.
- **Hashes and signatures go through bcrypt.dll** (`BCryptCreateHash`/
  `HashData`/`FinishHash` on the hash algorithms' pseudo-handles,
  `BCryptImportKeyPair` with `BCRYPT_RSAPUBLIC_BLOB` on
  `BCRYPT_RSA_ALG_HANDLE` or `BCRYPT_ECCPUBLIC_BLOB` on
  `BCRYPT_ECDSA_ALG_HANDLE`, the curve from the blob's magic,
  `BCryptVerifySignature` with PKCS #1 v1.5 padding), as Windows' crypt32
  and wintrust use CNG (inferred). The blobs are built by
  `certs::bcrypt`, the calls are the DLLs'. `crates/certs` takes them through a `Crypto` trait;
  crypt32 and wintrust implement it over their bcrypt imports, and the
  host tests over the same RustCrypto crates that `crates/cng` (and so
  bcrypt.dll) is built on. So neither DLL needs a global allocator: both
  install `explicit_allocators_only!` (D682 item 3 unchanged); their own
  state is `Box`/`Vec` over `ProcessHeap`.
- **crypt32.dll** at `0x3FF8_2300_0000`, importing ntdll, kernelbase and
  bcrypt; **wintrust.dll** at `0x3FF8_2400_0000`, importing ntdll,
  kernelbase and bcrypt. Windows' wintrust imports crypt32 (inferred);
  minwine's links `crates/certs` instead, since crypt32 exports only the
  ten functions.
- Files are read whole through kernelbase (`CreateFileW` with
  `GENERIC_READ` and `FILE_SHARE_READ`, inferred, `GetFileSizeEx`,
  `ReadFile`); at most 1 GiB (larger: `ERROR_NOT_ENOUGH_MEMORY`, `limit
  wintrust-file-size`).

## 3. crypt32's rules

Encodings: every call accepts `X509_ASN_ENCODING | PKCS_7_ASN_ENCODING`
or either half where the doc says the other is ignored. DER is read
strictly (definite, minimal lengths); a BER-only encoding fails as a
malformed one (`CRYPT_E_ASN1_BADTAG`, `limit crypt32-ber`). Windows
decodes BER (inferred).

- **`CryptQueryObject`**: `CERT_QUERY_OBJECT_FILE` with
  `CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED` and a format set that
  includes `CERT_QUERY_FORMAT_FLAG_BINARY`. The file must be a PE (PE32
  or PE32+) whose security directory holds a `WIN_CERTIFICATE` of
  revision 0x0200 and type `WIN_CERT_TYPE_PKCS_SIGNED_DATA`; its content
  must be a PKCS #7 SignedData. Results: encoding
  `X509_ASN_ENCODING | PKCS_7_ASN_ENCODING`, content type
  `CERT_QUERY_CONTENT_PKCS7_SIGNED_EMBED` (10), format
  `CERT_QUERY_FORMAT_BINARY` (1), a store holding the message's
  certificates, the message, and `*ppvContext` untouched (doc: only for
  certificate, CRL and CTL contents). Each output pointer may be NULL;
  the store and the message are made only when asked for. A file that is
  not such a PE, or a PE with no signature, fails with `CRYPT_E_NO_MATCH`
  (inferred: the "no match among the expected types" error); a malformed
  SignedData with `CRYPT_E_ASN1_BADTAG` (inferred); an open failure with
  the open's error. `dwFlags` must be 0 (doc: reserved), else
  `E_INVALIDARG` (inferred); a NULL path, or an object type other than
  file and blob, `E_INVALIDARG` (inferred).
  Not supported (`limit crypt32-query`): `CERT_QUERY_OBJECT_BLOB`, and
  every content type but the embedded one. When the flags ask for others
  as well and the embedded check does not match, the call fails with
  `ERROR_NOT_SUPPORTED`, so a certificate file or a `.p7b` is never
  reported as "no match" (Windows would recognise it).
- **`CryptMsgGetParam(hMsg, type, index, pvData, pcbData)`**:
  `CMSG_TYPE_PARAM` (1: `CMSG_SIGNED`), `CMSG_SIGNER_COUNT_PARAM` (5),
  `CMSG_SIGNER_INFO_PARAM` (6), `CMSG_CERT_COUNT_PARAM` (11) and
  `CMSG_CERT_PARAM` (12: the certificate's encoding). The usual size
  protocol (doc): NULL `pvData` gives the size and TRUE; a short buffer
  gives the size, `ERROR_MORE_DATA` and FALSE. An index past the signers
  or certificates fails with `CRYPT_E_INVALID_INDEX` (doc); a handle that
  is not a live message with `E_INVALIDARG` (inferred); other parameter
  types with `ERROR_NOT_SUPPORTED` (`limit crypt32-msg-params`).
  `CMSG_SIGNER_INFO` (136 bytes on x64) is followed in the same buffer by
  what it points to, each part 8-aligned: the issuer name and the
  attribute values as their DER encodings, the serial number
  little-endian (doc: `CRYPT_INTEGER_BLOB`), the algorithm OIDs as
  NUL-terminated dotted strings with their parameters' DER, the signature
  bytes, and the authenticated and unauthenticated attributes as
  `CRYPT_ATTRIBUTE` arrays. That Windows packs them in this order, and
  the exact size it reports, are inferred.
- **`CertFindCertificateInStore`**: `CERT_FIND_ANY` and
  `CERT_FIND_SUBJECT_CERT` (issuer name bytes and serial number of a
  `CERT_INFO`; the serial compared as an integer, leading zero bytes
  ignored, inferred). The search starts after `pPrevCertContext`, which
  is always freed (doc). Not found: NULL with `CRYPT_E_NOT_FOUND` (doc);
  a previous context of another store: `E_INVALIDARG` (doc). Other find
  types fail with `ERROR_NOT_SUPPORTED` (`limit crypt32-find`); a bad
  store handle with `E_INVALIDARG` (inferred).
- **The store and its contexts.** A store from `CryptQueryObject` is a
  heap object (`HCERTSTORE` its address). Each certificate's
  `CERT_CONTEXT` is made at the first find and shared after (doc: a find
  returns the store's context with its reference count raised). A
  context is one heap block: `CERT_CONTEXT` (40 bytes), `CERT_INFO` (208
  bytes) filled in full (version, serial little-endian, signature
  algorithm, issuer and subject as name blobs, the validity as
  `FILETIME`s, the public key, the unique ids and every extension), then
  the encoded certificate and the strings it points into. The store lives
  until it is closed and every context reference is freed (doc).
- **`CertFreeCertificateContext`**: lowers the count; NULL is accepted;
  always TRUE (doc). A pointer that is not a live context of a store is
  ignored (inferred).
- **`CertCloseStore(h, flags)`**: TRUE; with
  `CERT_CLOSE_STORE_CHECK_FLAG` and contexts still referenced, FALSE with
  `CRYPT_E_PENDING_CLOSE`, the store closed anyway (doc);
  `CERT_CLOSE_STORE_FORCE_FLAG` frees the contexts too (doc). NULL is
  TRUE (inferred); a handle that is not a live store fails with
  `E_INVALIDARG` (inferred).
- **`CryptMsgClose`**: frees the message; NULL is TRUE (inferred); a
  handle that is not a live message fails with `E_INVALIDARG` (inferred).
- **`CertNameToStrW`**: `CERT_SIMPLE_NAME_STR`, `CERT_OID_NAME_STR` and
  `CERT_X500_NAME_STR` with the doc's flags (`SEMICOLON`, `CRLF`,
  `NO_PLUS`, `NO_QUOTING`, `REVERSE`, `DISABLE_IE4_UTF8`; `COMMA` and
  `ENABLE_PUNYCODE` accepted, the latter converting nothing: `limit
  crypt32-punycode`). Separators, the quoting set, the doubled quote, the
  quoted empty value and the X.500 key table (CN, L, O, OU, E, C, S,
  STREET, T, G, I, SN, DC; anything else `OID.<dotted>`) are the doc's.
  Values: PrintableString, IA5String, NumericString and VisibleString as
  Latin-1, UTF8String, BMPString and UniversalString decoded,
  TeletexString as UTF-8 first and Latin-1 if that fails (doc), OCTET
  STRING and other tags as `#` and the uppercase hex of their encoding,
  never quoted (inferred form). The count includes the NUL; NULL or zero `csz` gives
  the size; a short buffer is filled and NUL-terminated (doc), the count
  then being `csz` (inferred). A malformed name gives the empty string
  (count 1, inferred).
- **`CertGetNameStringW/A`**: all eight types with `CERT_NAME_ISSUER_FLAG`
  and `CERT_NAME_DISABLE_IE4_UTF8_FLAG`, from the subject or issuer name
  and the subject or issuer alternative name extension, as the doc's
  table says; `CERT_NAME_FRIENDLY_DISPLAY_TYPE` is the simple display
  (no friendly-name property can be set). `CERT_NAME_SEARCH_ALL_NAMES_FLAG`
  with the DNS type gives every DNS name (doc). The A form converts the
  W string with the ANSI code page (`WideCharToMultiByte(CP_ACP)`,
  inferred) and counts bytes. Not found: the empty string, count 1 (doc).
- **`CertGetCertificateContextProperty`**: `CERT_KEY_IDENTIFIER_PROP_ID`
  (20: the subject key identifier extension's value, else the SHA-1 of
  the public key's `SubjectPublicKeyInfo` encoding, doc),
  `CERT_SHA1_HASH_PROP_ID` (3), `CERT_MD5_HASH_PROP_ID` (4) and
  `CERT_SHA256_HASH_PROP_ID` (107) of the encoded certificate. Properties
  Windows only holds when they are set (friendly name, key provider and
  the like) are `CRYPT_E_NOT_FOUND` (doc), since no setter exists; the
  other computed properties (`CERT_ACCESS_STATE_PROP_ID`, the signature
  and public-key hashes) fail with `ERROR_NOT_SUPPORTED` (`limit
  crypt32-props`). Same size protocol as above (doc).

## 4. wintrust's `WinVerifyTrust`

**Arguments.** `hWnd` is ignored for UI: minwine shows no trust UI
(`dwUIChoice` other than `WTD_UI_NONE` is accepted and nothing is shown,
`limit wintrust-ui`). The action must be `WINTRUST_ACTION_GENERIC_VERIFY_V2`
(`{00AAC56B-CD44-11d0-8CC2-00C04FC295EE}`), else
`TRUST_E_PROVIDER_UNKNOWN` (doc). `pWVTData` NULL or a `cbStruct` below
the 80 bytes up to `dwUIContext`: `ERROR_INVALID_PARAMETER` as a result
(inferred). `dwUnionChoice` must be `WTD_CHOICE_FILE` with a
`WINTRUST_FILE_INFO` of at least 32 bytes and a path; `hFile` is not
used (the path is opened, `limit wintrust-hfile`) and
`pgKnownSubject` is not used. Catalogs, blobs, signer and certificate
choices answer `ERROR_NOT_SUPPORTED` as a result (`limit
wintrust-choices`).

**State actions** (doc). `WTD_STATEACTION_IGNORE` verifies.
`WTD_STATEACTION_VERIFY` verifies and stores a state handle in
`hWVTStateData`, whatever the verdict (inferred: Windows' state data
exists after a failure too). `WTD_STATEACTION_CLOSE` frees it, sets
`hWVTStateData` to NULL and answers 0; a NULL or unknown handle also
answers 0 (inferred). The auto-cache actions are catalog-only (doc) and
answer `ERROR_NOT_SUPPORTED`.

**Provider flags.** `WTD_HASH_ONLY_FLAG`: the digest and the signer's
signature only, no chain (doc: "only the hash is verified").
`WTD_NO_POLICY_USAGE_FLAG`: no usage check (doc). `WTD_LIFETIME_SIGNING_FLAG`:
the chain at the current time even with a timestamp (doc), as is a leaf
with the lifetime-signing usage (1.3.6.1.4.1.311.10.3.13, inferred).
`WTD_DISABLE_MD2_MD4`: MD2 and MD4 are never supported (below), so it
changes nothing. The other flags change nothing (`WTD_SAFER_FLAG` is "not
supported", doc; `WTD_CACHE_ONLY_URL_RETRIEVAL` is minwine's only mode).

**The verification** (spec, steps in this order):
1. The file is opened and read. An open or read failure: the result is
   `TRUST_E_NOSIGNATURE` with the failure's error as the last error
   (doc: the Learn sample's "unknown error" branch).
2. It must be a PE32 or PE32+ image (DOS and PE signatures, a known
   optional-header magic); else `TRUST_E_NOSIGNATURE` with last error
   `TRUST_E_SUBJECT_FORM_UNKNOWN` (doc: the sample treats that pair as
   "not signed").
3. The security directory must hold a PKCS signed-data
   `WIN_CERTIFICATE` within the file; else `TRUST_E_NOSIGNATURE` with
   last error `TRUST_E_NOSIGNATURE` (doc: the sample's pair). A
   directory that runs past the file, or a blob that is not a SignedData
   with one signer and an `SpcIndirectDataContent` of type
   `SPC_PE_IMAGE_DATA`, gives `TRUST_E_NOSIGNATURE` too (inferred).
4. The PE digest (spec): with the `SpcIndirectDataContent`'s digest
   algorithm, the headers up to `SizeOfHeaders` without the `CheckSum`
   field and the security directory entry, then each section with raw
   data in file order, then the bytes after the last section up to the
   certificate table. Unequal: `TRUST_E_BAD_DIGEST`.
5. The signer: its signed attributes must include the content type
   `SPC_INDIRECT_DATA` and a message digest equal to the digest of the
   content's value bytes (else `CRYPT_E_HASH_VALUE`, inferred); the
   signature over the attributes (their encoding as a SET OF) must verify
   with the signer's certificate, found in the message by issuer and
   serial or by subject key identifier (missing: `TRUST_E_NO_SIGNER_CERT`,
   inferred; wrong: `NTE_BAD_SIGNATURE`, inferred). Digest algorithms:
   MD5, SHA-1, SHA-256, SHA-384, SHA-512; others `NTE_BAD_ALGID` (doc for
   MD2/MD4 with the flag; minwine for every other). Signatures: RSA PKCS
   #1 v1.5 and ECDSA on P-256, P-384 and P-521; RSA-PSS and other keys
   `NTE_BAD_ALGID` (`limit wintrust-algorithms`).
6. The timestamp, if any: an RFC 3161 token (unsigned attribute
   1.3.6.1.4.1.311.3.3.1, a SignedData of a `TSTInfo`) or a PKCS #9
   countersignature (1.2.840.113549.1.9.6). Its imprint or message digest
   must be the digest of the signer's signature bytes, its own signature
   must verify, and its signer's chain must be trusted for time stamping
   (1.3.6.1.5.5.7.3.8) at its own time. A timestamp present but failing
   any of these gives `TRUST_E_TIME_STAMP` (inferred).
7. The signer's chain, at the timestamp's time if there is a valid one,
   else now (doc: timestamped signatures are valid forever unless the
   lifetime flag is set): from the signer's certificate through the
   message's certificates to a trusted root (§5). At each link the
   issuer's name must equal the subject's issuer name, its key must verify
   the certificate's signature, and the subject key identifier must match
   the authority key identifier when both are present; a non-leaf with a
   basic-constraints extension must be a CA within its path length. Every
   path is tried (at most 8 certificates deep and 64 signature checks), and
   a path with no error wins, so a cross-signed certificate in the message
   reaches the root that suits the usage (SumatraPDF's timestamp needs
   this). If none, the best path is the one that gets furthest (a bad
   signature is worst, then no issuer, then an untrusted root, then time
   or constraints, then usage; fewer problems break a tie), and its first
   error in this order is the result (inferred, from the chain status
   bits' meaning): `TRUST_E_CERT_SIGNATURE`, `CERT_E_UNTRUSTEDROOT` (a
   self-signed certificate that is not trusted), `CERT_E_EXPIRED`
   (outside its validity at the time), `CERT_E_WRONG_USAGE`,
   `CERT_E_CHAINING` (no issuer found), `TRUST_E_BASIC_CONSTRAINTS`.
   The usage: code signing (1.3.6.1.5.5.7.3.3) must be in every
   certificate's extended key usage extension that has one and in the
   root's trusted usages.
8. Revocation, §6.

The result is also the thread's last error, 0 on success (inferred,
except the pairs of steps 1 to 3). Not checked: certificate policies,
name constraints, unknown critical extensions, key usage bits (`limit
wintrust-chain-checks`), the `EnableCertPaddingCheck` padding rule (off by
default, doc) and nested (dual) signatures: only the first signer is
verified, as Windows' default (inferred).

## 5. The trust store (minwine's choice, recommended)

Windows trusts its root store: the Microsoft Trusted Root Program's
certificates (delivered through `authroot.stl` and downloaded as needed,
each with the usages Microsoft allows it) plus the machine's and the
user's own root stores. The host's `ca-certificates` bundle is a TLS
store: on this host it has none of the code-signing trust bits
(`objsign-ca-bundle.pem` is empty) and lacks GlobalSign Code Signing
Root R45, which anchors Notepad++'s signature.

minwine's store is two parts:
- **Pinned roots** in the repository, `crates/certs/roots/`: the public
  root certificates that anchor the selected programs' signatures, as
  Microsoft distributes them (`ctldl.windowsupdate.com`'s
  `msdownload/update/v3/static/trustedr/en/<SHA-1>.crt`), each with the
  usages Microsoft's `authroot.stl` gives it (the CTL entry's
  `CERT_ENHKEY_USAGE_PROP_ID`). The CTL used was downloaded on
  2026-12-07 (`authrootstl.cab` SHA-256
  `4d388bef75f08c984ced335976f7549936c82335e5071c1067092d9028bec81e`,
  `authroot.stl` SHA-256
  `8944b786cafe3ce419d86d1e4f9b855104aa8ae159d990406adc517a6e2a0e32`);
  each certificate's SHA-256 equals the CTL's
  1.3.6.1.4.1.311.10.11.98 value for it. `crates/certs/roots/README.md`
  lists them with their hashes, and a host test checks the files
  against it:

  | root | SHA-1 | usages (CTL) | anchors |
  |---|---|---|---|
  | GlobalSign Code Signing Root R45 | `4efc3146…94c84b8` | code signing | Notepad++ signer |
  | GlobalSign Timestamping Root R45 | `139b1c71…f9d45d` | time stamping | Notepad++ timestamp |
  | Certum Trusted Network CA 2 | `d3dd483e…dc3092` | client auth, code signing, e-mail, server auth | SumatraPDF signer |
  | Certum Trusted Network CA | `07e032e0…0f069e` | client and server auth, code signing, e-mail, EFS, IPsec tunnel and user, time stamping | SumatraPDF timestamp |

  A program anchored at another root gets `CERT_E_UNTRUSTEDROOT` until a
  decision adds that root. GlobalSign Root R6 (in Notepad++'s timestamp
  message) is not pinned: the CTL restricts its code-signing use by
  issue date (its 1.3.6.1.4.1.311.10.11.126/127 attributes), which
  minwine does not model, and the Timestamping Root R45 already anchors
  that chain.
- **The machine's root store**, `HKLM\SOFTWARE\Microsoft\SystemCertificates\ROOT\Certificates\<SHA-1>`
  (doc: "System Store Locations" puts `CERT_SYSTEM_STORE_LOCAL_MACHINE`
  under `HKLM\Software\Microsoft\SystemCertificates`), read at each
  verification: each subkey's `Blob` value is a serialized certificate
  element, a sequence of `{property id, 1, length, bytes}` records whose
  `CERT_CERT_PROP_ID` (32) record is the certificate (inferred format);
  a `CERT_ENHKEY_USAGE_PROP_ID` (9) record restricts its usages. This is
  how an administrator adds a root on Windows, and how the guest case
  `t46_trust` trusts its test root. The user's `Root` store, `AuthRoot`
  and the `Disallowed` store are not read (`limit wintrust-stores`).

Rejected: the host's store alone (no code-signing trust, no GlobalSign
Code Signing Root R45, and every TLS root would become a code-signing
root, unlike Windows); the host's store and the pinned list together
(the same objection for the host part). The whole `authroot.stl` set
(545 entries) would match Windows more closely; it is left for a later
decision when a program needs a root outside the pinned four.

## 6. Revocation (minwine's choice)

minwine keeps no CRL or OCSP cache and fetches nothing during
verification. So every revocation status is "unknown, offline". Windows'
Software Publishing policy flags accept an offline status for individual
and commercial publishers (`WTPF_OFFLINEOK_IND`, `WTPF_OFFLINEOK_COM`,
`WTPF_OFFLINEOKNBU_IND`, `WTPF_OFFLINEOKNBU_COM`, and
`WTPF_IGNOREREVOCATIONONTS`, which are set in the default policy state
0x23C00; inferred: that value is the documented flags' default seen on
installations, not read from a native run). minwine follows that
default: `WTD_REVOKE_NONE` checks nothing, and `WTD_REVOKE_WHOLECHAIN`
or the `WTD_REVOCATION_CHECK_*` provider flags give the same result as
`WTD_REVOKE_NONE`, the revocation status being offline and accepted. The
policy state value in the registry is not read (`limit
wintrust-policy-state`): with offline revocation refused by policy,
Windows would answer `CERT_E_REVOCATION_FAILURE` where minwine answers
by the rest of the verification.

## 7. Dependencies

`crates/certs` uses `der` 0.8.3 (no features) for DER headers and
lengths, and `const-oid` 0.10.3 for object identifiers and their dotted
form (times are read by `crates/certs`: `der`'s `GeneralizedTime` refuses
the fractional seconds RFC 3161's `genTime` may carry); both are RustCrypto crates already in both lockfiles
(through `rsa`, `ecdsa` and `spki`), now direct, at their newest
versions. It uses the repository's `pe-core` for the PE headers and
`nt-types` for the structures. Its tests use the workspace's `sha1`,
`sha2`, `md-5`, `rsa`, `crypto-bigint`, `p256` and `p384`
(dev-dependencies, already pinned) to make test keys, certificates, timestamps and signed images.
`x509-cert` 0.3.1 and `cms` 0.3.0-rc.2 were considered: their owned
types allocate through `Global`, which would need a global allocator in
both DLLs against D682 item 3, and their re-encoding of the signed
attributes and the to-be-signed certificate is not the bytes Windows
verifies; the raw spans `crates/certs` keeps are. `docs/dependencies.md`
records the two crates.

## 8. Ledger, lists and status

- `docs/absent-dlls.txt` loses crypt32.dll and wintrust.dll (this entry
  amends D735's list). `docs/known-dlls.txt` (D54) keeps crypt32.dll, as
  it keeps the other DLLs minwine has since implemented (advapi32, bcrypt,
  gdi32 and more): its rule only applies when the file is missing.
- `api/scope.txt`: `plan crypt32.dll <the ten> M9`, `plan wintrust.dll
  WinVerifyTrust M9`, the rest of both DLLs `later`.
- `docs/m9-scope-rules.tsv`: the `absent-crypt32` and `absent-wintrust`
  rules give way to `t46-crypt32` and `t46-wintrust` (owner T46, family
  `target-blockers`) for the exported names, and `post-crypt32` and
  `post-wintrust` (POST, family `absent-dll`) for the rest.
- `api/status.txt`: each export `partial`, with its limits named.

## What this rules out

Answers that are not computed from the file (no "signed" without a
verified signature, no names from anywhere but the certificate). Network
access during verification. Trusting the host's TLS store for code
signing. A global allocator in crypt32 or wintrust. The rest of crypt32
(stores from the system, encoding, decoding, chain engine exports) and of
wintrust until a program reaches it and a decision moves it.
