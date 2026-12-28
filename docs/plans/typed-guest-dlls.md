# Plan: types for the remaining guest DLLs and the host crates, by four agents in parallel (M11)

- **Written:** 2026-12-27, on `claude/base-api-waves-3-7` with `fix/callback-arguments` merged.
- **Asked by the user (2026-12-27):** a plan for four parallel agents that use the type system in the
  remaining DLLs as `fix/callback-arguments` did. The same day the user widened it: typing for
  everything, the host crates too, because each conversion so far found races, illegal accesses and
  writes after free. The user also gave the procedure that converted the DLLs of
  `fix/callback-arguments`. Sections 4, 5 and 8 are that procedure, adapted to four agents.
- **Status:** a plan. It starts when the broad API work is in master, because that work changes
  almost every file named here.

## 1. Goal

Two goals of the same weight:

1. **Types.** A pointer, a handle, a callback, a COM object or a lock says in its type what it is, in
   every guest DLL and every host crate.
2. **Defects.** Every conversion is also a search for races, illegal accesses and use after free
   (section 5). A converted file whose defects were not looked for is not done.

The compiler then finds a wrong argument count, a pointer to the wrong structure, a field read
without its lock, and an object used after it was given back.

27 DLLs and three shared crates are done (D1330 to D1362). In nearly all of them, three quarters or
more of the pointer types are typed. In the DLLs below it is mostly a fifth or less. Converting the first ones
also found races, leaks and crashes, so expect to repair defects, not only to rename types.

**The work has three stages.** Stage 1 is the guest DLLs, stage 2 the host crates, stage 3 what a
generator writes or someone else holds (section 2). An agent that ends its stage 1 early starts its
row of stage 2.

**A DLL or a crate is done when:**
- its exports, COM methods and own functions take typed values;
- what is still a `Ptr`, an `SPtr` or a `u64` that holds an address is named in the decision, with
  the reason;
- its state is reached only through a lock's guard, or the decision says why it needs no lock;
- the steps of section 5 are done, with every shown defect repaired;
- its raw addresses are counted in `xtask/raw-addresses.txt` (D1407), so that none is added later without a
  reason;
- the checks of section 6 pass.

## 2. The work

### Stage 1: the guest DLLs

Untyped = uses of `Ptr` and `SPtr`, and `u64` parameters. The counts are a measure of size: some of
those numbers are right as they are. They include the type library work in oleaut32.

| agent | in this order | untyped | lines |
|---|---|---:|---:|
| **A** | bcryptprimitives, cryptsp, ncrypt, faultrep, ntdsapi, secur32, tbs; **advapi32**; **ntdll** | 6,280 | 49,100 |
| **B** | psapi, version, userenv, powrprof, wtsapi32, mpr, shfolder, cfgmgr32, sensapi, imagehlp, avrt, wsock32, iphlpapi; **ws2_32**; **kernel32**; **kernelbase** | 5,950 | 47,900 |
| **C** | vcruntime-eh, vcruntime140, vcruntime140_1; **crt-text**; **ucrtbase**; **msvcrt**; **shcore**; **shlwapi**; icacls, regsvr32, msiexec, steam-helper | 6,510 | 42,200 |
| **D** | `object.rs` (section 3); **combase**, **ole32**, **oleaut32**; usp10, dwmapi, msimg32, winspool, msacm32, msftedit, uiautomationcore, display-class, atiadlxx, amdxc64, the xinput DLLs, d3dcompiler_47; **gdi32**; **user32** | 6,590 | 79,400 |

The bold ones are most of the work. The small DLLs come first where they stand first, so that each
agent learns the style and the checks on something that is quick to review.

**Agent D has the most lines.** If another agent finishes first, it takes gdi32 and the small display
DLLs from D. The lead says so to both; nobody takes a DLL without that.

**Why these groups.** Each pair that shares code is with one agent: kernelbase and kernel32, the C
runtimes and their two shared crates, ole32 and combase, gdi32 and `display-class`. Two agents never
edit the same DLL.

### Stage 2: the host crates

Untyped = uses of `Ptr`, and `u64` values whose name says that they are an address or a handle, tests
left out. The count is a guess from names, so each agent makes its own list first.

| agent | in this order | untyped | lines |
|---|---|---:|---:|
| **A** | guest-mem, heap-core; **nt-types** (the pointers inside its structures); **nt-abi**; **rtl** | 2,340 | 71,000 |
| **B** | pe-core, pe, loader, platform; **sys**; gateway; **runtime** | 670 | over 75,800 |
| **C** | registry, winsock, http-client; **nt-layer** | 370 | over 73,000 |
| **D** | cng, certs, rpc, crt, winmm, gdi, ole-core, automation, shell, media, wasapi, dsound, display, com, the msi crates, and every crate that no row names | 520 | over 200,000 |

