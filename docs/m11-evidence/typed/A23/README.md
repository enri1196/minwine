# Native run A23 of the typing work

Run 52269941660 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

`m11_bcrypt_races` and `m11_wow64_bcrypt_races` with the new checks of D1434, the same in both widths but for one line:

- Windows leaves a copy of what `BCryptDecrypt` (RSA) and `BCryptDeriveKey` were writing in the process heap when the
  output pointer is bad (`given.rsa-decrypted`, `given.derived`: 1 more).
- It leaves none of an exported private key (`given.rsa-private`), of `BCryptKeyDerivation`'s key
  (`given.sp800-108`) and of a ChaCha20-Poly1305 text (`given.chacha20`).
- `BCryptExportKey` of a key derivation key and `BCryptDeriveKeyPBKDF2` end with success while another thread holds
  the process heap: they take no memory there (`given.kdf-key`, `given.pbkdf2`; the test wanted an exception and
  says "no", which is the test's fault).
- A thread that asks for a property of a key while another one destroys and makes keys in the same buffer
  ends in an access violation inside bcrypt.dll (part `after-destroy`).
- `provider.choice-heap` says nothing: the test's provider, `m9_bcrypt_testprov.dll`, was not part of the run. It
  passed in A21.
