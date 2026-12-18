# D960. DPAPI errors and argument rules

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine's `CryptProtectData` and `CryptUnprotectData` (D959) take
arguments and report failures by these rules. Microsoft Learn gives the
signatures, the `LocalAlloc` output and the flags; Learn lists no error
codes for these functions, so every code below is **inferred** unless
it says otherwise, and each is a candidate for a native probe.

- **A NULL `pDataIn` or `pDataOut`:** `ERROR_INVALID_PARAMETER`. Wine's
  tests expect this of Windows (read for behaviour only).
- **A `pPromptStruct`:**
  - whose `cbSize` is not 24: `ERROR_INVALID_PARAMETER`;
  - that asks for a prompt (`CRYPTPROTECT_PROMPT_ON_PROTECT`,
    `_ON_UNPROTECT`, `_STRONG`, `_REQUIRE_STRONG`):
    `ERROR_NOT_SUPPORTED`, under `limit dpapi-prompt`. minwine shows no
    DPAPI dialog; this fails visibly rather than skipping the prompt;
  - without prompt flags: accepted and ignored.
- **The description:** NULL stores the empty string; unprotect then
  returns an empty string, not NULL (Wine's tests expect this of Windows).
- **Wrong or missing entropy, a changed data byte or signature, bad
  padding:** `ERROR_INVALID_DATA` (13). The signature is checked before
  anything is decrypted. Wine's tests expect `ERROR_INVALID_DATA` for wrong
  and missing entropy; the other cases follow it.
- **A malformed blob** (cut, a wrong version or provider, lengths past the
  end): `ERROR_INVALID_PARAMETER`. Bytes after the signature are ignored.
- **A blob whose algorithms are not `CALG_AES_256` and `CALG_SHA_512`:**
  `NTE_BAD_ALGID`. Older Windows blobs (3DES, SHA-1) are not read.
- **A master key that is missing, unreadable or does not unwrap:**
  `NTE_BAD_KEY_STATE` (0x8009000B).
- **Out of memory:** `ERROR_NOT_ENOUGH_MEMORY`. A file or registry failure
  while making a key: that call's error.
- **Success** sets the last error to 0.
- `dwFlags` on unprotect is accepted and ignored: minwine's keys do not
  roll (D961), so `CRYPTPROTECT_VERIFY_PROTECTION` never reports
  `CRYPT_I_NEW_PROTECTION_REQUIRED`. `CRYPTPROTECT_UI_FORBIDDEN` changes
  nothing, as there is no UI.

`CryptProtectMemory` and `CryptUnprotectMemory`: a size that is not a
multiple of `CRYPTPROTECTMEMORY_BLOCK_SIZE` (16) is checked first, then
the flags (one of `SAME_PROCESS`, `CROSS_PROCESS`, `SAME_LOGON`); each
failure is `ERROR_INVALID_PARAMETER` (Learn names the block size rule;
the code and the order are inferred). A size of 0 succeeds and changes
nothing (inferred).

The self-checking case `m11_dpapi` expects these values; its header says
which are minwine's.
