# D747. M9 Task 46 follow-up: CryptoAPI hashing, MD5, SHA-1 and SHA-256 over verification contexts (amends D179, D738)

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** D1309
- **Superseded by:** —

**Decision.** advapi32 exports the legacy CryptoAPI's hashing for three
algorithms: `CryptCreateHash`, `CryptHashData`, `CryptGetHashParam`
(`HP_ALGID`, `HP_HASHSIZE`, `HP_HASHVAL`) and `CryptDestroyHash`, for
`CALG_MD5` and `CALG_SHA1` on a context of either provider type D738
opens, and `CALG_SHA_256` on a `PROV_RSA_AES` context only. The digests
come from `crates/cng`'s RustCrypto hashes (`md-5`, `sha1`, `sha2`, the
crates bcrypt's hashes use, D579). Every other algorithm, every keyed
hash and every other parameter is refused with the error Learn names,
never faked. Decided by the user on 2026-12-07: CryptoAPI hashing moves
into M9 for MD5, SHA-1 and SHA-256, for what SumatraPDF 3.6.1 reaches
(`CalcMD5Digest`, the thumbnail file's name) and what Notepad++ 8.9.9
imports, then the fix-and-rerun loop on SumatraPDF's `gui` run. This
amends D738 (item 6: "hashing stays M11"; "What this rules out":
"CryptoAPI hashing (M11)") and D179 (the busybox row's "crypto hashing is
M11 if the owner is revised").

Sources. "doc" is a Microsoft Learn page, retrieved 2026-12-07:
`CryptCreateHash`, `CryptHashData`, `CryptGetHashParam`,
`CryptDestroyHash`, `CryptDuplicateHash`, `ALG_ID`, "Microsoft Base
Cryptographic Provider", "Base Provider Algorithms", "Microsoft AES
Cryptographic Provider" and "AES Provider Algorithms". "inferred" is
minwine's choice where Learn is silent and no native run has shown
Windows' answer, kept until a run checks it. No Wine or ReactOS code was
read. No native run was made (none is authorised).

## 1. Which functions

Read from the two programs' import tables (`x86_64-w64-mingw32-objdump
-p` of the pinned executables): SumatraPDF 3.6.1 and Notepad++ 8.9.9 each
import, from advapi32, `CryptAcquireContextW`, `CryptCreateHash`,
`CryptHashData`, `CryptGetHashParam`, `CryptDestroyHash` and
`CryptReleaseContext`, and nothing else of the CryptoAPI's hashing.
Neither imports `CryptDuplicateHash`, `CryptSetHashParam`,
`CryptHashSessionKey`, `CryptImportKey`, `CryptSignHash` or
`CryptVerifySignature`, so none of those is exported (D54: a lookup
fails, D745 names it).

## 2. Which algorithm on which context

Learn's provider pages list the hashes each Microsoft provider supports
(doc):

| Provider (type) | Hash algorithms Learn lists |
|---|---|
| Base, Strong, Enhanced (`PROV_RSA_FULL`, 1) | `CALG_MD2`, `CALG_MD5`, `CALG_SHA`/`CALG_SHA1`, `CALG_MAC`, `CALG_HMAC`, `CALG_SSL3_SHAMD5` |
| Enhanced RSA and AES (`PROV_RSA_AES`, 24) | the same, and `CALG_SHA_256`, `CALG_SHA_384`, `CALG_SHA_512` |

`ALG_ID` (doc): `CALG_SHA_256` "is supported by Microsoft Enhanced RSA
and AES Cryptographic Provider". So:

- `CALG_MD5` (0x8003) and `CALG_SHA1` (0x8004, which is also `CALG_SHA`)
  are accepted on every context; `CALG_SHA_256` (0x800C) only on a
  `PROV_RSA_AES` one. On a `PROV_RSA_FULL` context it fails with
  `NTE_BAD_ALGID` (doc: "an algorithm that this CSP does not support").
  A context's type is the one `CryptAcquireContext` was given (D738),
  whichever provider name went with it.
- `CALG_MD2`, `CALG_MD4` (not in either provider's list), `CALG_SHA_384`,
  `CALG_SHA_512`, `CALG_SSL3_SHAMD5` and every other `ALG_ID` fail with
  `NTE_BAD_ALGID`. For `CALG_MD2`, `CALG_SSL3_SHAMD5` and the AES
  provider's `CALG_SHA_384` and `CALG_SHA_512` that is not Windows'
  answer: Windows hashes them. They are minwine's limit, `limit
  crypt-hash-algs`, and the user's call to widen.
- `CALG_HMAC` (0x8009) and `CALG_MAC` (0x8005) are keyed. minwine's
  CryptoAPI has no keys (no `CryptImportKey`, `CryptGenKey` or
  `CryptDeriveKey`), so every `hKey` names no valid key and they fail with
  `NTE_BAD_KEY` (doc: "the hKey parameter is either zero or it specifies a
  key handle that is not valid"). On Windows a valid block-cipher key
  makes them work: `limit crypt-keyed-hash`.
- A nonzero `hKey` with an unkeyed algorithm (Learn: "must be set to
  zero") fails with `NTE_BAD_KEY` (inferred: the error).

## 3. `CryptCreateHash(hProv, Algid, hKey, dwFlags, phHash)`

Checked in this order (the order is inferred):

1. `phHash` NULL: `ERROR_INVALID_PARAMETER` (doc's table: "most often a
   pointer that is not valid").
2. `hProv` not a live context: `NTE_BAD_UID`, as D738's
   `CryptGenRandom` (inferred; `CryptCreateHash`'s own table names
   `ERROR_INVALID_HANDLE` for "a handle that is not valid" but has no
   context error, and `NTE_BAD_UID` is the CryptoAPI's error for a context
   that "cannot be found" on the other hash pages).
3. `dwFlags` nonzero: `NTE_BAD_FLAGS` (doc: "The dwFlags parameter is
   nonzero"; `CRYPT_SECRETDIGEST` "is not used", so it fails too).
4. The algorithm and key, §2.
5. More than 1024 hash objects alive in the process: `NTE_NO_MEMORY`
   (doc's error; the number is inferred, as D738's 1024 contexts).

On success `*phHash` is a handle that is a number (`0x4348_0000` plus 16
per slot), never a pointer, and the hash is empty.

## 4. `CryptHashData(hHash, pbData, dwDataLen, dwFlags)`

- A handle that is not a live hash: `NTE_BAD_HASH` (doc).
- The hash's context released (§7): `NTE_BAD_UID` (doc: "The CSP context
  that was specified when the hash object was created cannot be found").
- `dwFlags` other than 0 or `CRYPT_USERDATA` (1): `NTE_BAD_FLAGS` (doc).
  `CRYPT_USERDATA` is ignored, the data hashed as without it (doc: "All
  Microsoft Cryptographic Providers ignore this parameter").
- A finished hash (§5): `NTE_BAD_HASH_STATE` (doc).
- Otherwise the `dwDataLen` bytes are added, in 1 KiB pieces copied from
  the guest; `dwDataLen` 0 adds nothing and reads nothing (inferred). A
  bad `pbData` faults as any guest pointer (inferred). Calls add up:
  hashing in pieces gives the one-shot digest (doc: "can be called
  multiple times to compute the hash of long or discontinuous data
  streams").

## 5. `CryptGetHashParam(hHash, dwParam, pbData, pdwDataLen, dwFlags)`

- `pdwDataLen` NULL: `ERROR_INVALID_PARAMETER` (doc's table; that it is
  checked first is inferred).
- Then `NTE_BAD_HASH` and `NTE_BAD_UID` as §4, then `dwFlags` nonzero
  `NTE_BAD_FLAGS` (doc), then a `dwParam` other than the three
  `NTE_BAD_TYPE` (doc: "an unknown value number"; `HP_HMAC_INFO` and the
  TLS1PRF parameters, which only `CryptSetHashParam` takes, included).
- `HP_ALGID` (1): the `ALG_ID` given at creation, a DWORD (doc).
  `HP_HASHSIZE` (4): the digest's length, a DWORD: 16, 20 or 32 (doc).
  `HP_HASHVAL` (2): the digest (doc).
- The buffer rule (doc): with `pbData` NULL, `*pdwDataLen` is set to the
  value's length and the call succeeds; with a buffer smaller than the
  value, `*pdwDataLen` is set to the length and the call fails with
  `ERROR_MORE_DATA`, nothing written; otherwise the value is copied and
  `*pdwDataLen` set to its length.
- `HP_HASHVAL` finishes the hash (doc: "completes the hash. After
  CryptGetHashParam has been called, no more data can be added"): every
  `HP_HASHVAL` call that gets past the checks above finishes it, a size
  query and an `ERROR_MORE_DATA` answer included (inferred), and later
  calls return the same value (inferred). `HP_ALGID` and `HP_HASHSIZE`
  do not finish it (inferred).

## 6. `CryptDestroyHash(hHash)`

A handle that is not a live hash: `NTE_BAD_HASH` (doc). Otherwise the
hash object is freed and the handle is dead (doc); a finished value is
overwritten with zeros first (doc: "many CSPs overwrite the memory"). A
hash whose context was released is freed and the call succeeds
(inferred: nothing of the context is needed to free it).

## 7. Releasing the context

Learn says every hash must be destroyed before its context is released
(`CryptDestroyHash`'s remarks) and names `NTE_BAD_UID` for a context that
"cannot be found". `CryptReleaseContext` (D738) therefore marks the
context's live hashes as orphaned: `CryptHashData` and
`CryptGetHashParam` on them fail with `NTE_BAD_UID`, and
`CryptDestroyHash` frees them (§6). Whether Windows' provider keeps such a
hash working is not shown by any native run (inferred). A context's slot
reused by a later `CryptAcquireContext` does not revive an orphaned hash.

## 8. Ledger and tests

The `t46-capi` rule of `docs/m9-scope-rules.tsv` gains the four functions
(owner T46, family `target-blockers`, `M9-bounded` as D738's); their
`api/status.txt` rows are `partial`, naming `limit crypt-hash-algs` and
`limit crypt-keyed-hash`. `cng::capi` holds the rules and the hash table,
host-tested with RFC 1321's MD5 and FIPS 180's SHA-1 and SHA-256 vectors;
the conformance case `t46_capi_hash` (self-checking, D49: Wine's answers
are not Windows' oracle here) runs them through advapi32 with every
refusal above.

## 9. What this rules out

Success stubs; `CryptDuplicateHash`, `CryptSetHashParam`,
`CryptHashSessionKey` and the CryptoAPI's keys, signatures and
encryption (post-M9 in the ledger, no target imports them); the other
algorithms of §2 until the user widens them; any code from Wine's or
ReactOS's advapi32 or rsaenh.

## 10. The loop

The rounds are recorded in `docs/m9-evidence/task46-sumatra-3/README.md`.
With these four functions SumatraPDF's `gui` run gets past
`CalcMD5Digest` (the settings file it saves now lists fixture A in its
`FileStates`, which the previous stop never reached), then ends on another static import,
`shell32.dll!SHAddToRecentDocs` (D54's thunk line), from
`AddPathToRecentDocs` (`src/utils/WinUtil.cpp`), which
`LoadDocumentFinish` (`src/SumatraPDF.cpp`) calls for every document it
loads, guarded only by `CanAccessDisk()`, plugin mode and stress testing.
`SHAddToRecentDocs` is post-M9 in the ledger (`tier-default-post-m9`),
D325 left it imported-only for Task 46, and D325 rules out a shell32
export that returns success without doing the work; on Windows it adds a
shortcut (a `.lnk` file) to the user's Recent folder and updates the
application's Jump List (Learn), and minwine has no shell links. That is
a scope decision, so the loop stopped there for the user. The `bench`
run still passes, Notepad++'s run still passes, and no lookup failed that
did not fail before (the miss log's 38 lines are unchanged).
