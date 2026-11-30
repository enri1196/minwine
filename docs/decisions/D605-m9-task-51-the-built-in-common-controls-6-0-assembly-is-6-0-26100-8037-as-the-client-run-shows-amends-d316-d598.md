# D605. M9 Task 51: the built-in Common-Controls 6.0 assembly is 6.0.26100.8037, as the client run shows (amends D316, D598)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine's built-in assembly store (D316) holds
Microsoft.Windows.Common-Controls 6.0 as version 6.0.26100.8037, the
identity the Windows 11 client's activation context names for it
(`docs/m9-evidence/task51-version-r2-win11-client/run2/out-a.txt`:
`comctl-v6-context index=2 result=1 ... version="6.0.26100.8037"`), the
update revision D604 chose. Its versioned window classes are therefore
`6.0.26100.8037!<class>`. A prefix whose store file still holds exactly the
6.0.19041.1 text an earlier minwine wrote gets the new text; a file with
any other content is kept (`manifest::store::SUPERSEDED`, read by the
CLI's `write_store`), as D595 does for seeded registry values. The 5.82
assembly keeps 5.82.19041.1. comctl32's `DllGetVersion` (6.16 and 5.82,
build 10586, D598) is confirmed by the client
(`comctl-v6-version hr=0x0 major=6 minor=16 build=10586`,
`comctl-default-version ... major=5 minor=82 build=10586`).

**The class names' form.** Windows names a versioned class
`<assembly version>!<class>`: Task 20's native runs on 10.0.26100, whose
Common-Controls 6.0 was 6.0.26100.33648, found `Button` in a context with
it as `6.0.26100.33648!Button`
(`docs/m9-evidence/task20-actctx-probe-r1-windows/m9_actctx_probe-stdout.txt`,
`ext-comctl6.find-class-Button 1 err=0 versioned=6.0.26100.33648!Button`).
minwine derives the name from the store assembly's version the same way
(`manifest`'s compiler), so moving the version moves the names; no class
name is written by hand. The client run has no class-name line (its
`classes` family is not comctl's, and the VM went down there), so the
8037 names are derived, not observed.

**What is not modelled.** The client's context also holds
Microsoft.Windows.Common-Controls.Resources, `language="en-us"`, version
6.0.26100.1591 (`comctl-v6-context index=3`), a dependency of the 6.0
assembly; Server 2025 shows 6.0.26100.32995 there. minwine's store has no
Resources assembly and its resolver takes only neutral or `*` languages
(D316), so a query of index 3 differs from Windows; this is D316's scope,
unchanged here. No run shows the 5.82 assembly's 26100 version (the
default context's query answers error 87 on both machines,
`comctl-default-context index=1 result=0 error=87`), so 5.82.19041.1
stays, as D598 rules out composing one.

**Amends.** D316 (the 6.0 version and its class names; existing prefixes'
store file) and D598 (its "What waits" is settled for 6.0; 5.82 stays).

**Rules out.** Composing an assembly version from the build and a guessed
revision; a Resources assembly or language-specific resolution in this
task; overwriting a store file someone edited.
