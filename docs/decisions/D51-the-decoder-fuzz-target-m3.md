# D51. The decoder fuzz target (M3)

- **Status:** active
- **Recorded:** —
- **Milestone:** M3
- **Amended by:** —
- **Superseded by:** —

`fuzz/fuzz_targets/nt_decode.rs` runs both decoders (`nt_abi::decode` and `nt_abi::local::decode`) on a `RawCall` built from the input, against mock memory with two input-filled regions: one low, one ending at the top of the address space. Arguments are mostly pointers into those regions, so `OBJECT_ATTRIBUTES`, `UNICODE_STRING` and the in/out pointers are parsed. Most calls are real numbers with the right argc, the rest anything. Copy-out runs on replies built from the decoded output pointers. Like `pe_parse`, it runs with `--debug-assertions`, and the CI fuzz job runs it for 10 minutes.
