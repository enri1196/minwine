# D70. Spinning on the ring (decided before M6)

- **Status:** superseded
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** D89

Answered by the user. A ring call is two cross-process futex wake-ups (D68); the handler itself takes about 0.2 µs. Both sides spin before they sleep:
- the guest thread spins on `resp_seq` after posting a request;
- a worker spins on `req_seq` after posting a reply, because programs make calls in bursts.

The budget is about 2 µs (a calibrated `pause` loop), then `FUTEX_WAIT` as now. There is no spin with a single CPU, and none while no request is outstanding. It is a local change to `RingGateway::call` and the worker loop; the protocol (D64) is unchanged.

It is kept only if `cargo xtask bench` shows the trivial call at least 30% faster. The before and after numbers are recorded as a follow-up to D68.
