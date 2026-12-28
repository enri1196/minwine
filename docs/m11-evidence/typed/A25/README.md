# Native run A25 of the typing work

Run 52276107463 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

`m11_bcrypt_faults` and its 32-bit form (D1435) make 64 calls with a bad pointer and count the blocks of the
process heap before and after. The answers are the same in both widths. The numbers are blocks for 64 calls.

- Windows leaves the new object when the pointer for its handle is bad: an algorithm (128), a hash, an HMAC, a
  KMAC, a multi-hash, a duplicated hash (64 each), a symmetric key, imported or duplicated (64), a key
  derivation key (64 to 128), a key pair (128), an imported one (192) and a secret (128). With a registered
  provider an algorithm leaves 192, a hash and its duplicate 128.
- It leaves none for a KMAC or a multi-hash in the program's own buffer, for `BCryptRegisterConfigChangeNotify`,
  and for the lists of `BCryptEnumAlgorithms` and `BCryptEnumProviders`.
- `BCryptHash` leaves one block if its input or output is bad; so do a bad hash of `BCryptVerifySignature`, a bad
  output of `BCryptSignHash`, and a bad input or output of an RSA encryption with OAEP. A bad entry in the list of
  `BCryptDeriveKey` leaves three.
- A program that repairs its memory at the fault gets its handle, and the handle works.
- `texts.resolve-provider` and `texts.register-aliases` do not ask what they are meant to there: the call answers
  with an error before it reads the bad pointer.
