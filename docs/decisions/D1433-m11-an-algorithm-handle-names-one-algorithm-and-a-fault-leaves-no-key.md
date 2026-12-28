# D1433. M11: an algorithm handle names one algorithm, and a fault leaves no key

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Three repairs in bcrypt.dll, which the user approved on 2026-12-28. They end what D1424 left open, and amend it.
1. An algorithm object has a number of its own, as keys and hashes got in D1424. `BCryptSetProperty` and `BCryptCloseAlgorithmProvider` change or end only the algorithm that the handle named when the call began.
2. `BCryptSignHash`, and `BCryptEncrypt` and `BCryptDecrypt` with an RSA key, hold no copy of the key while they read or write the program's memory.
3. The process's choice of a provider for an unnamed open (D645 item 7) takes and frees no memory under its lock.

**What was wrong.**
- *Algorithm handles.* The handle is the object's address in the heap. If a program closed it while `BCryptSetProperty` read the new value, and opened another algorithm, that one got the setting: an AES handle was in ECB mode though nobody had set it. If nothing was opened, the call wrote into a freed block.
- *The key.* A bad pointer raises an exception, as on Windows, and the call's own frames are abandoned. The copy of the private key that it worked with then stayed in the process heap for good, one more with each call.
- *The choice.* A thread copied the provider's name under a spin lock. If another thread held the heap (`HeapLock`) and opened the same algorithm, both waited for ever.

**The number.** The object keeps its 32 bytes (D576 item 4). Its second word has the algorithm's index in the low 7 bits, a bit that a thread sets while it changes or ends the object, and the number above. The bit is set by one compare-and-swap of the whole word, so a block that is something else by then is not written to. An object that is closed keeps the bit until its block is wiped. A number comes again after 16,777,216 more objects.

**What a call answers.** `BCryptSetProperty` on an algorithm that is closed meanwhile is a success, as if it had come just before the close, and nobody sees the setting. Windows has no one answer: it goes on in the freed block, which was a success six times of eight, `STATUS_NOT_SUPPORTED` once and an access violation once (native runs A19 and A20). The later algorithm kept its settings each time. Any other call that finds the object gone is `STATUS_INVALID_HANDLE`.

**The key's copies.** `with_material` copies the key's material, lets a function look at it, and wipes it. The calls use it once for the sizes and checks and once for the work; the program's structures, texts, input and output are used between and after. The order of the answers and faults is as before.

**The choice.** The choices are a list that only grows. An entry never changes, so only the list's first entry is read under the lock.

**Tests.** `m11_bcrypt_races` has four more checks, `m11_wow64_bcrypt_races` three, and `m11_bcrypt_own` and `m11_wow64_bcrypt_own` two each. The DLL before fails all of them in each of three runs. Windows passes those of the first in 64 bits (run A20); 32 bits wait for run A21.

**Different from Windows, and left so.** An algorithm that the process has opened with no provider's name is opened again on Windows after its provider is unregistered (A19). minwine looks the registration up each time, and the open fails.

**Not repaired here.**
- A bad output pointer of `BCryptDecrypt` leaves the decrypted text, not the key, in the heap.
- A thread that holds the heap and opens an algorithm of a registered provider can still wait for ever if another thread loads a DLL at that moment: the loader takes memory under its own lock.
- The busy word of keys and hashes (D1424) is a word of its own. A thread that finds it free in the moment in which another one frees the object writes a 1 and a 0 into the freed block.

**In guest-common.** `sync::yield_now` is public.
