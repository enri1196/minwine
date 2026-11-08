# Escape suite (plan M9)

**Historical proposal, withdrawn by D89.** There is no planned escape suite
or internal isolation mode. The old proposal below is retained as history;
bad-argument correctness tests remain in `crates/nt-abi/src/tests.rs` and
`crates/nt-layer/src/tests.rs`. It is not an M8a acceptance requirement.

Hostile guest programs. Every one must fail closed: the guest is
terminated or receives an error status, the broker is unaffected, and the
harness confirms no host file outside the sandbox root was touched.

Planned cases (plan M9):

- raw `syscall` instructions, including Windows syscall numbers that
  collide with allowed Linux syscall numbers;
- path traversal: `..`, host symlinks planted in `C:\work` by the harness,
  `\??\` and device paths, alternate data streams;
- handle forging: random values, pseudo-handles, reuse of closed handles;
- oversized and overlapping requests;
- rewriting the ring slot during a call;
- `mprotect` to W+X, `mmap` of other fds;
- opening host files directly.

Until M9, malicious-argument tests live next to each broker handler (see
`crates/nt-abi/src/tests.rs` and `crates/nt-layer/src/tests/`).
