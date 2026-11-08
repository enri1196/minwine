# D29. No static TLS in M2 (M2)

- **Status:** superseded
- **Recorded:** —
- **Milestone:** M2
- **Amended by:** —
- **Superseded by:** D55

`ThreadLocalStoragePointer` is NULL. An image with a TLS directory is refused before anything is mapped, with "the image has a TLS directory: static TLS arrives in M4". Host unit tests cover both: `loader::process` tests and `runtime::process` tests.

Superseded in M4 by D55: TLS directories are loaded, and only a malformed one is refused.
