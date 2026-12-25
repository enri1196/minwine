# Handoff: broad Windows API support, waves 3 to 7

For the session that continues `base-api-breadth.md`. Written on 2026-12-25 by the session that did
waves 1 and 2, which stopped that day before P04 was merged: the session for waves 3 to 7 takes over all of it. Deleted at close-out with the ledger files and `base-api-tools/`.

Ready for waves 3 to 7: no. What is missing is in "What is left of wave 2".

## State

| Wave | Packages | State |
|---|---|---|
| 0 | tools, baseline, D1160 | done |
| 1 | P01 (245 of 245), P02 (107 of 108), P03 (157 of 160) | merged |
| 2 | P06 (46 of 53), P08 (124 of 133) | merged |
| 2 | P04 (226 of 265) | written, on `wp/P04`; not merged. See "What is left of wave 2" |
| 3 | P05, P10, P16 | started and paused, not merged. See "Work begun" |
| 4 to 7 | the rest | not started |

`python3 docs/plans/base-api-ledger.py --left` counts what each package lacks. Do not run the script
without `--left`: it would rewrite the ledger, which is fixed.

## What is left of wave 2

In this order, on `claude/pensive-lamport-cnuqrr` at a clean checkout:

1. **Finish P04** (`wp/P04`, `64ca49fe`, D1167; D1168 is unused). It already contains `0990e4e2`, so
   `git diff 0990e4e2 origin/wp/P04` is the package. 145 functions tested, 63 partial, 18 that only answer a documented
   failure, 39 left out with the reasons in D1167.
   - *Not done:* the unit tests and the `m11_b_p04_*` cases on the merged tree; `guest-clippy` for both Windows targets (without
     `--target` it stopped at `initialize_sid_va` in `ntdll/src/sid.rs`; look whether that is new).
   - *Second review.* The first covered everything up to `bb932abe`, with 14 findings that `22340149`, a commit nobody else has
     seen, says it fixes. They were: the deadlock in `twait.rs` `fire` (clear `runner` before arming); `RtlDosSearchPath_U`
     and `_Ustr` with a full name; dispositions of `RtlNtPathNameToDosPathName`; `\??\` taken off anything;
     `RtlGetLengthWithoutLastFullDosOrNtPathElement`; `LdrGetDllPath` without a backslash; `RtlIsTextUnicode` with a
     terminator; prefix and size of `RtlGetFullPathName_UstrEx`; a DLL notification after its removal; the permanent mode of
     `RtlSetSearchPathMode`; loose IPv4 numbers; terminators on failure; a leading dot in `RtlComputePrivatizedDllName_U`;
     a `;` in a DLL directory. Check each.
   - *Never reviewed, nor compared with Wine:* events, times and system information, heap, stacks, activation contexts,
     `RtlCreateUserProcess`, redirection, refusals. The author read ReactOS's `libsupp.c` and `assert.c` for behaviour: compare
     `RtlAssert` and `RtlDosApplyFileIsolationRedirection_Ustr` with them closely (D1).
   - Then merge it as one commit, run `verify-wave.sh` and the cases of P04 and its neighbours (loader, pool, timer, path,
     environment, registry, `ws2_32` addresses, `m9_actctx`), and push.
2. **The whole conformance suite** and `conf-diff.sh`. P08's checks passed: 38 of 38 cases, 4 known host failures.
3. **Renumber**: `base-api-tools/renumber.py --apply`, then by hand the numbers in `base-api-breadth.md` and this file, and the
   range in D1160's body, which the tool makes "D1271 to D1329" (D1285 to D1299 in it are nobody's). `decisions --index`, `--check`. Before master
   is merged.
4. **Merge origin/master** (a merge commit). A trial of `wp/P04` with `fd14da35` conflicted in the files below. Besides them only the
   generated files and the shared lists differ.

| file | what to do |
|---|---|
| `crates/nt-types/src/abi/process.rs` | both sides use 0x1940 (0x1080) of the thread block. Master's `wait_node` keeps it; move our `crt_errno` to 0x1948 (0x1088), start `_r1` at 0x194C (0x108C) and shorten it by 4; correct `docs/abi.md` |
| `kernelbase/src/pool.rs` | master refuses a NULL `out`, a NULL callback and the handles 0 and -1, from a native run (D1261), and -2, inferred. P04 moved the function to `ntdll/src/twait.rs`: keep P04's call and bring master's checks along, and see D1221 and D1266 on closed handles |
| `kernelbase/src/fileops.rs` | master's `SetSearchPathMode` takes three values only and lets the same permanent mode be set again, from a native run (D1158). Keep P04's call and give ntdll exactly these rules |
| `ntdll/src/dlldir.rs`, `kernelbase/src/datafile.rs` | master ends the standard search with `PATH` (D1210): keep that, and check that `LdrGetDllPath` does not add `PATH` twice |
| `guest-common/src/ptr.rs`, `nt-types/src/abi.rs`, `advapi32/src/lib.rs`, `ntdll/src/lib.rs`, `xtask/src/unicode.rs` | lists: keep both sides |
| `crates/rtl/src/acl.rs`, `tests/guest-progs/m9_actctx.c` | not looked at: read both sides |
| D1116 | `Amended by` keeps all: master's D1159 and D1262, and our D1279 |

   Both sides added `IsValidSecurityDescriptor` (advapi32, kernelbase) and `__strncnt` (ucrtbase): keep one, and compare with
   master's D1265 on `strncnt`. Everywhere a rule that master took from a native run wins over an inferred one of ours.
5. **Check it all again**: `decisions --check`, `api-status --strict`, `verify-wave.sh`, the whole suite. Compare with
   `base-fail.txt` and `master-fail.txt`.
6. Set the line at the top to `yes`, correct this file and push.

Master alone, at `fd14da35`: 71 of 743 cases fail (`base-api-tools/master-fail.txt`; the 61 that `base-fail.txt` has too ran once, the other ten,
all `m11_wow64_*`, twice: they need a GPU, a display or sound). `cc_tooltip`, `m11_gdi_vulkan_handover`, `m11_k32_cycles` and
`m11_wow64_d3d11_present_hidden` failed in a busy run and passed alone. Host tests: three of the known failures and
`a_kill_that_waits_for_the_guest_drops_a_change` (`crates/sys/src/park/tests.rs`), which fails alone too.

## Decision numbers

Master uses D1160 to D1269 for other decisions, so all of this work's decisions get new numbers (the user, 2026-12-25).
Published commit messages keep the old ones. **On this branch the change is still to come; it happens before master is merged.**

| old | new | | old | new | | old | new |
|---|---|---|---|---|---|---|---|
| D1160 | D1270 | | D1165 (P03) | D1275 | | D1172 (P06) | D1280 |
| D1161 (P01) | D1271 | | D1166 (P03) | D1276 | | D1175 (P08) | D1281 |
| D1162 (P01) | D1272 | | D1167 (P04) | D1277 | | D1176 (P08) | D1282 |
| D1163 (P02) | D1273 | | D1168 (P04) | D1278 | | D1199 (P01) | D1283 |
| D1164 (P02) | D1274 | | D1171 (P06) | D1279 | | D1200 (P08) | D1284 |

Waves 3 to 7: package *n* has D(1290+2*n*) and D(1291+2*n*), P05 D1300 and D1301 up to P19 D1328 and D1329. The next free one is
D1330. In `wp/P05`, D1169 and D1170 become D1300 and D1301; in `wp/P10`, D1179 becomes D1310; in `wp/P16`, D1191 becomes D1322.

`base-api-tools/renumber.py` holds the whole table. Run it once in each `wp/` branch's checkout, with `--apply`, before anything
else is merged into that branch. It refuses a checkout that already holds master's decisions.

NT calls do not change: P05 220 to 259, P18 260 to 279, P07 280 to 289. D1155 to D1159 and calls 206 to 219 belong to the
32-bit graphics work.

## Branches

- `claude/pensive-lamport-cnuqrr` holds waves 1 and 2.
- Waves 3 to 7 get a branch of their own, made from it, and a pull request of their own (the user, 2026-12-25). Where
  `base-api-breadth.md` says that everything goes to one branch and one pull request, this replaces it.
- The pull request goes to master once waves 1 and 2 are in master (merge master into the branch first), otherwise to
  `claude/pensive-lamport-cnuqrr`, so that it shows waves 3 to 7 only.

## Set-up

`docs/plans/base-api-tools/setup.sh`, once, in the background. It copies the scripts to `/opt/tools`,
installs Wine, llvm-mingw, codegraph and the compositor, and builds everything once. Its steps ran one
by one in the first session; the script as a whole has not been run. The scripts expect the
repository at `/home/user/minwine`. After a container restart run
`rm -f /opt/tools/wayland/wayland-1*; /opt/tools/sway.sh`.

| Script | Use |
|---|---|
| `BRIEF.md` | what every package agent reads first |
| `new-wt.sh Pnn` | worktree `/home/user/wt/Pnn`, branch `wp/Pnn`, warm build. The main checkout must hold a finished build of its HEAD |
| `verify-wave.sh <out>` | the lead's checks on the main checkout, about 30 minutes; failing tests in `<out>/tests.fail` |
| `conf.sh <repo> <shards> <out> [case...]`, `conf-diff.sh <out>` | conformance cases; failures that are not in `base-fail.txt` |
| `merge.sh Pnn "<subject>" "<body>"` | one squashed commit, generated files made anew; needs `TRAILERS` |
| `heavy <command>` | one of two slots for memory-hungry builds |

Never run one conformance case twice at once in the same checkout: the runs share its folder.

## Process per package

1. `new-wt.sh`, then a package agent with: read `/opt/tools/BRIEF.md`, its worktree, decision and call
   numbers, its ledger rows, what is special about the package, what others are building.
2. An independent, read-only review agent: provenance against Wine's and ReactOS's sources and tests,
   correctness against Learn and phnt, both widths, honesty of `api/status.txt`, changed callers.
3. The confirmed findings go back to the package's agent; a second look at the risky ones.
4. `merge.sh`, `verify-wave.sh`, the package's and its neighbours' cases, push, remove the worktree.
5. After the last package of a wave, the whole conformance suite and `conf-diff.sh`.

Squash every package. P01 and P03 had test data in Wine's selection and order in early commits; that must
not reach published history.

At most three building agents, and at most five worktrees: each takes 7 to 11 GB and the disk held about
70 GB in all. The account's 5-hour usage limit stops all agents at once. Their work stays in the worktree, and
SendMessage resumes them. Have them commit after every family.

## Known failures, not from this work

- **Conformance:** `base-api-tools/base-fail.txt`. Most need a GPU, sound or the corpus programs. `m9_bcrypt_config`
  fails in about 3 of 4 runs at the baseline too: bcrypt's watcher (`guest-dlls/bcrypt/src/config.rs`, `watcher`)
  loses another process's change that falls into the 50 ms quiet time after an own write.
- **Host tests, always or often:** `entry_point_return_value_is_the_exit_code`,
  `the_dll_set_beside_the_binary_is_the_system32_of_an_ordinary_run`,
  `reports_full_guest_status_and_fatal_faults_on_a_separate_channel`,
  `a_named_pipe_write_larger_than_the_quota_pends_until_the_reader_drains_it`,
  `input_steps_reach_the_tools_with_the_run_session_and_launches_are_timed`.
- **Failed once in a full run on a busy machine, passed three times alone:**
  `a_run_that_ends_by_its_timeout_is_stopped_whole_and_judged_by_its_checks`,
  `a_member_slot_that_was_reused_gives_no_code`, `a_set_with_a_later_deadline_makes_no_wake_and_still_fires`.

## Work begun

Pushed with the user's yes as `wp/P05`, `wp/P10` and `wp/P16`: neither reviewed nor compared with Wine. Renumber each
("Decision numbers"), then merge it into the package's new worktree. Each package still goes to the pull request's branch as one squashed commit.

- **P10 (gdi32), 0 of 148 functions.** Only layouts in `crates/nt-types`. What its agent found:
  - Shapes, clipping and blits map through `gdi::xform::Mapping` (`device_rect`, `device_area`, `device_path`).
    Ellipse, RoundRect, arcs and blits use the bounds of a rotated rectangle.
  - Text (`crates/runtime/src/text.rs`) maps only the point and the rectangle in `ext_text_out`. Font size, metrics,
    extents and `lpDx` are not scaled, and usp10 is the same. Plan: realize the LOGFONT scaled in `dc_font`, scale
    `lpDx`, divide metrics back, and only when the scale is not 1, so that today's pixels stay.
  - New DC state goes in one field of `Dc`, built in `new_dc`. Order: mapping, regions, paths and curves, object queries,
    fonts and metrics, ANSI forms, palettes and bitmaps.
- **P05 (NT calls), 49 of 176 names written** (D1169): tokens (calls 220 to 228), object directories, links, private
  namespaces and `NtCompareObjects` (229 to 237), eleven kernel32 functions.
  - No P05 guest program or case has run yet. Its `tested` lines, and the P02 lines it raised to `tested`, claim more than is
    shown until these pass: `m11_b_p05_token`, `m11_b_p05_names`, their `wow64` twins, `m11_b_p02_token`,
    `m11_b_p02_sd_checks`, and every case that opens tokens or named objects. Run them before the review.
  - Rebuild xtask in the worktree first: an older one reports the new call numbers as unknown.
  - Atoms, `NtSuspendProcess`, `NtResumeProcess` and state change objects (238 to 243) are begun in the last
    commit of `wp/P05`: no ntdll stubs, tests, status lines or D1170 yet, and `check-guest-binaries` may fail until then.
  - Then EA files, mailslots, reserve objects, `NtExtendSection`, sessions and the activity reference (numbers from 244 on), the
    calls that ntdll can do without a number, and `AddResourceAttributeAce`.
  - It opens the own token with `TOKEN_ALL_ACCESS` (amends D798), so that limit of P02 and P08 goes with it.
  - `rtl::access`'s `entries` changed in P08 (D1176, D1200): expect a conflict there.
- **P16 (msvcrt), all 404 names written, 78 tested** (D1191). ucrtbase's text functions moved to the shared guest crate
  `guest-dlls/crt-text`; msvcrt's side is in `guest-dlls/msvcrt/src/text/`. 91 existing CRT cases pass.
  - Still to write, each with a 32-bit twin: cases for classes, numbers, multibyte, conversions, wide formatting, scanning
    and dates. Start with what only msvcrt has: the ten `swprintf*`/`swscanf*` thunks, the old float grammar, the
    `_mbctype`/`_mbcasemap` tables. Existing functions that changed without a case: `strtol` and its kin in 32-bit programs, `is*`,
    `tolower` and `toupper` above 0x7F, `sscanf`.
  - A self-checking case for what Wine lacks or does otherwise (`_strerror_s`, `_strset_s`, `_strnset`'s result, `errno`).
  - Double-byte pages go through ucrtbase's `_setmbcp`; msvcrt's own comes with P19, which needs storage behind `Crt::mbcp` and a
    call to `crt_text::mbcs::refresh`.
  - `docs/status.md` says "begun".

## Left for later packages and the close-out

- **After P05:** nine functions of P08 wait for it: `DuplicateToken`, `DuplicateTokenEx`, `SetTokenInformation`,
  `PrivilegeCheck`, `AdjustTokenGroups`, `CreateRestrictedToken`, `ImpersonateAnonymousToken`, `AccessCheckByType`,
  `AccessCheckByTypeResultList`. P02's gaps too: query-only tokens, and `RtlNewInstanceSecurityObject` (D1163, D1164).
- **For the user to decide:** the Um Al Qura calendar (P06) needs a month-length table, from ICU or .NET.
- **For the pull request:** `CLAUDE.md`'s list of generated files should name `crates/rtl/src/script_data.rs`
  (`cargo xtask unicode-tables`).
- **Native Windows runs,** after wave 3 and after wave 7, each only with the user's yes. Each decision from D1161 on
  lists what is inferred.
- **Close-out:** `base-api-breadth.md`, section 6.
