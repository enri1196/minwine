# Plan: types for the remaining guest DLLs, by four agents in parallel (M11)

- **Written:** 2026-12-27, on `claude/base-api-waves-3-7` with `fix/callback-arguments` merged.
- **Asked by the user (2026-12-27):** a plan for four parallel agents that use the type system in the
  remaining DLLs as `fix/callback-arguments` did.
- **Status:** a plan. It starts when the broad API work is in master, because that work changes
  almost every file named here.

## 1. Goal

A pointer, a handle, a callback, a COM object or a lock says in its type what it is, in every guest
DLL. The compiler then finds a wrong argument count, a pointer to the wrong structure, a field read
without its lock, and an object used after it was given back.

27 DLLs and three shared crates are done (D1330 to D1362). In nearly all of them, three quarters or
more of the pointer types are typed. In the DLLs below it is mostly a fifth or less. Converting the first ones
also found races, leaks and crashes, so expect to repair defects, not only to rename types.

**A DLL is done when:**
- its exports, COM methods and own functions take typed values;
- what is still a `Ptr`, an `SPtr` or a `u64` that holds an address is named in the decision, with
  the reason;
- its state is reached only through a lock's guard, or the decision says why it needs no lock;
- the checks of section 5 pass.

## 2. The work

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

**Not in this plan:**
- **vulkan-1.** Someone else works on it, and most of it is generated from `vk.xml`.
- **steamclient64.** Its 62,400 lines of thunks are written by `cargo xtask steam-gen`. Types there
  mean a change to the generator, which is a task of its own.
- **What is done already.** Reopen a converted DLL only for a defect.

## 3. Shared code

`guest-dlls/guest-common` is used by every DLL, so it is the one place where the agents meet.

1. **A change to guest-common is a commit of its own,** and goes to the common branch before the DLL
   that needs it. The other agents merge it the same day.
2. **Add, do not change.** A new handle type, interface list or atomic operation is free to add. A
   changed signature needs the lead's yes, with the callers that `codegraph_impact` gives.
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

Read these first: D682, D688, D1127, D1330, D1331, D1332, D1334, D1335, D1336, D1337, and D1358 and
D1362 as models of a finished one.

| what | how | from |
|---|---|---|
| an argument that points to something | `GuestPtr<T>` in the export's signature | D1332 |
| a handle | its own type (`Hwnd`, `Handle`, `HModule`, …) | D1330, D1336 |
| a callback | `GuestFn<F>`, with the SDK's signature, made in the export | D1330 |
| a COM object | `GuestPtr<IName>`, methods called by name | D1334 |
| an object the program holds, with a lock | the protected fields in a `GuestMutex` | D1331 |
| the DLL's own state | a `static` in an `RwLock` or a `SpinLock` | D1335 |
| something that must be given back | an owner that gives it back when dropped | D1362 |
| a word that several threads use in the program's memory | `load` and `store` of `GuestPtr` | D1337 |

**What stays a number:** sizes, flags, `WPARAM` and `LPARAM`, a value that is only passed on, a value
whose meaning another argument gives, parameters that nobody reads, and what host crates take.

**Rules that were learnt:**
- Interface lists and signatures come from Microsoft's `windows` crate or the SDK's documentation,
  never from mingw-w64's headers where those come from Wine (D1).
- `GuestPtr<T>` for a structure that the program may misalign is read as before: the types change no
  alignment rule.
- Never hold a lock while the program's memory is written or its callback runs, unless the old code
  did and the decision says why.
- An SRW lock taken twice by one thread hangs. A function that needs the lock takes the guard.
- Keep the size and the layout of every block that a program can see, with a `const` assert.
- Host crates (`crates/*`) keep plain addresses. The DLL converts where it calls them.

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

**Commits.** A big DLL is converted file by file or area by area, each a commit that builds in both
widths. A defect that is found gets its own commit, with a case that fails on the old DLL. A changed
behaviour gets its own decision.