- **A goes first with guest-mem and nt-types,** which all others use. B, C and D merge them before
  they begin. An agent that is free before then helps with stage 1.
- **D's lines are mostly tables and arithmetic** (142,900 are `crt`), not addresses.
- Stage 2 changes what the DLLs call in `rtl`, `crt`, `cng` and the like. The DLL's side changes in the
  same commit, whoever converted that DLL.

### Stage 3: generated code, and what others work on

- **steamclient64, steam-abi, steam, steam-sys.** `cargo xtask steam-gen` writes most of it, so the
  types go into the generator. The hand-written part is converted as in stages 1 and 2.
- **vulkan-1 and crates/vulkan.** Most is generated from `vk.xml` by `xtask/src/vkgen.rs`. Someone else
  works on them, so this starts when that work is merged, and the user says so.

**After the typing work:** a program's own `IMarshal` in combase, planned in `com-own-marshalers.md` (the user,
2026-12-28).

**What is done already** is reopened only for a defect.

## 3. Shared code

`guest-dlls/guest-common` is used by every DLL, so it is the one place where the agents meet.

1. **A change to guest-common is a commit of its own,** and goes to the common branch before the DLL
   that needs it. The other agents merge it the same day.
2. **Add, do not change.** A new handle type, interface list or atomic operation is free to add. A
   changed signature needs the lead's yes, with the callers that `codegraph_impact` gives.
   **A repair that needs a change of shared code or of another DLL needs the user's yes.** The agent
   tells the lead what, why and who is affected, the lead asks, and the agent goes on with the rest.
3. **Who adds what.** The first who needs a type adds it, after a search for one that exists. These
   have an owner, because several DLLs need them:

| type | owner | place |
|---|---|---|
| registry key, token, service, LSA and event log handles | A | `handle.rs` |
| `UNICODE_STRING`, `OBJECT_ATTRIBUTES`, `IO_STATUS_BLOCK` as `GuestPtr` targets | A | `crates/nt-types`, if not there |
| module, file, find and console handles; sockets | B | `handle.rs` (`HModule` exists) |
| C locale, `FILE`, and the calls of `qsort`-like callbacks | C | `crt-text` |
| GDI and menu, icon, cursor and accelerator handles | D | `hwnd.rs` or `handle.rs` |
| `IStream`, `IStorage`, `IDataObject`, `IMoniker` and the other OLE interfaces | D | `com/` |

**Two COM layers become one.** guest-common has `com.rs` (`interface!`, D1334) and the older
`object.rs` (`Com`, `Class`, `Shared`, `Weak`), whose `Com` is an address without an interface.
combase and ole32 are built on it. Agent D starts with it:
- `Com` gets the interface as a parameter, `Com<IStream>`, and keeps owning one reference;
- the methods are called through `interface!`;
- `Class`, `Shared` and `Weak` stay.

This is a design choice, so D writes its decision first and waits for the lead's review before
converting ole32. Agent C needs `IStream` for shcore, late in its list, and takes D's.

## 4. How a DLL is converted

Read these first: D1127 (the widths of pointers and handles), D682, D688, D1330, D1331, D1332, D1334,
D1335, D1336, D1337, and D1362, the latest conversion. The models are `guest-dlls/wintrust` and
`guest-dlls/crypt32`.

| what | how | from |
|---|---|---|
| an argument that points to something | `GuestPtr<T>` in the export's signature | D1332 |
| a handle | one type for each kind (`handle_types!`; `Hwnd`, `Handle` and `HModule` exist) | D1330, D1336 |
| a status | `NtStatus`, or the DLL's own enum of what it answers | D1361 |
| a callback | `GuestFn<F>`, with the SDK's signature, made in the export | D1330 |
| a COM object | `GuestPtr<IName>`, methods called by name | D1334 |
| an object the program holds, with a lock | the protected fields in a `GuestMutex` | D1331 |
| the DLL's own state | a `static` in an `RwLock` or a `SpinLock` | D1335 |
| something that must be given back | an owner that gives it back when dropped | D1362 |
| a word that several threads use in the program's memory | `load` and `store` of `GuestPtr` | D1337 |

