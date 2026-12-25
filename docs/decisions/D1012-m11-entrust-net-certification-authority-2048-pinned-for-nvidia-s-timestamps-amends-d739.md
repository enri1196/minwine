# D1012. M11: Entrust.net Certification Authority (2048) pinned for NVIDIA's timestamps (amends D739)

- **Status:** active
- **Recorded:** 2026-12-20
- **Milestone:** M11
- **Amended by:** D1229
- **Superseded by:** —

wintrust trusts a fifth pinned root: Entrust.net Certification Authority
(2048), `crates/certs/roots/entrust-net-certification-authority-2048.cer`
(SHA-1 `503006091d97d4f5ae39f7cbe7927d7d652d3431`), with a row in
`crates/certs/roots/README.md` and an entry in `crates/certs/src/roots.rs`.
It is trusted for client authentication, code signing, secure email and
time stamping only. This amends D739 §5's list of pinned roots.

## Why

God of War Ragnarök ships NVIDIA Streamline's plug-ins (`sl.common.dll`,
`sl.dlss.dll`, `sl.dlss_g.dll`, `sl.pcl.dll`, `sl.reflex.dll`). Streamline
checks each with WinVerifyTrust before it loads it (D1015). Their RFC 3161
timestamps are signed by Entrust TSA1 under Entrust Timestamping CA - TS1,
whose root is this one. Without it WinVerifyTrust gave
`TRUST_E_TIME_STAMP` (`0x80096005`) for each file and `slInit` failed.

## Source and usages

- The certificate is Microsoft's copy:
  `ctldl.windowsupdate.com/.../trustedr/en/503006091d97d4f5ae39f7cbe7927d7d652d3431.crt`.
- The usages are its `authroot.stl` entry's `CERT_ENHKEY_USAGE`
  (1.3.6.1.4.1.311.10.11.9), minus the usages its
  `CERT_DISALLOWED_ENHKEY_USAGE` (1.3.6.1.4.1.311.10.11.127) has disallowed
  since 2025-04-16 (`CERT_DISALLOWED_FILETIME`, 1.3.6.1.4.1.311.10.11.126).
  - Dropped: EFS, the IPsec usages and server authentication.
  - Kept: client authentication, code signing, secure email, time stamping.
- The `authrootstl.cab` read has the SHA-256 the README already records:
  it is the same `authroot.stl` as D739's and D863's.

That Windows applies the disallowed usages this way to a timestamp's
chain is Learn's description of the CTL properties, not observed.
`cargo test -p certs` checks the README row against the file, as for the
other pinned roots; `tests::real::streamline_plugins_verify_with_their_nested_nvidia_key`
checks the five plug-ins when `MINWINE_STREAMLINE_DIR` names their folder.
