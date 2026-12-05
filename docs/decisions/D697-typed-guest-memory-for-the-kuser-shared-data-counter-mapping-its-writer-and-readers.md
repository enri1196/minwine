# D697. Typed guest memory for the KUSER_SHARED_DATA counter mapping: its writer and readers

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine's performance counter mapping in the
`KUSER_SHARED_DATA` page (D109) is one `#[repr(C)]` struct,
`nt_types::abi::MinwineQpc` (24 bytes: `Sequence` `u32` at 0, a reserved
`u32` at 4, `Scale` `u64` at 8, `Offset` `i64` at 16), at offset 0xF00 of
`nt_types::abi::KuserSharedDataPage`, the page's typed view (Windows'
`KuserSharedData` at 0, 0x720 bytes). The counter formula is
`MinwineQpc::counter` (`(tsc * Scale >> 64) + Offset`), the one function
of the host and the guest that `layout::kuser_shared_data::qpc_from_tsc`
was. This is the D entry D688 rule 8 asks for ("the KUSD `MINWINE_QPC`
seqlock"), written with the commit that types it (the step 7 audit's part
2 §I unit 8). No byte or offset changes: the struct is asserted at the
literals `layout::kuser_shared_data` held (0xF00, 0, 8, 16).

**Writer.**
- Runtime `clock.rs` `publish_tsc_map`, once, on the clock thread after
  calibration: `Scale`, then `Offset`, then a non-zero `Sequence`, each a
  separate atomic store into the host's mapping of the page
  (`SharedPage::store_u64`/`store_u32`) at the field's `offset_of!`. The
  struct gives the offsets only; it is never written whole, so the order
  readers rely on stays (D688 rule 10).

**Readers.**
- ntdll `time.rs` `tsc_counter` (`RtlQueryPerformanceCounter`, and through
  it `QueryPerformanceCounter`): `Sequence` (0: none, use
  `NtQueryPerformanceCounter`), `Scale`, `Offset`, `lfence; rdtsc`, then
  `Sequence` again, retrying if it changed. Volatile and atomic loads at the
  fields' addresses (`field!` projections), not a whole-struct copy.
- guest-common `fastsync.rs` `spin_clock`: `Sequence`, then `Scale`, to
  bound a spin in TSC cycles.
- Runtime `clock.rs`'s test `the_page_publishes_the_mapping_the_runtime_uses`
  reads the three fields back.

**The page is per process.** The memfd behind `KUSER_SHARED_DATA` is the
process's own (D53): no other process maps it, so D688 rule 11's version
rule does not apply. Its offsets stay where Windows and D109 put them.

**What this rules out.** A second definition of the mapping, a
whole-struct write of it, or a change of its offsets or of the store order
without changing the writer, every reader and this entry.
