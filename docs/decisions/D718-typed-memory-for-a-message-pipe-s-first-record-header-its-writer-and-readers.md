# D718. Typed memory for a message pipe's first-record header: its writer and readers

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The header of the first record of a long message on a
message pipe's socket (D285's `F` record) becomes one packed `#[repr(C)]`
struct, `FirstHead` in `crates/nt-layer/src/named.rs`, which the writer
and every reader use (D688 rules 5 and 8). No byte changes: it keeps
D285's 13 bytes, and no pipe `VERSION` changes (D688 rule 11).

**The bytes** (little-endian, unaligned; offsets in bytes): `tag` (`u8`,
`F`, 0x46) at 0, `total` (`u64`, the message's whole length) at 1 and
`serial` (`u32`, the writer's direction counter in the flow block, D286)
at 9. The struct is `#[repr(C, packed)]`: on the socket the header has no
alignment and no hole, and it is 13 bytes. It is read from received bytes
whose length is checked first (exactly 13), as D688 rule 12 asks of a wire
format, never projected over them.

**Writer.** `named.rs` `write_step`: the first record of a message longer
than one record (65,536 bytes, `CAP`) is the header, then the first
65,536 bytes of the message, sent as one `SOCK_SEQPACKET` record.

**Readers** (all in `named.rs`):
- `pull`: takes an `F` record into the reader's rest of a message (D284),
  keeping `total` to know how much is still to come and `serial` to match
  the flow block's cut serial;
- `first_record_length` (through `NamedEnd::queued`): the first
  message's length that a peek reports when an `F` record is next, its
  `total`;
- `peek`: skips the 13 header bytes before the payload it copies (the
  header's length only).

**Between processes, no version of its own.** Both ends of a pipe may be
different minwine processes of the prefix, so the header crosses a process
boundary. Its layout stays exactly D285's, so nothing changes for a peer:
D688 rule 11 asks for a version change only when a shared layout changes.
The framing has no version field; the pipe's `lock` file (magic
`0x5050574D`, version 1, D704) is what peers check, and it is unchanged.

**Context.** `FirstHead` was a two-field Rust struct with a hand-written
codec (`b[1..9]`, `b[9..]`), which the byte-offset rule (D716) flagged.
D688 rule 8 asks for an entry naming the readers and writers of a layout
shared across processes before it is typed. D285 decided the framing and
stays as decided; the other records (`M`, `C`, `A`) are one tag byte and a
payload, with no header to type.

**Rules out.** A second spelling of the header (byte offsets in a reader
or the writer), and a change of its bytes without a new entry and a change
of the pipe's version. The module's test still spells the 13 bytes by
hand, as an independent check.
