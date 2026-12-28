# D1434. M11: a fault leaves no secret in bcrypt's heap, and a freed object is not taken

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** D1435
- **Superseded by:** —

**Decision.** Two repairs in bcrypt.dll, which the user approved on 2026-12-28. They end two of the points that D1433 left open, and amend it and D1424.
1. When the program's output pointer is bad, no copy of a secret that the call was writing there stays in the process heap.
2. A thread takes a key, a hash or a secret by one compare-and-swap of the word that has the object's number. An object that is gone is not written to.

**What was wrong.**
- *The secret.* A bad pointer raises an exception, as on Windows, and the call's own frames are abandoned. What the call had worked out was in a heap block of ours, which nobody freed any more: a readable copy for good, one more with each call.
- *The object.* The busy word was a word of its own. A thread that found it free, while another one destroyed the object, wrote a 1 and then a 0 there. The memory was the program's again by then: its own buffer, or another heap block.

**The secret.** `ptr::write_secret` writes the bytes under a small frame with an exception handler, as `__finally` does. If the frame is given up, the handler frees the block; bcrypt.dll's heap wipes every block it frees (D623). A program that repairs its memory and goes on is not disturbed: nothing is unwound then. The order of the answers and the faults is as before.

| Call | Before |
|---|---|
| `BCryptDecrypt` with an RSA key | left the plaintext |
| `BCryptExportKey` of a private key pair | left the private key |
| `BCryptDeriveKey` | left the derived key |
| `BCryptExportKey` of a key derivation key; `BCryptKeyDerivation` and `BCryptDeriveKeyPBKDF2` for more than 256 bytes, the last with a registered provider's hash too; `BCryptDecrypt` with ChaCha20-Poly1305 | left it only if another thread took the memory away during the call, since they look at the output first |
| The other ciphers | none: they work in the program's own buffer |
| Exports of a symmetric key, `BCryptDeriveKeyCapi`, `BCryptEncapsulate`, `BCryptDecapsulate`, derived keys up to 256 bytes | none in the heap: the answer is on the stack |

`BCryptKeyDerivation` also copies the key only after it has read the program's parameters.

**The object.** The second word of every object has its kind in the low 7 bits, a bit that says a thread holds it, and its number above, as an algorithm object's word has since D1433. Both use one guard, `object::Held`. An object that is destroyed stays held until its memory is wiped, so none takes it any more. The old busy word of the header is not used and stays 0; the object's layout and length are the same.

**Tests.** The test program `m11_bcrypt_races` and its 32-bit form have eight more checks. The DLL before fails each of them in each of three runs in both widths.

**Windows.** Native runs A23 and A24 (`docs/m11-evidence/typed/`), the same in both widths:
- It leaves a copy of an RSA plaintext and of `BCryptDeriveKey`'s key in the heap too. It leaves none of an exported private key, of `BCryptKeyDerivation`'s key and of a ChaCha20-Poly1305 text.
- A thread that uses a key while another one destroys it ends in an access violation inside Windows' bcrypt.dll. In minwine the call works on the key or is `STATUS_INVALID_HANDLE`.

So the checks `given.rsa-decrypted`, `given.derived` and `key.buffer-after-destroy` are in `m11_bcrypt_own` and `m11_wow64_bcrypt_own`; Windows passes the other five. No program can rely on a copy it has no address of, so minwine leaves none anywhere.

**Not repaired here.**
- *The stack.* The answers that a call builds on the stack, and the working copies of keys there, may still be in the unused part of the thread's stack afterwards. It is so after a success too, and later calls write over them.
- *New objects.* If the pointer for a new handle is bad, the new key, hash or secret object stays in the heap: nobody has its handle.
- *Copies of the program's own secrets.* `BCryptHash` leaves its copy of an HMAC key, and a call that reads several texts leaves those it has copied, when a later pointer is bad. The program had given them.
- A thread that holds the heap and opens an algorithm of a registered provider can still wait for ever if another thread loads a DLL at that moment (D1433).

**In guest-common.** `guarded_arg32` is new: the handler of a guarded call finds the call's arguments. `BusyWord` has no user any more.
