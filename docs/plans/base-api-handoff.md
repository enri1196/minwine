# Handoff: broad Windows API support, waves 3 to 7

For the session that continues `base-api-breadth.md`. Written on 2026-12-25 by the session that did most of waves 1 and 2;
corrected the same day by the one that finished them and goes on with waves 3 to 7. Deleted at close-out with the ledger files and
`base-api-tools/`.

Ready for waves 3 to 7: yes.

## State

| Wave | Packages | State |
|---|---|---|
| 0 | tools, baseline, D1270 | done |
| 1 | P01 (245 of 245), P02 (107 of 108), P03 (157 of 160) | merged |
| 2 | P06 (46 of 53), P08 (124 of 133) | merged |
| 2 | P04 (229 of 265) | merged; two reviews against Wine, their findings fixed |
| 3 | P05, P10, P16 | written and reviewed, on `wp/P05-wip`, `wp/P10-wip` and `wp/P16-wip`; not merged |
| 6 | P14, P17 | begun, on `wp/P14-wip` and `wp/P17-wip` |
| 4 to 7 | the rest | not started |

Master (`fd14da35`) is merged into this branch.

`python3 docs/plans/base-api-ledger.py --left` counts what each package lacks. Do not run the script
without `--left`: it would rewrite the ledger, which is fixed.

## The merge with master

`fd14da35` was merged after the renumbering. What a later merge should know:

- The thread block: master's `wait_node` is at 0x1940 (0x1080 on x86), `crt_errno` at 0x1948 (0x1088), `_r1` from 0x194C (0x108C).
- `RegisterWaitForSingleObject` and `SetSearchPathMode` are ntdll's (P04) with master's rules from native runs (D1261, D1158).
- The DLL search ends with `PATH`, once (D1210).
- `IsValidSecurityDescriptor` is in `kernelbase/src/secbase.rs`; `__strncnt` is master's (D1265).
- `ntdll/src/pool.rs` has two race fixes that master lacks: `disarm_wait` looks again under the thread's lock, and
  `TpReleaseCleanupGroupMembers` takes its reference before it takes the group away.

Checked after the merge: every static check, both guest-clippy targets, 5,350 host tests (one failure,
`a_kill_that_waits_for_the_guest_drops_a_change`, which master has too) and the whole conformance suite. Of the cases that failed,
all but these are in `base-fail.txt` or `master-fail.txt`:

- `m11_d3d9_fullscreen`, `m11_wow64_d3d11_present_hidden`, `m11_wow64_gl_contexts`, `m11_wow64_gl_swap_bracket` and
  `m11_wow64_vulkan_window` also fail on `fd14da35` alone on the same PC. They need a display that presents.
- `m10_shown_size`, `m10_vulkan_window`, `m11_gdi_vulkan_handover` and `m11_vulkan_shared_window` failed on that PC before this work's
  second wave too (`f7c31847`).
- `m11_b_p04_pool_checks` (and `_x86`) waited on a pseudo-handle, which master's rule refuses (D1261); the test was corrected.
- `m11_wow64_hotkey` failed once in a trial of this merge and passed in every later run. The cause is not known.

`m9_gdi`, `m9_dpi`, `m10_gl_window_lavapipe` and `m10_gl_swap_interval_lavapipe` pass on a display with floating windows; a tiling
one resizes their windows.

## Decision numbers

Master uses D1160 to D1269 for other decisions, so all of this work's decisions get new numbers (the user, 2026-12-25).
Published commit messages keep the old ones. On this branch the change is made, before master was merged.

| old | new | | old | new | | old | new |
|---|---|---|---|---|---|---|---|
| D1160 | D1270 | | D1165 (P03) | D1275 | | D1172 (P06) | D1280 |
| D1161 (P01) | D1271 | | D1166 (P03) | D1276 | | D1175 (P08) | D1281 |
| D1162 (P01) | D1272 | | D1167 (P04) | D1277 | | D1176 (P08) | D1282 |
| D1163 (P02) | D1273 | | D1168 (P04) | D1278 | | D1199 (P01) | D1283 |
| D1164 (P02) | D1274 | | D1171 (P06) | D1279 | | D1200 (P08) | D1284 |

Waves 3 to 7: package *n* has D(1290+2*n*) and D(1291+2*n*), P05 D1300 and D1301 up to P19 D1328 and D1329. The next free one is
D1330. The `-wip` branches are renumbered; `wp/P05`, `wp/P10` and `wp/P16` are old copies with the old numbers. `base-api-tools/renumber.py`
holds the whole table and refuses a checkout that already holds master's decisions.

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

The `wp/Pnn-wip` branches hold it, one commit per family; each package's decision says what it left out and why. Each goes to the
branch of waves 3 to 7 as one squashed commit.

## Left for later packages and the close-out

- **After P05:** nine functions of P08 wait for it: `DuplicateToken`, `DuplicateTokenEx`, `SetTokenInformation`,
  `PrivilegeCheck`, `AdjustTokenGroups`, `CreateRestrictedToken`, `ImpersonateAnonymousToken`, `AccessCheckByType`,
  `AccessCheckByTypeResultList`. P02's gaps too: query-only tokens, and `RtlNewInstanceSecurityObject` (D1273, D1274).
- **For the user to decide:** the Um Al Qura calendar (P06) needs a month-length table, from ICU or .NET.
- **For the pull request:** `CLAUDE.md`'s list of generated files should name `crates/rtl/src/script_data.rs`
  (`cargo xtask unicode-tables`).
- **Native Windows runs,** after wave 3 and after wave 7, each only with the user's yes. Each decision from D1271 on
  lists what is inferred.
- **Close-out:** `base-api-breadth.md`, section 6.
