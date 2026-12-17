# D951. M11: icacls.exe, account names, SID strings, descriptor strings and file integrity labels (amends D793, D844)

- **Status:** active
- **Recorded:** 2026-12-17
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine gets its own `icacls.exe` in System32 (`guest-dlls/icacls`, image base
`0x1_4000_0000` like msiexec.exe), its logic in the host-tested no_std crate
`crates/acl-text`, and advapi32 gets the functions it stands on:
`LookupAccountSidW`, `LookupAccountNameW`, `ConvertSidToStringSidW`,
`ConvertStringSidToSidW` and `ConvertSecurityDescriptorToStringSecurityDescriptorW`.
Files' descriptors keep a mandatory label (`LABEL_SECURITY_INFORMATION`). Every
text, exit code and rule comes from native run 50122810967
(`docs/m11-evidence/icacls/run-50122810967/`, workflow
`m11-three-games-windows.yml` with `probes=m11_icacls_probe`, an elevated
administrator on Windows Server 2025); what the run did not show is marked
inferred below and in the code. No Microsoft binary and no Wine or ReactOS code
is used (D1).

## Context

God of War Ragnarök's `PsPcSdkRuntimeInstaller.msi` runs the deferred custom
action `SetWritePermissions`, which starts icacls on
`<ProgramData>\Sony Interactive Entertainment Inc\PSPC_SDK\S22\4.00.00.15`
with `/q /grant *S-1-5-32-545:(OI)(CI)(WO,W,D)`. minwine had no icacls.exe,
CreateProcessW failed and the install rolled back with 1603 (D800, D921, D930
to D936). The custom action's DLL also imports `LookupAccountNameW`.

The run's `sony-*` cases tried the command as first reconstructed from the
custom action's data (the path quoted with its trailing backslash, `"...\"`).
There the C runtime takes `\"` as a literal quote, so everything after the
path is one name argument, and Windows' icacls answers exit 123. Under minwine
the custom action itself was then seen to start
`icacls "C:\\ProgramData\\Sony Interactive Entertainment Inc\\PSPC_SDK\\S22\\4.00.00.15" /q /grant *S-1-5-32-545:(OI)(CI)(WO,W,D)`:
it doubles the backslashes and drops the trailing one (observed under minwine
on 2026-12-17; that the DLL builds the same line on Windows is inferred, as it
is the same code). That line names the folder, and icacls grants on it:
`Successfully processed 1 files; Failed processing 0 files`, exit 0.

## The rules taken from the run (observed)

1. **Command line:** the C runtime's split; options in any case except the
   `:g`/`:d` of `/remove`; no arguments is the usage text and exit 160, `/?`
   exit 0; an option first is the usage text and `First parameter must be a
   file name pattern or "/?"`, exit 87; anything out of place is
   `Invalid parameter "<arg>"`, exit 87; `/substitute` without `/restore` is
   the summary, `what?  Flags == 10000000` and exit -1.
2. **Permissions:** `Sid:perm`, inheritance flags `(OI)(CI)(IO)(NP)` first
   (flags alone add nothing), then simple rights (`F M RX R W D`, longest
   first) or a parenthesised list of specific and simple rights. Masks are
   written `F`, else the simple rights that add bits, then the specific ones
   (`DE Rc WDAC WO S RD WD AD REA WEA X DC RA WA`), generic bits mapped.
3. **Edits:** a grant merges into the SID's explicit allow with the same flags,
   else goes after the leading explicit denies, and takes its bits (but
   `SYNCHRONIZE`) out of the SID's explicit denies; a deny goes first, never
   merged; `/remove` drops explicit entries; on a file inheritance flags drop
   the entry, `IO` without `OI`/`CI` drops it, `NP` without them is cleared.
4. **Objects and output:** wildcards in the last part, `/t` (a level's entries,
   then each subdirectory), `/c`, `/q`; the display (LF lines, the name's width
   of indentation, a blank line after an object with entries, the label after
   the DACL), `processed file:` lines, the summary, the error texts for 2, 3, 5,
   87, 123, 267, 1332, 1336 and 1337, and the exit codes.
