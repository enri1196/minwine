# D716. check-lints' byte-offset rule: layouts spelled as byte offsets in byte buffers (amends D688)

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** D721
- **Superseded by:** —

**Decision.** `cargo xtask check-lints` gains a second D688 rule 13 source
rule, `byte-offset`. It flags a fixed layout read or written by byte
offsets into a byte buffer, as in `u64::from_le_bytes(h[8 + 8 * i..16 + 8 *
i].try_into()..)` or `u32_at(b, 8)`. `computed-address` cannot see these:
the offset is in a slice or a helper's argument, not in a guest address.
The rule warns for now (D682 item 7's pattern). It becomes an error
everywhere, with no per-file list, in the commit that removes its last
`layout` finding. Its homes are named files, each with a reason in the
check. Test code is not checked.

**Amends D688 rule 13.** Its "new `check-lints` rule" covered bare
accessors on computed guest addresses. This entry adds a rule over byte
buffers, the host crates' `nt-abi` decoders and `put32` builders included.
The rest of rule 13 still holds: coverage first, a warning at first, an
error at the end.

**Who decided.** On 2026-12-05 the user asked for "fully typed" to be
true by check, not only by audit. The decision follows that request. The
heuristics and the homes are the ones measured on today's tree.

## What it flags

The rule reads each line of code, with comments and the text of string
literals ignored. It reports the first finding on the line.

- **A byte helper at a literal offset.** The helpers are the repository's
  own buffer-and-offset functions: `u32_at`, `u16at`, `le_u32`,
  `put_u64`, `put32`, `get64`, `rd16`, `wr32`, `le32`, `w64`, `p16` and the
  like. Each name has a width of 8, 16, 32 or 64. The offset is checked
  where each form keeps it:
  - a free call takes the buffer first, so the offset is the second
    argument;
  - a method, or a closure over its buffer, takes the offset alone;
  - examples: `u32_at(b, 8)`, `put32(buf, o + 12, v)`, `self.w64(4)`.

  Three shapes are left out:
  - `get_u32` and `set_u32` take a class;
  - `ld32` and `st32` take a typed pointer;
  - `u32le` appends to a buffer.
- **A slice at a literal offset, on a line that encodes or decodes a
  value.** The encoders and decoders are `from_*_bytes`, `to_*_bytes`,
  `try_into`, `read_from`, `write_to` and the helpers. The slice's start
  must be literal-based (`b[8..16]`, `h[8 + 8 * i..]`, `b[o + 4..o + 8]`),
  or the slice has no start and its end is literal (`b[..4]`).
- **An array that decodes bytes at a literal index.** With `from_*_bytes`
  on the line, the first element of an array literal is at a nonzero
  literal-based index, as in `[sd[2], sd[3]]`.

"Literal-based" means the expression adds an integer literal (`8`,
`0x3C`, `o + 4`, `len - 4`). A literal that only scales or divides is a
stride, not an offset: `2 * i`, `r + 4 * x`, `i / 64`.

## What it passes

The rule tells ordinary indexing from a layout. It passes:
- **A line with no value codec.** `v[0]`, `args[2]`, `s[1..]` and
  `n: u32 = args[2].try_into()?` are indexing or conversion, not a
  decoding. `copy_from_slice` alone does not make a line a codec, because
  it copies arrays of pointers, colours or UTF-16 as often as bytes.
- **A cursor and a width.** `b[p..p + 4]` is a parser's cursor, with the
  value's width at the end of the slice.
- **One head slot then a payload.** In `v[1..1 + args.len()]`, slot 0
  holds a selector, a count or a flags byte (the call vectors).
- **Elements after an array's first, and a decoded chunk.** In
  `[b[i], b[i + 1]]` only the first element is checked, and `[c[0], c[1]]`
  is a whole chunk decoded.
- **The bytes of a value.** `x.to_be_bytes()[2..]` slices a value's own
  bytes.
- **Array literals and types,** such as `[0u8; 4]` and `&[1, 2]`.

Each heuristic has a positive and a negative line in `xtask/src/checks.rs`'s
tests.

## The homes

The rule does not look at these files. Each is one file, and the check
gives a one-line reason for it.

- **Test code.** These are the files named `tests.rs` or `*_tests.rs`,
  files under a `tests/` directory, and every line from an inline
  `#[cfg(test)] mod name {` to the end of its file. Tests spell layouts by
  hand on purpose, as an independent cross-check of the structs. One file
  is named in the list: `crates/pe/src/builder.rs`, the PE writer that only
  tests use (`#[cfg(test)] mod builder;`).
- **The typed-access machinery.** These files turn structs into bytes and
  back:
  - `nt_types::abi`'s `plain.rs`;
  - `guest-mem`'s `lib.rs` (`read_pod`/`write_pod`);
  - guest-common's `ptr.rs`.
- **D688 rule 12's parsers** of byte formats that no SDK header declares as
  a struct:
  - `nt-layer/src/cursors/png.rs`: PNG chunks and IHDR;
  - `registry/src/regf.rs`: the regf hive format;
  - `registry/src/format.rs`: minwine's checkpoint and journal records
    (D304);
  - `rtl/src/mui.rs`: the RT_MUI configuration;
  - `crt/src/fdinherit.rs`: the CRT's `lpReserved2` descriptor block;
  - `runtime/src/identity.rs`: its PNG writer and version-resource
    strings.

A file can mix a parser with an SDK struct read by offsets. Examples are
`winmm` `sound.rs` (RIFF, then `WAVEFORMATEX.cbSize`), `pe-core`
`resource_file.rs` and `resource_write.rs` (the resource tree and the PE
headers that `pe_core::image` already types), and nt-layer `cursors.rs`
(`BITMAPINFOHEADER`). Such a file is not a home. It joins the list in the
commit that types its struct reads, if only format code is left in it.

## Warn, then deny

The rule warns now, with 192 findings in 45 files when recorded:
- 150 are layouts;
- 29 are codecs;
- 13 are other: format lines inside mixed files, a thunk's machine code,
  and `SAFEARRAY`'s IID/VARTYPE overlap.

The layouts migrate in batches by area under D688's rules: coverage
first, one definition, the same bytes. This entry migrates none.

The rule denies in the commit that removes its last `layout` finding. In
that commit:
- a file left with only codec or format findings becomes a home, with its
  reason;
- `deny` becomes true.

No per-file deny list is kept. `SourceRule::deny_in` stays available if a
batch wants a cleared file pinned before the end.

## What it does not see

The rule is line-based and blind to types, so it misses some layouts:
- an offset that is a named constant (`fs::ENTRIES + 8 * i`,
  `o + O_WAITERS`);
- a closure with a generic name (`u(4)`, `rd(&info, 16)`);
- a slice taken on one line and decoded on another;
- a field at offset 0 read through an array (`[b[0], b[1]]`);
- a store of a single byte (`b[3] = x`).

The audit still covers these. The rule is a floor, not a proof.
