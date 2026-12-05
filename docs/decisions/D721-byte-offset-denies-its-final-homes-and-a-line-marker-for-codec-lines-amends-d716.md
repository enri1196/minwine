# D721. byte-offset denies: its final homes, and a line marker for codec lines (amends D716)

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** `cargo xtask check-lints`' `byte-offset` rule (D716) is an
error everywhere. A byte encoding that stays is exempted in one of two
ways, whichever exempts less:
- **A file home** in `BYTE_OFFSET_HOMES`, with a one-line reason, when the
  file's whole job is the format or the codec.
- **A line marker** on each codec line of a file that holds anything else:
  a trailing `// byte-offset: <reason>` comment. It silences that line
  only.

D716 had file homes only. The line marker is new: it lets a mixed file
keep its typed struct reads under the rule while one codec line in it is
exempt.

**Amends D716.** Three points of D716 change:
- **Exemptions.** D716 named whole files only ("each is one file"). The
  homes stay; a codec line inside a file that is not a home now takes a
  marker instead.
- **When it denies.** D716 said the rule denies "in the commit that
  removes its last `layout` finding". The last one went with cng's opaque
  key blobs (902eb3d1). The fast-sync arena's named-constant offsets
  (D720), which the rule cannot see, were typed after it. Denial comes in
  the close-out commit, once the 33 codec and other findings left are
  homed or marked.
- **Its homes.** The list below is final for step 7. D716's other rules
  hold: test code is not checked, there is no per-file deny list, and
  `SourceRule::deny_in` stays available.

**Who decided.** The user, on 2026-12-05: shown `read_security_descriptor`'s
hand-sliced absolute form and the rule that would catch it, they answered
"This is worth it!!! Go ahead!!!", asking for the rule through to deny.
Exempting the codec findings as narrowly as possible (a file home only
where the file's whole job is the codec, a line marker wherever a home
would exempt more) is the close-out's (batch B7) choice.

## The line marker

The rule reads a line's code before its first `//`, as it did. The text
after that `//` is the marker when it is `byte-offset:` followed by a
reason:
- A marker with a reason silences the finding on its own line. The next
  line, with the same code, is still checked.
- A marker with no reason (`// byte-offset:`) silences nothing.
- A marker on a line with no finding is itself an error. A marker cannot
  sit on a line of its own, and it cannot outlive the code it excused.
- A doc comment (`/// byte-offset: ...`) is not a marker.
- The other source rules (`path-outside-crate`, `raw-allocation`,
  `computed-address`) take no marker: `SourceRule::marker` is true for
  `byte-offset` only.

`xtask/src/checks.rs`' test
`a_line_marker_with_a_reason_silences_exactly_its_own_line` shows each
case.

The markers when recorded, 30 lines in 10 files:

| file | lines | what the bytes are |
|---|---|---|
| combase `activate.rs` | 2 | a CLSID's 16 bytes as two words, a table key |
| combase `guid.rs` | 2 | `CoCreateGuid`: two random words into the new GUID |
| combase `marshal.rs` | 3 | minwine's IPID: an id, then the object; no SDK layout |
| cng `aead.rs` | 7 | GCM's IV length block, inc32 counter and length block (SP 800-38D); CCM's AAD length (SP 800-38C) |
| cng `asym/ecc.rs` | 1 | an X25519 public key: the material's X |
| com `variant.rs` | 3 | a `VARIANT` arm in its 8-byte union's low bytes, by `VARTYPE` |
| nt-types `abi/win32.rs` | 2 | `Guid::from_bytes`, the GUID codec as a `const fn` (`Plain` is not const) |
| nt-types `abi/ole.rs` | 2 | `SafeArrayPrefix`: an IID whose last 4 bytes are the `VARTYPE` |
| platform `audio.rs` | 6 | RFC 9562's UUID fields; the GUID's bytes (platform may not depend on nt-types, `check-platform-deps`); SHA-1's length block |
| registry `store.rs` | 2 | the 16-byte boot id as two words |

Three of them are a GUID's bytes: `Guid::from_bytes`, `SafeArrayPrefix`
and platform's `Guid::to_bytes`. The first two are the codec inside the
typed struct. Platform's is its own copy, because it may not use the
nt-types struct.

aead's file is not a home: it also holds
`BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO` (`AuthenticatedCipherModeInfo`).

## The homes

The final list, 16 files:
- **The typed-access machinery** (D716): nt-types `abi/plain.rs`,
  guest-mem `lib.rs`, guest-common `ptr.rs`.
- **The test-only PE writer** (D716): pe `builder.rs`.
- **D688 rule 12's formats** (D716): nt-layer `cursors/png.rs`, registry
  `regf.rs` and `format.rs`, rtl `mui.rs`, crt `fdinherit.rs`, runtime
  `identity.rs`.
- **Mixed files that joined once their struct reads were typed**, as D716
  allowed:
  - pe-core `resource_file.rs`: the root `VS_VERSIONINFO` block's header
    is left (758d28fe typed the tree and `VS_FIXEDFILEINFO`);
  - pe-core `resource_write.rs`: `BeginUpdateResource`'s table of
    records (0ed87020 typed the headers and the tree);
  - winmm `sound.rs`: RIFF/WAVE chunk tags and sizes (a91e21bb typed the
    `fmt ` chunk's `WAVEFORMATEX`).
  nt-layer `cursors.rs`, the fourth mixed file D716 named, is not a home.
  9f072401 typed its DIB headers, and no finding is left in it.
- **Codec files, added now:**
  - cng `gmac.rs`: AES-GMAC, GHASH's length block;
  - cng `xof.rs`: SP 800-185's `left_encode`/`right_encode` for KMAC;
  - loader `thunks.rs`: the fail-closed thunks' x86-64 machine code. The
    stub's `RawCall` displacements come from `offset_of!` (D700).

## What it still does not see

The rule is still line-based and blind to types. It misses:
- an offset that is a named constant (`fs::ENTRIES + 8 * i`,
  `o + O_WAITERS`);
- a closure with a generic name (`u(4)`, `rd(&info, 16)`);
- a slice taken on one line and decoded on another, or a call split over
  lines;
- a field at offset 0 read through an array (`[b[0], b[1]]`);
- a store of a single byte (`b[3] = x`);
- a home's or a marker's reason: the rule checks that a reason is there,
  not that it is true. Review checks it.

The step 7 batches fixed these forms where they were fixed layouts in the
files they touched. The rule is a floor, not a proof, as D716 said.
