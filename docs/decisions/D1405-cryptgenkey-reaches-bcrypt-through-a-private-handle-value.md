# D1405. CryptGenKey reaches bcrypt.dll through a private handle value (amends D1309)

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

advapi32's `CryptGenKey` calls `BCryptGenerateKeyPair` with minwine's own
algorithm handle value `cng::pseudo::CAPI_RSA`, which makes an RSA key from 384
bits. bcrypt.dll has no private export.

D1309 gave bcrypt.dll the export `minwine_generate_rsa_key` for this. A program
can see an export table, and Windows' bcrypt.dll has 60 names (native run r2 of
`m9_bcrypt_config_probe`, D635): the case `m9_bcrypt_config`, which compares the
table with that run, failed.

The value ends in 1, as Windows' pseudo-handles do, and is far outside the range
that Windows knows (D569, D589). Every other function refuses it as an unknown
handle. The one difference a program could see is that
`BCryptGenerateKeyPair` accepts this one value where Windows answers
`STATUS_INVALID_HANDLE`.
