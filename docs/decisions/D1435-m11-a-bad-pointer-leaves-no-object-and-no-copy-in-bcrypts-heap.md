# D1435. M11: a bad pointer leaves no object and no copy in bcrypt's heap

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** When a pointer of the program's is bad, a call of bcrypt.dll leaves nothing in the process heap: not the new object whose handle it could not give, and not what it had copied before. The user approved this on 2026-12-28. It ends two of the points that D1434 left open, and amends it.

**What was wrong.** A bad pointer raises an exception, as on Windows, and the call's own frames are abandoned. What they owned was never freed.
- *A new object.* It was complete when its handle was written to the program's variable. If that write failed, nobody had the handle, so nobody could destroy the object. A key or a hash with its key stayed for good, one more with each call.
- *A copy.* `BCryptHash` had copied the HMAC key when the input or the output failed. A call that reads several texts had copied the first ones when a later one failed.

**How.** `ptr::keeping(owned, body)` runs the body under a small frame with an exception handler, as `__finally` does, and gives `owned` back when the body returns. If the frame is given up, the handler drops `owned`. A program that repairs its memory and goes on is not disturbed: nothing is unwound then, and it gets its handle as before. Three forms of it are used everywhere:
- `ptr::give(out, handle, end)` writes a handle, and ends the object if the write is given up. After the write it does nothing, so an object whose handle the program has is never ended;
- `ptr::copy_in` and `ptr::gather` read one text, or several, and free those already read;
- `ptr::write_secret` of D1434 is the same frame.

The order of the answers and the faults is as before, but for the two calls named below.

**New handles.** Every function that gives one had the fault:

| Function | Left before |
|---|---|
| `BCryptOpenAlgorithmProvider` | the algorithm |
| `BCryptCreateHash`, `BCryptCreateMultiHash`, `BCryptDuplicateHash` | the hash, with its HMAC key |
| `BCryptGenerateSymmetricKey`, `BCryptImportKey`, `BCryptDuplicateKey` | the key |
| `BCryptGenerateKeyPair`, `BCryptImportKeyPair` | the key pair |
| `BCryptSecretAgreement` | the secret |
| all of these with a registered provider | our object and the provider's |
| `BCryptRegisterConfigChangeNotify` | the registration. There are 64, so after 64 such calls every further one was `STATUS_NO_MEMORY` until the process ended |

If the object is in a buffer of the program's, the handler takes its tag and its number away and wipes it, as the function that destroys it does. A registered provider's object is destroyed by the provider's own function, which the handler calls.

**Lists.** `BCryptEnumAlgorithms`, `BCryptEnumProviders`, `BCryptResolveProviders` and the calls that read the configuration (`BCryptEnumContexts` and its like) left the list if the pointer for it was bad. `BCryptEnumContexts` and its like write the list first and then its size. If the size fails, the program has the list already, so the list stays the program's.

**Copies.** Left before by: `BCryptHash`; `BCryptDeriveKey`, `BCryptKeyDerivation` and `BCryptDeriveKeyPBKDF2` (their lists, salts and passwords); `BCryptVerifySignature`, `BCryptSignHash`, and RSA encryption and decryption with a label or a padding's text; `BCryptEncrypt` and `BCryptDecrypt` with GCM, CCM or ChaCha20-Poly1305 (the additional data); `BCryptSetProperty` of an HKDF key; the names of `BCryptOpenAlgorithmProvider` and of all calls of the configuration and of `BCryptRegisterProvider`. Some of these left something only if another thread took the memory away during the call, since they look at the pointer first.

**What changes besides.**
- `BCryptDeriveKeyPBKDF2` with a registered provider looks at the program's pointers before it takes memory. If both fail, the fault comes before `STATUS_NO_MEMORY`.
- The calls that read the configuration read the program's `*ppBuffer` once. They read it twice before, so another thread could change it from "allocate" to a buffer in between.
- `BCryptVerifySignature` with a registered provider answers `STATUS_NO_MEMORY` when there is no memory. It ended the process before.

**Tests.** `m11_bcrypt_faults` makes each call 64 times with a pointer to memory without access and counts the blocks of the process heap. It also has the same calls with a handler that repairs the memory, after which the handle must work. The DLL before fails each of its 44 checks of what is left (40 in 32 bits) in each of three runs, and passes the others.

**Speed.** Medians of eight runs in turn, new against before, in 64 and 32 bits. A frame costs some 10 to 20 ns, which shows in the calls that make an object: a new key 13% and 9% more, a copied key 9% and 7%, a new hash with its result 9% and 5%, a whole HMAC 5% and 10%, PBKDF2 of 32 bytes 10% and 12%. A nonce and additional data of 64 bytes or less are copied to the stack, which needs neither the heap nor a frame: GCM of 64 bytes is 2% slower. The other calls measured are within 5% of before.

**Windows.** Native runs A25 and A26 (`docs/m11-evidence/typed/`), the same in both widths: Windows itself leaves the new object, or the copy, in most of these calls. It leaves none for a KMAC or a multi-hash in the program's own buffer, the notification, the lists, the additional data of a cipher, the salt of an HKDF key, and the names. So the program asks for those in `m11_bcrypt_faults` and for the others in `m11_bcrypt_faults_own`. No program can rely on an object it has no handle of, so minwine leaves none anywhere.

**What stays.** The unused part of the thread's stack, and an algorithm of a registered provider that is opened while the thread holds the heap: as D1434 says.
