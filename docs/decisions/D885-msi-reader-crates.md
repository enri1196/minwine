# D885. The MSI reader uses the msi and cfb crates; cabinets stay on zune-inflate

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** D920, D1198
- **Superseded by:** —

**Decision.** The MSI reader (slice 2 of D874) takes two new host-side dependencies: `msi` 0.11.1 (MIT) and the `cfb` version that `msi` requires (MIT). `msi` reads an MSI database through `cfb`, which reads the OLE compound file that holds it. The `cab` crate (0.6.0, MIT) is not adopted: cabinets are read with the repository's existing `zune-inflate` (0.2.54, pinned by D859), which already decompresses the MSZIP data the Visual C++ redistributable path uses. Cabinet headers are parsed in our own code. The MSI engine (slice 3: the install sequence, `msi.dll`, `msiexec.exe`, rollback and custom actions) stays ours. No crate is used for it.

**Context.** D874 scheduled MSI support in M11 and named an OLE reader, a table reader and CAB decompression as slice 2. Three crates were considered:
- `msi` 0.11.1 (MIT, rust-version 1.85): reads and writes MSI databases. Its dependencies are `cfb`, `byteorder`, `encoding_rs` (0.8), `uuid`, `fnv` and `web-time`. None of them is in `Cargo.lock` yet.
- `cfb` 0.17.0 (MIT, rust-version 1.74): reads and writes OLE compound files. Pulled in through `msi`; a direct dependency is not needed.
- `cab` 0.6.0 (MIT): reads and writes cabinets, with MSZIP and uncompressed support. LZX is decode-only and Quantum is not supported. Adopting it would add a second DEFLATE route next to `zune-inflate`.

The package files inspected so far contain two cabinets with MSZIP compression. The packages need no LZX or Quantum, so `zune-inflate` is enough for them. Whether a later package does use LZX is open; if one does, the decision is revisited then.

**Consequences.**
- `msi` and `cfb` are host-only: they go into a host crate (the crate is chosen when slice 2 starts), never into a `guest-dlls/` crate, which is `no_std` (CLAUDE.md, "Known pitfalls").
- `Cargo.toml` and `Cargo.lock` change when the first slice-2 code lands, not with this entry. This entry records the choice only.
- The crate versions above come from `cargo info` on crates.io on 2026-12-14. Each version is pinned in the lock file when it is added, as the repo pins its other dependencies.
- The MSI format is read through the crate, and the crate's behaviour is checked against Microsoft's documentation and the native observations recorded in `docs/m11-evidence/`. Where the crate and Windows differ, the difference is recorded as a decision.

**Rules out.** Adopting `cab` while `zune-inflate` covers the cabinets in use. Using a crate for the MSI engine. Putting the MSI readers in a guest crate. Adding any MSI or cabinet dependency without this entry.
