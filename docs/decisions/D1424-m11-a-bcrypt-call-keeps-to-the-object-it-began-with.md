# D1424. M11: a bcrypt call keeps to the object it began with

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1433, D1434
- **Superseded by:** —

**Decision.** A bcrypt.dll call that uses a hash, a key or a secret works on the object that its handle named when the call began, or fails. Each object has a number of its own, which is compared under the object's lock each time. A size and the contents it belongs to are read in one step, and memory is taken before the lock, never under it. The user approved the repair on 2026-12-27; it is not a new typing of the DLL (D1341). It amends D581, D586 and D1341.

**What was wrong.** A handle is the object's address, in a buffer of the program's or in a heap block, so the next object made there has the same handle at once. Calls looked at the object several times, and each look could find another one. If a program destroyed an object and made another while a call ran on a second thread, then:
- `BCryptDuplicateKey`, `BCryptDuplicateHash` and `BCryptExportKey` measured one object and copied the other, up to 2,000 bytes past the end of the program's buffer;
- `BCryptHashData`, `BCryptFinishHash` and `BCryptEncrypt` changed the later object, ended the process, or waited for ever for the busy word of something that was no object;
- `BCryptKeyDerivation`, `BCryptVerifySignature`, `BCryptFinalizeKeyPair`, `BCryptDeriveKey` and the export of a key pair mixed the parts of two keys, or of one key before and after a change.

And every call that copies an object's block took heap memory while it had the object locked. A program that held its heap and used the same object on that thread waited for ever.

**The number.** The upper 24 bits of the header's kind word (D581 item 1) count the objects made. The tag and the number together say whether the object is still the one that was looked up. `Object::lock` asks before it takes the busy word and again once it has it. A destroy takes the busy word before it clears the tag, so it waits for a call that is changing the object. A number comes again after 16,777,216 more objects.

**What a call answers.**
- *The object is gone:* `STATUS_INVALID_HANDLE`, as for a destroyed handle. The program ended the object that it asked about, so there is nothing to start over with. Inferred: native run A12 (52177719874) shows that Windows goes on with whatever is there.
- *It is the same object, but the program changed a setting, a length, a key pair's parameters, a secret's use, a CSHAKE's customization or HKDF's state meanwhile:* the call starts over with what is there now, as if it had come later. Nothing was written by then.
- *A hash that is destroyed after its value was given, or a key after its text was:* success. The work was done.

**Memory.** `Object::look` and `Object::copied` take the length under the lock, let go, allocate, lock again and compare the length: if it is another one, they allocate again. Neither the program's memory nor the heap is touched under the busy word.

**A copy cannot be longer than its place.** `NewObject` knows the bytes from its address to the end of the program's buffer or of its block, and `copy_of` writes nothing if the object is longer.

**Against Windows.** Windows passes 11 of the 20 checks and fails nine (A12): it writes 2,032 bytes past a 28-byte buffer in `BCryptExportKey`, hashes into the later object, ends with an access violation in bcryptprimitives.dll, and derives a key from a secret that another call used up. minwine passes all 20. The nine are the cases `m11_bcrypt_own` and `m11_wow64_bcrypt_own`, the others `m11_bcrypt_races` and `m11_wow64_bcrypt_races`. On the DLL before, all 20 failed in 8 of 8 runs, four in each width.

**What no test shows.** These have the same repair, but no check that the old DLL fails: RC4's position between two chunks of a call, HKDF's state while another thread sets it, the elements of a multi-hash object, a key's IV as a property, encapsulation, `BCryptSecretAgreement` with a key pair that is replaced, and the destroy that waits.

**What stays the program's fault.** An object that is destroyed while a call uses it has its memory given back, and the call still reads the header's words there once more. If the program puts data of its own there that looks like the object, or gives the page back, bcrypt.dll cannot know. Algorithm handles have no number and no lock.

**In guest-common.** `BusyWord::lock_while` replaces `BusyWord::lock`, whose only user was bcrypt.dll. It asks a condition before each try and once the word is held.

**bcryptprimitives and ncrypt** were read for the same faults. bcryptprimitives keeps one device handle for the process and has no objects; ncrypt gives no handles.