**What stays a number:** sizes, flags, `WPARAM` and `LPARAM`, a value that is only passed on, a value
whose meaning another argument gives, and parameters that nobody reads. In stage 1 also what host
crates take.

**How the code reads:**
- **The signature takes the type.** Exports, imports and the DLL's own functions all do. A function that
  takes a `u64` and converts it in its first line is not converted.
- What must be released has an owner with `Drop`. What is locked is reached through a guard, taken on its
  own line: `let state = this.lock();`.
- Methods, not free functions. Enums and named structures, not flags and tuples.
- Memory comes from `ProcessHeap`. Look in guest-common and the shared crates before writing a helper.
- `unsafe` is only in `ptr.rs` and `imports.rs`.
- A large file is split by what its parts are responsible for.
- What an argument is, and whether it is In or Out, comes from Microsoft's documentation, never from Wine.

**Rules that were learnt:**
- Interface lists and signatures come from Microsoft's `windows` crate or the SDK's documentation,
  never from mingw-w64's headers where those come from Wine (D1).
- `GuestPtr<T>` for a structure that the program may misalign is read as before: the types change no
  alignment rule.
- Never hold a lock while the program's memory is written or its callback runs, unless the old code
  did and the decision says why.
- An SRW lock taken twice by one thread hangs. A function that needs the lock takes the guard.
- Keep the size and the layout of every block that a program can see, with a `const` assert.
- In stage 1 the DLL converts where it calls a host crate that still takes plain addresses. Stage 2
  takes these conversions out again.

**Special to the big ones:**
- **ntdll** imports nothing, and part of it runs before there is a heap, or while the loader lock is
  held. Its locks are its own functions, so `guest_mutex!` and `srw_locks!` need a form over them.
  `stubs.rs` is the raw call layer: its `u64` slots are the ABI of `docs/abi.md` and stay. The
  exception, unwinding and context code reads registers, which are numbers until they are used.
- **kernelbase and kernel32:** `GetProcAddress` gives a number. `GuestFn` is made where it is called.
- **the C runtimes:** `crt-text` serves two DLLs, so its signature changes land with both of them.
  `printf`-like functions take a variable argument list, which stays an address in one type.
- **user32:** `WPARAM` and `LPARAM` mean something else for each message. Convert at the message's
  arm, not in the window procedure's signature. `props.rs` and part of `focus.rs` are done (D1330).

**The host crates.** They do not run in the program, so their types say other things:

| what | how | what it prevents |
|---|---|---|
| an address in the program | `guest_mem::GuestPtr<T>`, read and written through `GuestMemory` | the wrong structure, a missing check |
| an address in minwine's own memory | its own type, never the same as the program's | using one for the other, above all with a 32-bit program |
| a pointer field in a structure of the program | `BuffPtr<T>` in `nt-types` | a structure read as another |
| process and thread ids | the program's and Linux's are two types | a signal or a lookup for the wrong one |
| lengths | bytes and UTF-16 units are two types where both occur | a buffer half or twice as long |
| a file descriptor | `OwnedFd` or `BorrowedFd`, no raw number outside `sys` | use after close, and a number used again |
| state that a lock guards | inside the lock, reached through the guard | a field read without it |
| a mapping, a thread, a registration | an owner that gives it back when dropped | leaks and use after unmapping |

- **Read the program's memory once.** Another of its threads can change a value between the check and
  the use. Copy the structure, check the copy, use the copy.
- `docs/abi.md` stays as it is: the 64-bit slots of a call are numbers until `nt-abi` decodes them.
- `unsafe` stays in `crates/sys` (D92). A new type is no reason to move it.
- `crates/rtl` works in both worlds through its `Memory` trait and `At<T>`. Keep that, and make its
  public functions take `At<T>`.

A proposal for the types that several crates share is a decision of agent A, reviewed by the lead before
the others use it.

## 5. The steps for each DLL

A group of small DLLs goes through them as one. A big DLL goes through them once for each area, such as
user32's edit control, so that each part can be reviewed.

**0. Before the start.** Fetch, and check that no other remote branch changes this DLL and that the
decision number is free. If either is taken, stop and tell the lead.

**1. Read the whole DLL and its callers.** Ask of each `u64`: what is it, who owns it, who frees it, which
lock protects it, and can it change between two uses?

**2. List the suspected defects,** before changing anything:
- races: state that several threads reach without the same lock, and locks taken in two orders;
- double reads: a value of the program's checked once and read again for the use;
- use after free: a callback that destroys the object it was called for, two threads that close one handle;
- leaks on error paths, and what a failure in the middle leaves behind;
- values cut short, and sizes that overflow, in both widths;
- arguments that are ignored;
- calls into the program, or out of the DLL, while a lock is held.

