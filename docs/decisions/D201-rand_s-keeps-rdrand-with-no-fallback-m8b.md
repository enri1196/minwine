# D201. rand_s keeps RDRAND with no fallback (M8b)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-06 on the user's decision. `rand_s` keeps `rdrand` (D178, D179)
and gets no fallback source. RDRAND is a CPU feature: it is absent on older x86-64
processors and can be hidden by a hypervisor, so `rand_s` can fail on such a
machine. That failure is accepted for M8b. The `ENOMEM` behaviour on a CPU without
RDRAND stays an unverified choice, as D179 records it. The host-random NT entry
(D179) is not added.
