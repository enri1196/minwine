# D1421. M11: advapi32 is typed, and its stores have one writer at a time

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** advapi32 is converted as wintrust and crypt32 were (D1362, `docs/plans/typed-guest-dlls.md`): its exports, its imports and its own functions say in their types what a pointer, a handle, an error or an owner is. The services, the event logs, the LSA's accounts and the credentials, which the functions keep in the prefix's registry, are read and changed under one lock for the whole prefix. Where native runs A1 to A11 answered what was inferred, the DLL answers the same now, but for the differences listed below. It amends D794, D798, D844, D1281, D1308, D1309, D1401 and D1417.

**Types.**
- Each kind of handle has its own: registry key, kernel object, CryptoAPI context, hash and key, service or manager, service lock, event log, LSA, trace session (64 bits in both widths). A key and a kernel handle that the DLL opens itself have an owner that closes them.
- Texts are a `Text` of either width, copied once. ANSI texts go through the ANSI code page, trustee and privilege names too (they were taken byte for byte).
- Errors are `Win32` or `NtStatus`, as the function's own type says.
- The large files are split by responsibility: `services/`, `eventlog/`, `lsa/`, `credentials/`.

**The lock of the stores** (`exclusive.rs`) is a named mutex of the prefix. On Windows one process owns each of these stores and serves one request after another; here every process writes the registry itself. While it is held nothing of the program's is read, written or called. Work on a store allocates, here and in kernelbase, so the thread takes the process heap before the mutex. Taken the other way round, a thread that holds its heap and calls would wait for the mutex, and the mutex's owner for the heap. It waits for another process's work without the heap. While a store is worked on (about 20 microseconds for a service, 2 milliseconds for a credential) the other threads of the process wait when they allocate. The lock file of an event log is taken the same way. ntdll allocates while it holds the PEB lock (the environment, a few other tables), so nothing that takes the PEB lock or loads a DLL runs while the heap and a store are held: account names, folders and bcrypt are asked for before. A named account still is looked up under the program's own heap lock when the program holds it.

**What programs see.** Each of these fails on the DLL before, in both widths, in `m11_advapi32_races` or `m11_advapi32_own`:
- *A block written past its end.* A descriptor's text, an ACL or explicit entries that another thread changed during `ConvertStringSecurityDescriptorToSecurityDescriptor`, `ConvertSecurityDescriptorToStringSecurityDescriptor`, `BuildSecurityDescriptor`, `SetEntriesInAcl`, `GetExplicitEntriesFromAcl`, `AddConditionalAce` or `GetStringConditionFromBinary` were measured in one pass and written in another. Everything is copied once and made in one pass.
- *A hang.* The CryptoAPI and the service functions allocated memory under a spin lock. A program that called one while it held its heap waited for ever. So did two threads that reported events, one of them with the heap held.
- *Lost and doubled objects.* Two threads or processes could both create one service or account, get one tag, lose one of two rights or a part of a service's descriptor, both be the process's one service dispatcher, and read the same event twice. A list missed a service or an account that was there all the time. A credential that was written again was missing for a moment, and could end up twice or not at all.
- *Another's object.* `NotifyChangeEventLog` set whatever had the event's number after the program closed it. `NotifyServiceStatusChange` wrote into its buffer after the service's handle was closed.
- *A key that is replaced* by another thread between two steps of `CryptEncrypt` or `CryptDecrypt`: the call succeeded and left the text as it was. A call keeps to the key it found and is `ERROR_INVALID_PARAMETER` when that one is gone.
- *A handle that names another object by then.* A call that looked its handle up twice went on with whatever another thread had made there meanwhile: `CryptDuplicateKey`, `CryptGetKeyParam` and `CryptSetHashParam` mixed two objects, `NotifyServiceStatusChange` and `ReadEventLog` went on with another service or log, and `LsaDelete` closed the handle of another account. Each object has a number of its own now (`handle::Id`), which is compared where one look is not enough. The call that lost its object answers as for a closed handle. What Windows answers then is not observed, except that these checks pass there.
- *Memory lost by a fault.* A call that copied a text, a list or a descriptor and faulted at a later part left the copy, and a program that handles the fault lost up to 100 KB in 100 calls. The program's parts are touched before the first is copied. An `EXPLICIT_ACCESS` array, or an old ACL, that faults in its middle still leaves the entries read so far, at most 32.
- *A key container* whose pair was replaced by a longer one meanwhile was `NTE_BAD_KEYSET`. `RegSetValueW` stored a text that grew without its NUL. The hardware profile's GUID was made twice.

Found by reading only: a CryptoAPI key looked up twice in one call; names read several times by `SetNamedSecurityInfo`; a thread's number kept for a notification after its end; an event log closed while a watch is added; blocks and handles of the LSA functions lost when a later step failed; memory failures answered as something that is not there.

