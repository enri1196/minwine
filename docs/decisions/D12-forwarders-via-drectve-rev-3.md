# D12. Forwarders via `.drectve` (rev. 3)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Rust can't express PE forwarders, and lld does not accept a second `.def` next to the one rustc passes.

**Decision.** `guest-build` turns `Name = dll.Func` lines of `exports.def` into `.drectve` `-export:Name=dll.Func` directives. Each DLL includes them with `global_asm!`. Verified with lld 18: the result is a real forwarder entry, and the DLL has no imports.
