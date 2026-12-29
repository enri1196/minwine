# D1429. M11: ntdll's security, name and registry helpers read the program's memory once

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The SIDs, access lists, security descriptors, tokens, object security, boundary descriptors, names, growing strings and registry helpers of ntdll.dll take and give typed pointers, handles, callbacks and statuses. What a call needs of the program's SIDs, lists and descriptors it copies once into the process heap (`copies.rs`), and `rtl` reads the copy. It is the fifth of eight groups of ntdll (D1425 to D1432). It amends D1273, D1277, D1401, D1416, D1417 and D1428.

**What was wrong.** Each was shown on the DLL before by `m11_ntdll_security`, in both widths unless it says otherwise:
- *Written past a block or a buffer.* A size was taken in one pass over the program's memory and the bytes written in another, so what grew in between went past the end: `RtlConvertSidToUnicodeString` (a text of 322 bytes in a block of 72), `RtlCopySidAndAttributesArray`, `RtlCopySecurityDescriptor`, `RtlNewSecurityObject` and `RtlSetSecurityObject` (492 bytes in a block of 92), `RtlCreateAndSetSD`, the claim of `RtlAddResourceAttributeAce`, and `RtlMultiAppendUnicodeStringBuffer` (394 bytes behind the program's buffer). `RtlMakeSelfRelativeSD` and `RtlQuerySecurityObject` wrote behind the program's buffer.
- *A SID with another count than its size:* one of about 1,400 copies by `RtlCopySid` while another thread changed the SID. `RtlEqualSid` read past the end of the SID (seen in 64 bits only: it is a race of two seconds).
- *A bad pointer of the program's* left a block, a key or a token handle behind in 34 of the test's calls, among them `RtlAdjustPrivilege`, `RtlAcquirePrivilege`, `RtlCheckTokenMembershipEx`, `RtlNewSecurityObject`, `RtlCreateUserSecurityObject`, `RtlQueryRegistryValues` (also when its routine raises), `RtlWriteRegistryValue` and `LdrQueryImageFileKeyOption`.
- *An exception in place of an answer:* `RtlValidSid`, `RtlValidAcl` and `RtlValidSecurityDescriptor` raised for memory that cannot be read; Windows answers FALSE. `RtlLengthSecurityDescriptor(NULL)` answered 0x14 in 32 bits.
- `RtlAddResourceAttributeAce` had added its entry when a bad place for the length raised.
- *By reading only:* a panic, which ends the process, in the integrity level of a SID that grows (`RtlSidDominates`) and in `acl::valid`; `RtlDeleteAce` and `RtlQueryInformationAcl` subtracted two reads of a list from each other; `RtlConvertToAutoInheritSecurityObject`'s two passes; `RtlGetPersistedStateLocation` measured a path and then copied it; a growing string's new block was lost if its old one could not be read; `RtlDefaultNpAcl` lost its list at a bad place.

**Rules.**
- A copy's own header says how long it is: it is written over what the second read brought (`copies::copy_to`).
- An unreadable part raises as before, and the copy frees its block with the call's frames (`ptr::keeping`). Where Windows answers with a status, the whole copy is made under one `ptr::attempt`.
- What the program gets is made whole before it is written, and named last.
- A body of `ptr::keeping` does not change which memory, handles or locks its owner has: the compiler does not know that an access of the program's memory may end the body, and may store the change after it. A body that collects parts between such accesses is one of `ptr::building`'s (new in guest-common). It can read its owner, and changes it only by `Building::change`, which has an empty `asm!` before and after the change that may read and write the owner, as far as the compiler knows. So each change is stored before the next access and not before the last one. Assigning past it does not compile.
- The registry's query rules stay in `rtl::regquery`; the keys and blocks that they take belong to a value in ntdll (`Asking`), which gives them back also when the program's routine raises.
- A `Path` that is a key's handle when `RTL_REGISTRY_HANDLE` says so is a type of its own (`PlacePath`).

