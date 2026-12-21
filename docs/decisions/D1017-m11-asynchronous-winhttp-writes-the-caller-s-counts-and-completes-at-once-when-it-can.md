# D1017. Asynchronous WinHTTP writes the caller's counts and completes at once when it can

- **Status:** active
- **Recorded:** 2026-12-20
- **Milestone:** M11
- **Amended by:** D1025
- **Superseded by:** —

In asynchronous mode, `WinHttpQueryDataAvailable` writes the count to a non-NULL `lpdwNumberOfBytesAvailable`, and `WinHttpReadData` writes the bytes read to a non-NULL `lpdwNumberOfBytesRead`, when the operation completes and before its `DATA_AVAILABLE` or `READ_COMPLETE` callback. After either call is accepted, the calling thread waits up to 200 ms for the operation and its callbacks to end before it returns. It does not wait on the callback thread.

**Why.** God of War Ragnarök signs in to its account service (`pss-cloud.net`) through asynchronous WinHTTP. It passes both pointers and reads the counts there, not from the callbacks. It also expects an operation whose data is already buffered to be over when the call returns. A WinHTTP trace of the game under Proton 11.0 (throwaway compatdata, run `pr3` under `target/gowr-work`) shows Wine completing these operations on the calling thread, with the callback inside the call.

Without this, the game saw 0 bytes and queried again about 1.5 million times. Once the body had been read, it still took it as empty and sent `authorization: Bearer {token}`, getting 401 for ever ("Waiting for response from authentication server"). With it, the requests match Proton's (auth, config, registeredAccount, each 200) and the game reaches its menus.

**What is inferred.** Learn says that in asynchronous mode the pointer should be NULL, because "not doing so can cause a memory fault". minwine reads that as Windows writing through the pointer when the operation ends. This was not observed on Windows. That Windows completes an operation on the calling thread when it can is Learn's description of the status callback ("may be called on the same thread"), not an observation either. The 200 ms bound is minwine's choice; an operation still pending after it completes on the callback thread, as before.

**Ruled out.** Running the operations synchronously in asynchronous mode, which would block the caller for as long as a slow server takes.
