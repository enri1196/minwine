# D1428. M11: ntdll's loader files hold while DLLs come and go

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** D1429
- **Superseded by:** —

**Decision.** The images, loader helpers, load notices, delayed loads, resources, messages, activation contexts, unload trace and debug information of ntdll.dll take and give typed pointers, module handles, contexts, cookies, callbacks and statuses. It is the fourth of eight groups of ntdll (D1425 to D1432). It amends D315, D1078, D1277, D1400 and D1416, and completes D1427.

**What was wrong.** Each was shown on the DLL before, in both widths unless it says otherwise:
- *A module that another thread frees.* `LdrGetDllHandleEx`, `ByName` and `ByMapping` found a DLL and then took their reference, and another DLL could be at that address by then. A walk through the loader's list could end early on a place that a new DLL had taken. Both look again now.
- *The loader's lock* was held for ever if the buffer of `LdrQueryProcessModuleInformation` was bad memory. `LdrEnumerateLoadedModules` did not hold it, so a DLL could go under the callback.
- *A satellite's view* was unmapped by `LdrFlushAlternateResourceModules` while another thread read a resource in it. Only 64 satellites could be loaded in 64 bits.
- *A delayed load* made the page of its import table writable and then read-only again; two threads on one page crossed, and one wrote to a read-only page or left the page writable.
- *A bad pointer* for the answer left a reference, a file's view, an activation context, a frame of a thread's stack or a stack behind.
- *Written out of bounds:* `LdrGetDllFullName` wrote a NUL into a buffer of 0 or 1 bytes. *Read out of bounds:* `RtlImageNtHeaderEx` read past the size it was given; the checksum of a file that ends before its imports raised an access violation.
- *A resource's number* as large as an address was read as the address of a name.
- `RtlFindExportedRoutineByName` gave the text of a forwarder as if it were a function.
- *By reading only:* a satellite stayed when its module was unloaded and another came to its address; `RtlGetFileMUIPath` read a length twice; heap entries were written to the program under the heap's lock.

**`LdrAddRefDll` in the host's loader** (approved by the user on 2026-12-28; its own commit). A DLL whose unload has been decided is still mapped while its detach runs, and a reference to it was counted then: the caller had a reference to a DLL that went away. A thread that asks for one now waits for the loader's lock if the DLL is being unloaded, and looks again: the DLL is not found. On Windows another thread waits and finds nothing too (run A36). The thread that unloads still gets its reference during the detach (D1078).
- *Still different:* `GetModuleHandle`, which takes no reference, still finds the DLL from another thread during the detach. On Windows it waits, and then does not find it.
- *Another DLL may be loaded at the same address* between the end of the unload and the moment the waiting thread gets the lock. The reference then counts for the new DLL, since `LdrAddRefDll` is told only an address. `LdrGetDllHandleEx`, `ByName` and `ByMapping` ask after the reference whether the DLL at the address is still the one that was asked for; if not, they give the reference back and look anew. kernelbase does the same for `GetModuleHandleEx` (D1445). A program that calls `LdrAddRefDll` itself with an address that it holds no reference for gets the new DLL's and is not told. That Windows does the same there is inferred from the function's arguments.
- `m11_kernelbase_modules` part `F-ref`, which failed now and then for this reason, passed 20 of 20 times in each width: 3.2 million references, none to another module.

**Completes D1427: a packet of a freed `TP_IO`.** D1427 left it as the program's error that the packet of an operation whose object was freed too early touched freed memory. The completion key is now a running number, and the pool looks for a living object of that number; a packet without one is dropped. A started operation's reference is taken over by its packet. What Windows does with such a packet was not observed. The living objects are in 64 lists by the last bits of their number. The table has completed reads per second (cached reads of 1 byte, medians of 13 interleaved runs). Part of the 3 to 5% lost with one operation may be noise:

