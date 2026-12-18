# D961. CryptProtectMemory's keys, the DPAPI_SYSTEM secret and the master key race rules

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine keeps DPAPI's other secrets in the prefix registry, makes each
one once per prefix even when processes race, and never rolls a master
key. None of this was observed on Windows; where it says Windows, it is
**inferred** from public descriptions.

## CryptProtectMemory

The data is encrypted in place with AES-256-CBC and a zero IV, whole
16-byte blocks, no padding. The key depends on the scope:

- `CRYPTPROTECTMEMORY_SAME_PROCESS`: a random key made on first use and
  kept in crypt32's memory for the life of the process.
- `CRYPTPROTECTMEMORY_CROSS_PROCESS`: a random per-boot key in the default
  value of the volatile key `HKLM\SECURITY\minwine\CryptProtectMemory`.
  minwine's volatile keys last until the host reboots (D304), which is a
  boot's life, as on Windows. `HKLM\SECURITY\minwine` itself is made
  non-volatile, so it is not lost with its child.
- `CRYPTPROTECTMEMORY_SAME_LOGON`: the first 32 bytes of HMAC-SHA512 of
  a fixed label and the user's SID, keyed by the per-boot key. minwine has
  one logon session per user and boot, so this stands in for Windows'
  logon session key.

## The DPAPI_SYSTEM secret

Windows keeps `DPAPI_SYSTEM` as an LSA secret, encrypted by the LSA. minwine
keeps the same 44 bytes (version 1, a 20-byte machine half, a 20-byte user
half) **unencrypted** in the default value of
`HKLM\SECURITY\Policy\Secrets\DPAPI_SYSTEM\CurrVal`, Windows' key path. The
machine half wraps the machine's master keys; the user half wraps the
backup record of each user's (D959). minwine is not a sandbox (D89): the
prefix belongs to the user, and the secret protects nothing from them.

## Making a secret once

A shared secret is made by the process whose `RegCreateKeyExW` reports
`REG_CREATED_NEW_KEY`; it writes the value. Any other process reads the
value, retrying every 10 ms for up to 5 s while the maker has not written
it yet, then fails.

## Making a master key once

The first `CryptProtectData` of a user (or of the machine) finds no
`Preferred` file and makes a key:

1. it writes the key file `<GUID>` with `CREATE_NEW` and flushes it;
2. it writes `Preferred.<GUID>.tmp` and flushes it;
3. it renames that to `Preferred` with `MoveFileExW` and no
   `MOVEFILE_REPLACE_EXISTING`, which never replaces (crates/sys renames
   with `RENAME_NOREPLACE`).

The process whose rename fails with `ERROR_ALREADY_EXISTS` lost the race:
it deletes its temporary file and its key file and reads the winner's
`Preferred`. Every process then uses the same key.

## No rolling

Windows makes a new preferred master key when the old one expires, after
90 days, and keeps the old ones (inferred). minwine keeps one key per user
and prefix: it writes an expiry 90 days ahead, for programs that read the
file, and ignores it on reading. Keys named in blobs are read whatever
`Preferred` says, so a later change to rolling keeps old blobs readable.