**3. Show them on the old DLL first.** Write a guest program, 64-bit and 32-bit, and run it before the
conversion. A test of a race must fail there nearly every run: hold the window open with a callback, a
guard page or a slow file until it does. A suspicion that the program refutes leaves the list. One that
cannot be shown stays, marked "found by reading only".

**4. Save the old DLL, then convert.** A defect's repair is a commit of its own where the code allows it.
Where the type itself is the repair, such as an owner or a guard, the commit's message names the defect.

**5. Prove it:**
- the new tests pass, in both widths;
- **misused types no longer compile:** the wrong handle, a pointer to another structure, a field without
  its guard. Try one of each kind in a scratch file, keep the compiler's errors for the report, and
  commit none of it;
- **old and new give the same answers** for many random inputs, good and bad, in both widths, but for the
  repaired defects. D1362 took 9,000 inputs for 64-bit and 3,000 for 32-bit;
- **the other DLLs' code is the same byte for byte.** If a change to guest-common makes that impossible,
  the report lists the DLLs and why;
- **speed,** where it counts: ntdll, kernelbase, the C runtimes' memory and string functions, user32's
  message loop, ole32's calls. Old and new take turns, because `critical-section-contention` moves by up
  to 10 % with any change to ntdll (D324).

**6. Write it down.** Conformance cases in both widths, the decision, `api/status.txt`, `docs/status.md`.
Then the DLL's cases and their neighbours 5 times, commit, push the agent's own branch, and report.

**In a host crate** the steps are the same, with unit tests in place of guest programs where the program
cannot reach the code. The host crates' tests also run once under AddressSanitizer, with the nightly that
`fuzz/` pins. ThreadSanitizer finds races in `runtime`, `nt-layer` and `sys`. It needs that nightly's
`rust-src` component, which this PC does not have (2026-12-27): ask the user before installing it.
Neither tool can look into a guest DLL.

**A defect in another agent's file** is reported to the lead, with file, line and how it happens.

## 6. Checks

**For each commit:** it builds in both widths; clippy for both, `cargo fmt`, `check-lints`,
`check-guest-unsafe`, `check-guest-binaries`, and the DLL's conformance cases.

**For each merge,** by the lead: the whole conformance suite and all host tests, and the suite once more with
the DLLs of `cargo xtask guest-dlls --release --fill-freed`, whose heap overwrites what is freed and checks it
when it is used again (D1406). Such a set is for tests alone and is never shipped. The lead also records the
DLL's raw addresses: `cargo xtask check-lints --record-raw-addresses <dll>` (D1407).

**Raw addresses.** `check-lints` fails when a finished DLL gains one. A line that needs one ends with
`// raw-address: <why it has to be a number>`.

**For each host crate,** besides its tests: `check-nt-layer-deps`, `check-platform-deps`, the fuzz targets
that read the crate (`nt_decode`, `pe_parse`), and the speed of `runtime`, `nt-abi`, `nt-layer` and `rtl`:
a type must cost nothing.

**At the end of each stage,** once: `cargo xtask ci --release --without-math-reference`, and the
`nt_decode` fuzzer if ntdll's calls changed. It is not run for each DLL: with four agents on one PC, runs
of it would take most of the time.

**Windows runs.** The user approved them for this work on 2026-12-27, wherever a doubt about Windows
arises. So a doubt is settled by a run, not left as inferred:
- the agent writes a probe that only observes, as CLAUDE.md says ("Observing Windows and native runs"), runs
  it under minwine first, commits and pushes it;
- **the agent starts the run itself** (the user, 2026-12-27: runs are preferred to any comparison with
  Wine), on its own branch, and reads the answer before it reports:

  ```sh
  gh workflow run m11-three-games-windows.yml --ref typed/<branch> -f probes="<program> <program>" -f seconds=120
  ```

  The input `probes` takes any program of `tests/guest-progs` by its name, and only those are built. The
  self-checking tests of the repaired defects run there too: one that fails on Windows is wrong;
- the output is filed unedited in `docs/m11-evidence/typed/<letter><n>/`, with a `README.md` that names the
  run, the commit and the question. A failed run keeps its number;
- questions that belong together go into one run. This is for the typing work alone, and for no workflow
  but this one;
- the repair follows what Windows shows, before the DLL is merged where that is possible;
- what no run can show, or has not shown yet, is marked as inferred in the code, the case and the decision.

