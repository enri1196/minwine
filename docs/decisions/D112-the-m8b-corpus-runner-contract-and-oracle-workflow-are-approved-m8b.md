# D112. The M8b corpus runner contract and oracle workflow are approved (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Approved by the user on 2026-10-28 as written in the M8b task plan
Task 02. Nothing in this entry changes an executable, a golden or a result.

**Functional matrix.** The starting matrix in Task 02 is approved: one or more
functional runs for each eligible executable, with the workloads listed there.
It is not approved as final argument vectors or fixture bytes. Those are written
down and approved in a later decision before any golden is recorded (Task 05).
Weaker substitutes, such as `--version` alone, are not accepted.

**Runner schema.**

- Cases live in `tests/conformance/<case>/`. New corpus cases use `corpus-` IDs
  and `source = corpus`; an absent `source` means `guest-progs`.
- `args = ...` keeps its current behavior. Repeatable `arg = ...` lines give
  lossless vectors. Mixing `args` with `arg` is rejected. Trimming and empty
  argument representation are defined when the parser is written (Task 03).
- Repeatable case-local input mappings copy a relative fixture path to a
  relative work path. App companions are declared through `files`, keeping
  nested paths. The corpus directory is never copied recursively.
- Optional `timeout-seconds` defaults to 60. The same bound applies to Wine and
  minwine. Wine setup and server shutdown are bounded separately.
- Manifest parsing keeps the five existing columns and accepts trailing
  `needs=M<n>` metadata. Unknown metadata, duplicate records, unsafe relative
  paths and malformed hashes fail validation. DLL and data companions never
  become executable cases.
- `conformance --corpus` runs every eligible corpus case before M8 finishes.
  Missing files, cases or goldens fail in that mode. Default conformance keeps
  its current milestone behavior until M8 exits.
- After M8 exits, default conformance includes eligible corpus cases and fails
  on missing assets. CI distinguishes an unavailable corpus job from a passing
  one. It never downloads binaries implicitly.

**Comparison policy.** The default compares exit status, stdout, stderr and the
full resulting work tree. Undeclared extra work files are differences. A
product's unavoidable variable bytes need a narrow, explicit comparison policy
proposed to the user before use; generic output scrubbing is not allowed.
SQLite database bytes and compiler artifacts need a determinism check first.

**Exclusion policy.** A case may be excluded only with `needs=M<n>` metadata,
naming the owning future milestone and a rationale recorded in a decision. A
case is not excluded merely because it fails. No exclusions are approved now.

**Oracle workflow.** Goldens come only from `cargo xtask oracle <case>` (Task 05).
Each capture is repeated into a temporary location and compared for determinism
before it is accepted. The record keeps executable and companion hashes, the
oracle executable and version, the command, the fixture revision, and the
capture result. Expected output is never typed or synthesized by hand. D49
divergences use small purpose-built guest self-checks, not a blanket exemption.
D102 changes the benchmark reference only; it does not authorize changing the
oracle Wine version or regenerating unrelated goldens.