| objects | operations each | before | one list | 64 lists |
|---|---|---|---|---|
| 1 | 1 | 982,097 | 955,509 | 957,145 |
| 1 | 16 | 1,023,962 | 1,030,730 | 1,028,863 |
| 100 | 1 | 1,115,969 | 1,027,168 | 1,083,864 |
| 100 | 16 | 1,090,123 | 1,102,713 | 1,124,381 |
| 2,000 | 1 | 1,115,332 | 584,071 | 1,062,409 |
| 2,000 | 16 | 1,086,737 | 740,638 | 1,107,541 |

**D1427's rule on locks** holds in these files: satellites are mapped and unmapped, and names read, outside the lock of `resource.rs`; `debuginfo.rs` gathers under the heap's lock and writes after it. `LdrQueryProcessModuleInformation` still writes under the loader's lock, and lets it go if that faults. `functable.rs` and `trees.rs` are left to their groups.

**Answers as native runs A35 to A38 show them** (`docs/m11-evidence/typed/`):
- *Images:* headers that cannot be read are none. A directory or section is found only within the bytes that the file has for it; in the headers of a flat file it is found too. `RtlImageNtHeaderEx` takes flag 2 and wants 0x99 bytes and more to cover the headers. A handle with bit 1 is an image's; a handle with bits is no image for `ByMapping` (0xC000007B).
- *Loader:* flag 4 of `LdrGetDllHandleEx` is known. An address in no module is 0xC0000135. A full name fills the room there is, with a NUL only if one fits. The table of data files has one entry for a file, 0xC0000139 for the second removal, 0xC0000001 for a name that is not there, and leaves the caller's places alone when it removes. A known DLL's section has rights 0xD; a missing or empty name is 0xC0000024, one of 32,767 characters and more 0xC0000106.
- *Checksums:* 0 in the header is not checked. An import table that cannot be read is 0xC0000221.
- *Load notices:* a function stays registered if its cookie cannot be written. Windows keeps it, and minwine now does too.
- *Resources and messages:* a level above 3 is 0xC00000F1; there is no directory below a language (0xC0000204); a list that fails counts nothing; `LdrFindResource`'s NULL information is 0xC0000005; flag 1 of a string is known.
- *Contexts:* a query looks at its flags (0xC00000EF), its class (0xC00000F1), a missing buffer with a size (0xC00000F2), and the lack of both room and a place for the size (0xC00000F4), in this order. A search among an extension's sections, or in a section that Windows has not, is 0xC0150001. A setting is 0xC0150008 in a context without settings and for a missing name, and 0xC000000D for a size without a place.

**Different from Windows, and left so.**
- Windows catches some exceptions that reach the caller here: a bad path or place of `LdrFindResource_U` and `LdrAccessResource` (0xC0000005 there), and what the callback of `LdrVerifyImageMatchesChecksum` raises (0xC0000221). ntdll has nothing yet that catches; this waits for its exception files (D1431).
- Windows raises where this answers: a wrong context in a query (0xC000000D here), `RtlFindExportedRoutineByName` with bit 0 of the address, a service tag query without a size, and `LdrGetDllHandleByName` without a name, which ends the process there.
- The program's own delay-load descriptor of the probe got NULL on Windows, listed in the image or not; here it is resolved.
- `LdrGetKnownDllSectionHandle` names no statuses of its own for a backslash in the name (0xC000003B there) and for `KnownDllPath`.
- `LdrVerifyImageMatchesChecksum` of a file that is cut off: at 128 and 200 bytes Windows says success, here 0xC000007B. If the imports are cut off, Windows reads what lies behind the file's view, and its answer changed from run A37 to A38; here it is always 0xC0000221.
- Windows leaves a reference, a section handle and a context's stack behind at a bad place for the answer. minwine does not; `m11_ntdll_loader own` checks that.
- A list below a language is a wrong argument here; Windows lists nothing. Entries of a damaged resource tree are read one by one, where Windows seems to halve the list, so it misses some that are found here.
- `LdrFindResourceEx_U` with flags stays `STATUS_NOT_SUPPORTED`, as do the context classes 4 with a file's index and 7. `LdrFindResource_U` compares names without regard to case; Windows compares them exactly. `RtlFormatMessageEx` does not write its parse context.
- ntdll refuses two things in place of kernelbase, which leaves them to it: a missing answer of the `FindActCtxSection…` functions, and flags of `QueryActCtxSettingsW`. Windows' ntdll accepts both; its kernel32 functions refuse them (run A38).
- The unload trace of `RtlGetUnloadEventTraceEx` is a second array on Windows. `RtlActivateActivationContextUnsafeFast` writes two words of the caller's frame less.
- `LoadLibraryEx` as a data file does not enter it in the table of `LdrAddLoadAsDataTable`; on Windows it does.
- `LdrVerifyImageMatchesChecksumEx`: Windows' `NtCreateSection` refuses rights and protections that minwine's takes.

