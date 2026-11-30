# D587. The emulated Windows version moves to Windows 11 24H2, build 26100 (amends D9, D570, D574)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

minwine's target Windows version changes from Windows 10 22H2 (10.0.19045,
D9) to Windows 11 24H2 (10.0.26100). Where programs can tell, minwine behaves
like Windows 11 24H2. The user made this call on 2026-11-30, choosing to
switch now rather than after M9 or not at all.

**Context.**
- Windows 10 reached the end of support in October 2025; most gaming PCs
  run Windows 11.
- GitHub has no Windows 10 runner. Its `windows-2025` image (Windows Server
  2025, build 26100) shares Windows 11 24H2's code base, so with 26100 as the
  target the native runs observe the target directly. Under D9 they observed
  `windows-2022` (build 20348), with an inference where it and 19045 might
  differ (D570, D574).
- The bcrypt runs show what such inferences cost: Task 35's probe found 53
  algorithms on 26100 against 40 on 20348, a different `ChainingMode` size
  (32 against 64) and the key-encapsulation class accepted only on 26100
  (r1, r2; D574); Task 36's hash probe found an out-of-range
  `BCryptProcessMultiOperations` index ending the process on 20348 and
  succeeding on 26100 (r1 to r3).

**Decision.**
1. The target is 10.0.26100 (Windows 11 24H2). Native evidence comes from the
   `windows-2025` runner (the workflows' default). A run's build and update
   revision are recorded with it, as the observation manifests already do.
2. Server 2025 is a server SKU. Where a client-only Windows 11 feature could
   differ, the decision applying a run says so; the rule is "Windows 11 24H2
   behaviour, observed through Server 2025 where the two agree".
3. bcrypt (Tasks 35 to 39) re-bases now:
   - D570's and D574's rule (19045 by the SDK's NTDDI guards, 20348 as the
     base, 26100 the cross-check) is replaced: Task 35's run r1 (26100) is
     the base. `docs/m9-cng-matrix.tsv` is regenerated from r1 with nothing
     dropped, and `crates/cng`, `m9_bcrypt_object` and their evidence follow.
     Task 35 reopens to `[PROGRESS]` for this (plan protocol item 4).
   - The advertised list therefore gains SHA3-256/384/512, SHAKE128/256,
     CSHAKE128/256, KMAC128/256 (hash class, Task 36), CHACHA20_POLY1305
     (Task 37), and ML-KEM, ML-DSA and their Composite forms (Task 38). Each
     needs its primitives (RustCrypto crates at their newest version,
     release candidates included) recorded by its task; an algorithm with no
     usable primitive is an explicit blocker of that task, not a reason to
     drop it from the list.
   - Task 36 re-bases on its hash probe's 26100 run (r2); its uncommitted
     slice-2 drafts are revised before they are committed.
4. Everything else that encodes 19045 is re-baselined by a new M9 task of its
   own (Task 51 in `docs/m9-implementation-tasks.md`): the version minwine
   reports (PEB, `RtlGetVersion`, `KUSER_SHARED_DATA`, the registry's
   `CurrentVersion` values, D9, D31, D37, D59, D314), the API set schema
   (`api/apiset.txt` and the loader table, D18), the syscall reference
   (`api/reference/`), the Wine oracle's version setting and goldens (D17),
   and each earlier decision whose rule names 19045 (D47, D103, D174, D175,
   D304, D437, D493, D505 among them). Until Task 51 changes them, they keep
   reporting 19045; no task claims 26100 behaviour it has not changed.
5. `GetVersion(Ex)` and `VerifyVersionInfo` keep D59's 6.2.9200 answer
   without a compatibility manifest; it is the same on Windows 11.

**Consequences.** `docs/plan.md` §1 and §4.4 name the new target. Tasks 36
to 38 grow by the algorithms in item 3. Wine stays an oracle only; its
version setting changes with Task 51.

**Rules out.** Keeping 20348 as an evidence base for new work; dropping an
algorithm 26100 advertises because no crate covers it; a partial switch that
reports 26100 while behaving as 19045 where the two differ.