**What Windows answers** is in `docs/m11-evidence/typed/`, `A1` to `A4` (runs 52144912557, 52146788941, 52150693778, 52152108655) and `A8` and `A9` (52166444813, 52168810602), about 350 lines in each width. The program `m11_advapi32_answers` asks the same and compares line by line. With the DLL before, 245 lines are only here or only on Windows. Some rules that programs may notice:
- `QueryServiceStatus` reads the service's type from the database, so a change through another handle is seen. It took 22 ns and takes 21 µs.
- No name for a service is `ERROR_INVALID_ADDRESS`; any text is a dependency's name; a slash or an empty name ends the list of dependencies.
- A refused logon sets the token to NULL, and `CreateProcessWithLogonW` does not look at the startup information.
- `LogonUserEx` leaves the token as it was; `LogonUserExEx` sets it to NULL.
- Whatever the first call of `StartServiceCtrlDispatcher` gets, a fault included, is the process's one try. A table without a name is `ERROR_INVALID_PARAMETER`, where Learn has `ERROR_INVALID_DATA`.
- `LookupAccountSid` and `LookupAccountName` touch the counts only for an account that was found and `peUse` only by a success, and a NULL one is a fault then. An invalid SID is `ERROR_INVALID_PARAMETER`, and no name is the domain `BUILTIN`.
- `LsaOpenPolicySce` is `STATUS_PRIVILEGE_NOT_HELD` even for an administrator.
- A trustee named NULL is the domain `BUILTIN`. A list with an odd address is `ERROR_INVALID_PARAMETER` to `SetEntriesInAcl`.

**Differences that stay.** `m11_advapi32_answers` names each line that may differ.
- `limit trustee-client`: Windows makes a compound entry of type 4 for a trustee with a client. No access check here knows such an entry, so it is `ERROR_CALL_NOT_IMPLEMENTED`, and logged.
- `limit logon-net-only`: Windows starts a program with credentials for the network only, whoever they are for. minwine has no such credentials and refuses the logon.
- A deleted service that has an open handle can still be configured on Windows (`limit services-delete`). Its owner may be any account here (D89).
- `NotifyServiceStatusChange` fills the buffer when the thread waits, not before: only the thread that asks writes there. `NotifyChangeEventLog` pulses the event at once, Windows some time later.
- Which of two bad arguments is reported: a missing program before a bad token, on Windows.
- The host's files have no inherited entries, so `GetInheritanceSource` finds no source for them.
- `rtl`'s condition parser and formatter: a SID that no account has is 1337 and not 1336; `Exists @User.a` is taken; a condition that is cut off is 87. `IsValidAcl`, which is kernelbase's, takes a list at an odd address.
- A 32-bit process gets 87 from Windows when it asks `LookupSecurityDescriptorParts` for the audit list alone. It gets the answer of a 64-bit one here.

**Stronger than Windows.** Nine checks pass here and not on Windows (runs A2, A3 and A11): there a text that changes is stored cut, a trustee's SID and in a 64-bit process an old ACL are read twice, and a credential that is written again is missing for a moment. A 64-bit process sets 20 bytes of a 32-byte hash that has the handle by then, and `LsaDelete` spoils the handle of the account opened meanwhile, or faults in a 32-bit process. They are the cases `m11_advapi32_own` and `m11_wow64_advapi32_own`.

**Inferred still:** what the comments in the sources call so, such as a NULL token given to `LogonUserExEx`.

**Raw addresses** (D1407): 5 pointers are made from numbers and 53 addresses are left. They are the heap's and guest-common's untyped blocks, structures of `nt_types` that hold addresses, arguments that are passed on or never read, and the handles that crates/cng's tables have as keys. `// raw-address:` gives the reason where one line does it for many.

**What it rules out.** No function measures the program's memory and reads it again. No spin lock of the DLL is held while memory is allocated or the program's memory is touched. No store is read and then written without `Exclusive`, and none is taken before the process heap. Nothing that may take the PEB lock or the loader's runs under it.

**Checks.** Cases `m11_advapi32_races` (50 checks, which Windows passes in run A11), `m11_advapi32_own` (9), `m11_advapi32_answers` (which Windows passes in run A10) and their 32-bit forms. A throwaway program called the functions with 12,000 random inputs in each width: 660 answers differ from the DLL before in the 64-bit process and 666 in the 32-bit one, all by the changes above. The cases of advapi32, bcrypt, tbs and ntdsapi pass with the set whose heap overwrites freed blocks (D1406) too. The other 100 files of the DLL set are the same byte for byte in both widths.