## 5. Checks

For each commit: clippy for both widths, `cargo fmt`, `check-lints`, `check-guest-unsafe`,
`check-guest-binaries`, and the DLL's conformance cases.

For each DLL, before it is merged:

1. **The other DLLs' code is the same byte for byte,** in both widths, against the common branch. If
   a change to guest-common makes that impossible, the report lists the DLLs and why.
2. **Old against new.** A throwaway program calls the exports with good, wrong, missing and unreadable
   arguments, in both widths, and prints what they give. The output is the same with both DLLs, or
   each difference is a repair that is listed. Keep the old DLL set from the start of the work.
3. **Cases for what was repaired,** which fail on the old DLL. A case whose result is only documented
   or inferred says so.
4. **Speed,** for ntdll, kernelbase, the C runtimes' memory and string functions, user32's message
   loop and ole32's calls: the old and the new build in turns. `critical-section-contention` moves by
   up to 10 % with any change to ntdll (D324), so only interleaved runs count.

At the end of the whole task, once: `cargo xtask ci --release --without-math-reference`, and the
`nt_decode` fuzzer if ntdll's calls changed.

**Windows runs.** Repairs whose behaviour is inferred are collected per agent, with a probe program
each. They go into one run at the end. It needs the user's yes.

## 6. Working together

- **Branches.** `typed/a-nt`, `typed/b-kernel`, `typed/c-crt` and `typed/d-com-gui`, each in its own
  worktree. They are merged into `typed/guest-dlls` after each DLL. Nothing goes to master without
  the user's yes, and nobody pushes with force.
- **Decision numbers.** One decision per DLL or group of small ones: A D1420 to D1439, B D1440 to
  D1459, C D1460 to D1479, D D1480 to D1499. If the index is past D1419 when this starts, all four
  ranges move up together.
- **Generated files** (`docs/decisions/README.md`, `api/STATUS.md`) are not merged by hand. The
  lead makes them again after each merge.
- **The lead** reviews each DLL's diff, runs the whole conformance suite after each merge, and keeps
  the list of what is left. A second reader who has not seen the author's conclusions looks at
  ntdll, kernelbase and `object.rs`.
- **This PC.** Every command runs under the memory limit in `tools/env.sh` of the working folder. No
  window opens on the user's desktop, nothing plays sound, and no program runs in the default prefix.
- **codegraph** is required (CLAUDE.md), with `codegraph_impact` before each edit of a shared
  function, and every report lists the tools used.

**A report has:** the commits, the decisions, what is still a number and why, the defects found with
their cases, the byte comparison, the old and new outputs' line counts, the speed where it applies,
and what no Windows run has confirmed.

## 7. Prompt for each agent

Replace the letter, the branch and the numbers.

> You are agent **A** of `docs/plans/typed-guest-dlls.md`. Read the plan whole, then CLAUDE.md, then
> the decisions that section 4 names. Convert the DLLs of row A of section 2, in that order, on
> branch `typed/a-nt` in your own worktree. Your decision numbers are D1420 to D1439. Follow the
> shared-code rules of section 3 and run the checks of section 5 for each DLL. Stop after each DLL
> and report as section 6 says; go on when the lead has merged it. The codegraph section of CLAUDE.md
> is mandatory. No Wine code and no data derived from Wine. A function works or fails with the
> documented error: no fake success. Ask before a new dependency or a run on Windows. Do not push to
> master.

## 8. Order of the risks

1. **ntdll and kernelbase carry every program.** They come last in their lists, after the agent knows
   the style, and in small commits.
2. **A type that is wrong still compiles.** The signature is checked against the documentation when
   it is written, and the old-against-new comparison is what finds a slip.
3. **32-bit code.** A pointer-sized argument that becomes 8 bytes shifts all that follow. Build and
   compare both widths from the first commit.
4. **Defects hidden until now.** They are repaired in commits of their own, so that a conversion can
   be reviewed as one.