**Not ntdll's, reported:** `GetProcAddress`, `LoadLibrary` of a DLL that is loaded and `FreeLibrary` answer on Windows while another thread is in a `DllMain`; here they wait. Windows gives load notices with the loader's lock free.

**Proof.** Old and new ntdll were compared line by line on random calls: 12 seeds, both widths, 281,376 lines, with a rule for each repair and none left without one. Wrong uses of the new types do not compile (19 of 19).

**Speed.** What takes and frees modules is as fast or a little faster. Reads of an image's headers cost 2 to 6 ns more, since bad memory in them is an answer now and no exception, and a walk through all modules costs the loader's lock. Medians of 7 interleaved runs, in ns:

| | 64 old | 64 new | 32 old | 32 new |
|---|---|---|---|---|
| find the module of an address | 3.3 | 5.2 | 4.0 | 7.9 |
| `LdrEnumerateLoadedModules` | 9.3 | 239 | 11.3 | 434 |
| `RtlImageNtHeader` | 1.1 | 3.4 | 1.3 | 3.2 |
| find a directory of an image | 1.5 | 5.0 | 2.1 | 5.1 |
| `RtlFindExportedRoutineByName` | 42.9 | 53.4 | 49.8 | 55.1 |
| `GetModuleHandleW` | 174 | 171 | 394 | 385 |
| `GetModuleHandleExW` by name, and free | 612 | 586 | 1,191 | 1,143 |
| the same by address | 258 | 235 | 430 | 403 |
| load and free winmm.dll | 41,506 | 41,146 | 63,022 | 63,497 |
| load and free a DLL that is loaded | 1,882 | 1,859 | 2,404 | 2,356 |
| `LdrFindResource_U` | 3.2 | 8.8 | 4.6 | 10.7 |
| `FindResource` and `LoadResource` | 12.8 | 18.4 | 15.4 | 25.0 |
| a system message | 150 | 148 | 225 | 227 |
| activate and deactivate a context | 22.3 | 29.6 | 34.3 | 41.6 |
| look up a DLL in a context | 60.8 | 65.1 | 88.6 | 91.0 |
| `QueryActCtxW`, basic | 14.6 | 18.1 | 31.8 | 36.5 |
| `LdrQueryProcessModuleInformation` | 759 | 886 | 1,232 | 1,292 |
| raise and handle an exception | 215 | 213 | 68.0 | 67.6 |

**Tests.** `m11_ntdll_loader`, `m11_ntdll_loader own` and their `m11_wow64_` forms. Windows passes the first in both widths (run A38). `m11_ntdll_loader_probe` asked for the rest. In `crates/runtime`: `a_module_that_another_thread_unloads_gets_no_reference`. Older tests that expected other statuses were changed to what the runs show: `ntdll_selfcheck`, `ntdll_m4`, `ntdll_resources_subset`, `ntdll_message_subset`, `ntdll_rtlmessage21_windows` and `m11_b_p04_loader_checks`.