**Answers as native runs A40 to A45 show them** (`docs/m11-evidence/typed/`), changed here:
- *Validity:* a SID is read to the last sub-authority that its header counts, a list as far as its entries' headers go. A SID that cannot be read is one that is not valid (0xC0000078) for the functions that add an entry, `RtlConvertSidToUnicodeString`, `RtlSidDominates` and `RtlAddSIDToBoundaryDescriptor`; `RtlCheckTokenMembershipEx` answers 0xC0000005, and 0xC0000079 for NULL. A list whose entries cannot be read is 0xC000000D for `RtlAddAce` and 0xC0000077 for `RtlAddAccessAllowedAce`; for the others see below.
- *Lists:* `RtlGetAce` and `RtlFirstFreeAce` go by the entries' sizes alone. `RtlFirstFreeAce` answers TRUE and no place when the last entry ends behind the list. `RtlGetAce` refuses a list of revision 9. `RtlSetInformationAcl` does not look at the entries.
- *Descriptors:* `RtlCopySecurityDescriptor`, `RtlMakeSelfRelativeSD`, `RtlAbsoluteToSelfRelativeSD`, `RtlSelfRelativeToAbsoluteSD` and `SD2`, `RtlLengthSecurityDescriptor`, `RtlSetControlSecurityDescriptor`, `RtlQuerySecurityObject`, `RtlSetSecurityObject` and `RtlNewSecurityObject` do not look at the revision, and the result has it. The copy of an absolute descriptor is absolute. `RtlMakeSelfRelativeSD` and `RtlAbsoluteToSelfRelativeSD` store the length only when the buffer is short. `RtlMakeSelfRelativeSD` and `RtlCopySecurityDescriptor` raise for NULL; `RtlSelfRelativeToAbsoluteSD2` answers 0xC00000EF.
- *Entries:* `RtlCreateAndSetSD` raises for an entry's SID that cannot be read, NULL too, and leaves the place for the descriptor alone. It does not look at the owner and the group: ones that cannot be read are no error (run A45). The DLL before raised for all of these but an entry's NULL, which was 0xC0000078.
- *Objects:* `RtlSetSecurityObject` raises for no object and no change, answers 0xC00000E7 for an absolute object, and a list keeps the room behind its entries, in `RtlQuerySecurityObject` too. advapi32's private objects have the same rules (D1417) and get that room as well.
- *Tokens:* `RtlAdjustPrivilege` with a bad place for the old state raises when the privilege is changed already.
- *Claims:* `RtlAddResourceAttributeAce` refuses NULL as the place for the length before it looks at the SID, and sets the length to 0 first.
- *Registry:* `RtlOpenCurrentUser` answers a bad place with 0xC0000005. `LdrOpenImageFileOptionsKey` stores 0 when there is no key.

**Different from Windows, and left so.**
- Windows leaves blocks, keys and handles behind at a bad pointer, copies a SID whose count is not that of its size, writes behind a buffer, and damages its heap in two of the tests. minwine does not; `m11_ntdll_security own` checks that.
- `RtlAppendPathElement` leaves the string as it was when the element cannot be read; on Windows it has its new length by then.
- `RtlFindAceByType` finds nothing in a list whose second entry has `AceSize` 0. On Windows the 64-bit one does so too, the 32-bit one finds it.
- A descriptor with a part that its header sends out of the memory there is raises in `RtlReplaceSidInSd`, `RtlNewSecurityObject`, `RtlSetSecurityObject`, `RtlQuerySecurityObject`, `RtlSelfRelativeToAbsoluteSD` and `RtlConvertToAutoInheritSecurityObject`, also where the call refused it for another reason before or did not need the part: all of it is copied first. What Windows does with these is not known for each.

**Inferred.** That a list keeps its room in advapi32's private objects too: only ntdll's functions were asked. That the other functions that append an entry (denied, audit, object, compound, label and access filter entries) answer 0xC0000077 for a list whose entries cannot be read, as `RtlAddAccessAllowedAce` does. That the descriptor of `RtlCreateAndSetSD` is an absolute one in one block with its lists, with the program's own owner and group (it was self-relative): run A45 shows that they are not read, not what the descriptor has. That `RtlCreateUserSecurityObject` raises for an entry's SID as `RtlCreateAndSetSD` does; for its owner and group it raises when the object is made of the descriptor. That two threads which replace one object's descriptor, or one boundary descriptor, must take turns, since both free the old one. `RtlCheckPortableOperatingSystem` still answers success when its key cannot be opened for another reason than that it is missing (D1277).

**As before, and not asked:** `RtlConvertToAutoInheritSecurityObject` answers 0xC0000058 for a descriptor of revision 2. `RtlSelfRelativeToAbsoluteSD2` stores the length always. `RtlAddResourceAttributeAce` raises for a list of which only the header can be read.

**Completes D1428:** the freed-memory run and the comparison of the loader group after its last two repairs, which it left open: 100,000 random calls in each width over 17 functions, on images with damaged headers, exports and resources, answer the same before and after those repairs but for 412 and 435 searches among an extension's sections, which are 0xC0150001 now as in run A38. This job changes none of these answers. On the DLL that fills freed memory the loader group's cases fail only where they fail on the DLL before too: `name.by-name` and `delay.resolved` want a number of rounds in a given time, which a debug build of the host on four processors does not always reach.

**Proof.** This paragraph and the table below are of commit 2c47ca89, before the repairs of the review. Old and new ntdll were given the same 200,000 random calls in each width, over more than 90 functions, with damaged headers and pages missing. 15,204 of the 64-bit calls and 15,311 of the 32-bit ones differ. Half of these is a length that is no longer stored when the buffer is large enough or that is set to 0 first, a sixth another revision, a fifth an absolute descriptor or a list's room, a tenth a pointer to nothing, and the rest are malformed lists and parts that lead out of the memory. Of the calls 632 and 580 ended the test program itself, on both DLLs, and compare nothing. Five changes had no rule. They were errors of the conversion and are repaired; four have a test (`sd-partly`). Wrong uses of the new types do not compile (20 of 20).

