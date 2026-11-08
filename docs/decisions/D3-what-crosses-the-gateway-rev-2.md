# D3. What crosses the gateway (rev. 2)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Only a fixed-size `#[repr(C)] RawCall { nr, argc, args: [u64; 16] }` crosses. Decoding into `NtRequest` (the copy-in) happens on the broker side. Rust enum layout isn't stable across compilations, and decoding must happen on the trusted side.