5. **`/findsid`, `/verify`, `/reset`, `/inheritance`, `/setowner`,
   `/setintegritylevel`, `/save`, `/restore`:** their outputs, counts and the
   descriptors they left, as the run's cases show them.
6. **Accounts:** `LookupAccountSidW`'s names, domains and uses for the
   well-known SIDs (`rtl::account`), its buffer-size rule, and
   `LookupAccountNameW`'s forms (`name`, `domain\name`, `\name`, case ignored;
   the empty name and `BUILTIN` are the domain `S-1-5-32`).
7. **SID strings:** `S-` in either case, decimal or `0x` hex fields, leading
   zeros, the revision kept as given, an authority below 2^48, a sub-authority
   above 2^32-1 clamped, the aliases in either case; an authority of 2^32 or
   more written `0x` and upper-case hex.
8. **Descriptor strings:** the part order, `P`/`AR`/`AI`, flag order
   `OI CI NP IO ID`, the whole-mask tokens `FA FR FW FX KA KR KW`, the one-bit
   tokens in ascending bit order, other masks as `0x` hex, the aliases written
   back (now also `ER CD RA ES MS HA AA RM UD MP AS SS` on both sides of
   `rtl::sddl`, amending D793), and the reported length: the string, plus one
   per ACE, plus one for `NO_ACCESS_CONTROL`, plus what takes each hex mask to
   ten units.
9. **A protected DACL set by name reads back `PAI`** (`multi-5`, `grant-nc1`):
   `SetNamedSecurityInfoW` with `PROTECTED_DACL_SECURITY_INFORMATION` now keeps
   `SE_DACL_AUTO_INHERITED` on a named object, amending D844's rule 8 ("set as
   given"). That icacls sets it through `SetNamedSecurityInfoW` is inferred.
10. **Labels:** `/setintegritylevel` reads back as `S:AI(ML;<flags>;NW;;;LW|ME|HI)`.
    The NT layer now reads a file's label entries with `READ_CONTROL` and sets
    them with `WRITE_OWNER` under `LABEL_SECURITY_INFORMATION` (Learn's access
    rules), keeping the SACL's other entries; advapi32 passes the SACL through
    for it, marked auto-inherited unless `PROTECTED_SACL_SECURITY_INFORMATION`
    asks otherwise (amending D844, which ignored `pSacl`).

## Inferred, not observed

- `/deny` takes `N` as full access; `/grant:r` drops the SID's other explicit
  allows; a deny takes its bits out of the SID's explicit allows.
- The NULL-argument cases of the five new functions, and `LG` as the machine's
  account 501.
- Error texts for codes the run did not show are written `Error <code>.`
  (`limit icacls-messages`).

## Limits

- `limit icacls-links`: `/l` is taken and does nothing; minwine's paths have
  no links of their own to act on.
- `limit security-propagation` (D844) stays: Windows updated the children that
  have descriptors of their own; minwine does not.
- `limit sid-strings`: Windows took 16 sub-authorities; minwine takes 15.
- `limit account-names`: the machine's own accounts are the user, its domain
  and `None`; no other local account, and no remote machine.
- `limit icacls-acl-size`: 128 entries per ACL, paths of 2048 units, 256
  arguments.
- Output is code page 437, as on the runner; another console code page is not
  followed.

## Consequences

`PsPcSdkRuntimeInstaller.msi`'s `SetWritePermissions` finds icacls.exe, which
grants `BUILTIN\Users` the entry on the version folder, and returns 0. Other installers and scripts that call
icacls get Windows' answers. The tests: `crates/acl-text/src/tests.rs` runs 231
of the run's grant, deny, remove and trustee cases and its 40 command-line
cases over an in-memory file system and checks the output, the exit code and
the DACL left; `rtl` checks the SID strings, descriptor strings and account
tables against the run; `nt-layer` checks the label reads and writes.