The repairs (`ptr::building`, and `RtlCreateAndSetSD` as run A45) were compared with 2c47ca89 by 50,000 random calls in each width of the eight functions that they change. Seven answer the same. `RtlCreateAndSetSD` differs in 563 of 8,441 calls: 366 succeed where the owner or the group is no SID, and 197 raise for an entry's SID that cannot be read. In 136 of these another entry is malformed too, which was 0xC000000D: all SIDs are read first now. What Windows does with two errors in one call was not asked. The code of the other DLLs is the same as at 2c47ca89. The machine code of a claim's copy (`OwnClaim::fill`) has, in both widths, the stores of the name and of the list's length before the next read of the program's memory. It had them there at 2c47ca89 too: the defect was one of what the compiler may do, and no test failed.

**Speed.** Reading once costs one or two blocks of the process heap: a call that takes a descriptor or a list is 0.1 to 0.5 µs slower in 64 bits and up to 0.8 µs in 32. An answer for memory that cannot be read costs 20 to 30 ns for the guard. `RtlAdjustPrivilege` is a tenth slower and `RtlLocaleNameToLcid` 19 ns; `RtlNewSecurityObject` takes 40% less, and what asks the registry or a token's groups is as fast as before within 5%. Medians of 9 interleaved runs, in ns (after the repairs `RtlNewSecurityObject` and `RtlQueryRegistryValues` were measured again, and are as fast):

| | 64 old | 64 new | 32 old | 32 new |
|---|---|---|---|---|
| `RtlValidSid` | 2.1 | 28.0 | 1.4 | 19.2 |
| `RtlEqualSid` | 9.1 | 6.6 | 14.0 | 5.7 |
| `RtlCopySid` | 4.5 | 5.3 | 6.0 | 6.6 |
| `RtlConvertSidToUnicodeString` | 152 | 132 | 387 | 286 |
| `RtlConvertSidToUnicodeString`, new string | 173 | 156 | 432 | 345 |
| `RtlValidAcl`, 4 entries | 20.7 | 114 | 21.7 | 146 |
| `RtlGetAce`, the 4th | 6.7 | 4.3 | 6.9 | 11.6 |
| `RtlAddAccessAllowedAce` and `RtlDeleteAce` | 63.4 | 191 | 73.4 | 294 |
| `RtlValidSecurityDescriptor` | 26.9 | 141 | 30.3 | 199 |
| `RtlLengthSecurityDescriptor` | 7.5 | 3.7 | 8.4 | 3.4 |
| `RtlMakeSelfRelativeSD`, the length | 8.0 | 5.1 | 10.2 | 6.4 |
| `RtlMakeSelfRelativeSD` | 37.5 | 338 | 42.4 | 504 |
| `RtlCopySecurityDescriptor` | 63.5 | 434 | 91.5 | 726 |
| `RtlQuerySecurityObject` | 134 | 423 | 162 | 581 |
| `RtlNewSecurityObject` and delete | 4,799 | 2,744 | 11,462 | 6,689 |
| `RtlSetSecurityObject` | 329 | 800 | 334 | 1,110 |
| `RtlCheckTokenMembership` | 5,791 | 5,567 | 9,573 | 9,699 |
| `RtlAdjustPrivilege` | 796 | 860 | 1,551 | 1,722 |
| `RtlGUIDFromString` | 39.8 | 40.8 | 36.7 | 39.5 |
| `RtlStringFromGUIDEx` | 41.5 | 31.4 | 41.0 | 27.6 |
| `RtlLocaleNameToLcid` | 36.5 | 55.4 | 37.0 | 55.3 |
| `RtlLcidToLocaleName` | 21.5 | 21.3 | 40.7 | 34.2 |
| `RtlIsNameLegalDOS8Dot3` | 48.6 | 45.7 | 55.2 | 53.2 |
| `RtlAppendPathElement` | 122 | 47.0 | 151 | 73.1 |
| `RtlQueryRegistryValues`, 2 values | 3,993 | 4,158 | 26,084 | 26,404 |
| `RtlOpenCurrentUser` | 4,677 | 4,494 | 7,084 | 7,012 |

**Tests.** `m11_ntdll_security`, `m11_ntdll_security own` and their `m11_wow64_` forms. Windows passes the first in both widths (run A44; in A43 one check was wrong in the test), but for its part `sd-places`, which came after and checks what run A45 shows. `m11_ntdll_security_probe` and `m11_ntdll_sd_probe` asked for the rest. The parts `acl-midway`, `sd-midway` and `registry-midway` have calls that fault at their last part: a claim's last value, the last entry's SID, a creator after a good parent, the last object type, a descriptor that cannot be written, and a registry routine in its third entry and in a subkey. In `crates/rtl`: `strbuf`'s and `regquery`'s unit tests.
