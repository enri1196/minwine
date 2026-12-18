# D959. DPAPI in Windows' blob layout, with master keys in the user's AppData

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

crypt32's `CryptProtectData` and `CryptUnprotectData` read and write blobs
in Windows' DPAPI layout, under a per-user master key that minwine keeps
where Windows keeps it: `%APPDATA%\Microsoft\Protect\<user SID>\<GUID>`,
with the `Preferred` file beside it. The user made this call on
2026-12-18 ("Windows layout in AppData"). The logic is the new host-tested
`no_std` crate `crates/dpapi`; crypt32's `protect.rs` holds the exports,
the files, the registry and the random numbers. No external dependency is
added: the crate uses the RustCrypto crates (`sha1`, `sha2`, `hmac`, `aes`,
`cipher`, `digest`, `zeroize`) already in the workspace.

## Context

God of War Ragnarök's PS PC SDK runtime stopped on
`crypt32.dll!CryptProtectData is not implemented` (runs pspc11 and pspc12
in `target/gowr-work`). It protects a file under
`%LOCALAPPDATA%\Sony Interactive Entertainment Inc\PSPC_SDK\titles\<title>\`
and unprotects it on the next start, so the key must outlive the process.

Wine's `CryptProtectData` writes its own blob format and keeps no master
key file. minwine does not follow it (D1: Wine is read for behaviour only,
and here its behaviour is not Windows').

## The formats

Nothing below was observed in a native run yet. The layouts come from
public descriptions of DPAPI (community write-ups of the blob and master
key file, the field names used by impacket, mimikatz, hashcat and
dpapitk), read for behaviour only; no code was copied. They are checked by
two known-answer tests in `cargo test -p dpapi`:

- **Real Windows blobs.** Two blobs a Windows machine wrote and the master
  key that opens them, from dpapitk's `blob/blob_test.go` (Apache-2.0,
  test data only), open to their plaintext, one with entropy. This checks
  the blob layout, the session key, the cipher key and the signature.
- **A master key record.** hashcat's mode 15900 self-test (MIT, test data
  only) unwraps under its SID, password and 12900 rounds. This checks the
  pre-key, DPAPI's PBKDF2 variant and the record layout.

**Blob** (all integers little-endian): version 1; provider GUID
`{df9d8cd0-1501-11d1-8c7a-00c04fc297eb}`; master key version 1 and GUID;
flags; description length and UTF-16 text with its NUL (2 bytes when
there is none); `CALG_AES_256` and 256; a 32-byte salt; an empty HMAC
key; `CALG_SHA_512` and 512; a 32-byte HMAC2 key; the data, AES-256-CBC
with a zero IV and PKCS #7 padding; a 64-byte signature.

- The session key is HMAC-SHA512 over the salt and the entropy, keyed by
  SHA-1 of the 64-byte master key; the cipher key is its first 32 bytes.
- The signature is HMAC-SHA512 over the HMAC2 key, the entropy and the
  bytes from the master key version through the data, keyed the same way.
- The flags kept in a blob are `CRYPTPROTECT_LOCAL_MACHINE` and
  `CRYPTPROTECT_AUDIT`; the others only steer the call.

**Master key file** `<GUID>` (inferred): a 128-byte header (version 2, two
reserved words, the GUID's lowercase text without braces in 72 bytes, two
reserved words, the flags, then the lengths of the master key, backup key,
CREDHIST and domain parts), then the parts.

- Each key record is 176 bytes: version 2, a 16-byte salt, the rounds,
  `CALG_SHA_512`, `CALG_AES_256`, then 144 encrypted bytes (a 16-byte HMAC
  salt, a 64-byte HMAC and the 64-byte key).
- The wrapping key and IV are 48 bytes of DPAPI's PBKDF2 variant
  (HMAC-SHA512, each round's HMAC taken over the previous round's running
  XOR) over the pre-key and the salt.
- The user pre-key is HMAC-SHA1 of the user's SID text and NUL, keyed by
  SHA-1 of the UTF-16 password. **minwine accounts have no password:** the
  empty password's hash is used (Windows' rule for a local account without
  a password, inferred).
- minwine writes 8000 rounds (inferred: the counts public samples show
  range from 8000 to 12900; any count up to 2^20 is read).
- A user's file has flags 5 (SHA-1 pre-key, system backup) and a backup
  record whose pre-key is SHA-1 of the SID text and NUL followed by the
  `DPAPI_SYSTEM` user half (minwine's reading of the backup scheme,
  inferred). No CREDHIST or domain part is written.

**`Preferred`** is the preferred key's GUID and an expiry FILETIME, 24
bytes. minwine writes now plus 90 days. Rolling and the expiry are D961's.

## Where things live

- **The user's keys:** the roaming AppData folder of the user's profile,
  as the LSA, a process of its own, would see it (inferred): the `AppData`
  value under
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders`,
  with its leading `%USERPROFILE%` taken as the profile that
  `HKLM\...\ProfileList\<SID>\ProfileImagePath` names, not as the
  calling process's variable. A value that does not start with
  `%USERPROFILE%` is expanded as it stands; without a value, the profile
  plus `\AppData\Roaming`. The SID is the token user's.
  - Why: the caller's environment can name another folder. The
    conformance fixture sets `USERPROFILE=C:\work`, and in
    `target/gowr-work/prefix-pspc` a launch without `--user steamuser`
    had `C:\Users\enrico` while the registry's profile, and the SDK's
    `LocalAppData`, are `C:\Users\steamuser` (run dpapi2 put the key
    there; runs dpapi3 and dpapi4 used this rule).
- **The machine's keys** (`CRYPTPROTECT_LOCAL_MACHINE`): under
  `System32\Microsoft\Protect\S-1-5-18\`, as on Windows, wrapped under
  the `DPAPI_SYSTEM` secret's machine half (D961).
- **Steam's shared profile.** Under the steam-compat entry point the
  profile `C:\Users\steamuser` is Proton's (D816), so the `Protect` folder
  minwine makes there is visible to Proton. That is harmless: Proton's
  Wine ignores it. Blobs Proton's Wine wrote do not open under minwine,
  and minwine's do not open under Proton; a game that keeps one has to
  remake it after switching.

## What is left out

- **No dpapi.dll.** dpapi.dll exports its own `CryptProtectData` family,
  but nothing on God of War Ragnarök's path imports it; crypt32's exports
  are code, not forwarders, so they stand alone. It is added when a
  program needs it.
- No domain backup key (MS-BKRP), no CREDHIST, no password change: a
  minwine account's password never changes.
- `CryptUnprotectData` reads the master keys of its own store only; a
  key file copied from another machine opens only if it was made under
  the empty password and the same SID.

Errors and argument rules are D960's; `CryptProtectMemory`, the shared
secrets and the race rules are D961's.