## 7. Working together

- **Branches.** `typed/a-nt`, `typed/b-kernel`, `typed/c-crt` and `typed/d-com-gui`, and for stage 2
  `typed/a-base`, `typed/b-runtime`, `typed/c-nt-layer` and `typed/d-host`, each in its own
  worktree. They are merged into `typed/guest-dlls` after each DLL. Nothing goes to master without
  the user's yes, and nobody pushes with force.
- **Decision numbers.** One decision per DLL or group of small ones: A D1420 to D1439, B D1440 to
  D1459, C D1460 to D1479, D D1480 to D1499. If the index is past D1419 when this starts, all four
  ranges move up together. Stage 2 gets new ranges from the lead.
- **Generated files** (`docs/decisions/README.md`, `api/STATUS.md`) are not merged by hand. The
  lead makes them again after each merge.
- **The lead** reviews each DLL's diff, runs the whole conformance suite after each merge, and keeps
  the list of what is left. A second reader who has not seen the author's conclusions looks at
  ntdll, kernelbase and `object.rs`.
- **This PC.** Every command runs under the memory limit in `tools/env.sh` of the working folder. No
  window opens on the user's desktop, nothing plays sound, and no program runs in the default prefix.
- **codegraph** is required (CLAUDE.md), with `codegraph_impact` before each edit of a shared
  function, and every report lists the tools used.

**A report has,** in plain words and short:
1. before and after: two or three functions with their full signatures;
2. the defects: what happened, to whom, and which test shows it on the old DLL;
3. what was checked, with numbers: cases, random inputs, runs of the race test, bytes compared, speed;
4. what failed or was not run;
5. what is left: what is still a number and why, what is inferred, what needs the user's yes.

## 8. Prompt for each agent

| | agent A | agent B | agent C | agent D |
|---|---|---|---|---|
| branch, stage 1 | `typed/a-nt` | `typed/b-kernel` | `typed/c-crt` | `typed/d-com-gui` |
| decisions, stage 1 | D1420 to D1439 | D1440 to D1459 | D1460 to D1479 | D1480 to D1499 |

Replace what is in angle brackets.

> You are agent **<A>** of `docs/plans/typed-guest-dlls.md`. Convert the guest DLLs of row <A> of stage 1,
> in that order, to meaningful types, repair the defects this surfaces, then commit and push to
> `<typed/a-nt>`. Record each DLL, or group of small ones, as a decision from <D1420 to D1439>.
>
> **Set-up.** Work in your own worktree, from `typed/guest-dlls`, which has the shared types. Read
> CLAUDE.md first and follow it, the codegraph rules above all. Then read the whole plan, and D1127 and
> D1362. Use `guest-dlls/wintrust` and `guest-dlls/crypt32` as models. Before each DLL, check that no other
> remote branch changes it and that the decision number is free. If either is taken, stop and tell me.
>
> **Types.** Section 4. No bare `u64` or `Ptr` for something that has a meaning, in the exports, the
> imports and the DLL's own functions. The signature takes the type; do not convert inside. Owners with
> `Drop`, guards on their own line, methods, enums and named structures.
>
> **Steps.** Section 5, in its order. Finding races, double reads, leaks and use after free is half of the
> task. List what you suspect before you change anything, and show it on the OLD DLL first. A race test
> must fail there nearly every run. Save the old DLL, convert, then prove it: the new tests pass, misused
> types no longer compile, and old and new answer the same on many random inputs but for the repaired
> defects.
>
> **Limits.** No unrelated refactors. If a repair changes shared code or another DLL, tell me and wait for
> the answer to that part. No Wine code and no data derived from Wine. A function works or fails with the
> documented error: no fake success. When you doubt what Windows does, write a probe and run it on
> Windows, as section 6 says. Mark what stays inferred. No new dependency and no installation without a yes. No `cargo xtask ci`: I run it. Push only your own branch,
> never with force.
>
> **Report** after each DLL as section 7 says, and go on with the next when I have merged it.

## 9. Order of the risks

1. **ntdll and kernelbase carry every program.** They come last in their lists, after the agent knows
   the style, and in small commits.
2. **A type that is wrong still compiles.** The signature is checked against the documentation when
   it is written, and the comparison of old and new is what finds a slip.
3. **32-bit code.** A pointer-sized argument that becomes 8 bytes shifts all that follow. Build and
   compare both widths from the first commit.
4. **Defects hidden until now.** They are repaired in commits of their own, so that a conversion can
   be reviewed as one.
