# MSI install evidence (installer slice 3d)

`run-49606840429/` is the unedited output artifact of the `m11-three-games-windows` workflow,
run 49606840429. It was dispatched on 2026-12-15 on branch
`claude/trusting-lovelace-ha3vua` at commit 563c924, with the user's yes for that run.

- **The probe:** `tests/guest-progs/m11_msi_install_probe.c`.
- **The package:** `tests/fixtures/msi/install.msi`, copied as `m11_msi_install.msi`.
- **The runner:** Windows Server 2025.
- **The run's own files:**
  - `SHA256SUMS` lists every file in the run's folder (`sha256sum -c SHA256SUMS` passes);
  - `source-revision.txt` names the commit that was built.

Every probe of the workflow ran and exited 0. The msi probe's output is
`m11_msi_install_probe-stdout.txt`. What it shows is recorded in D892
(`docs/decisions/D892-m11-installer-slice-3d-registers-a-per-machine-product-in-the-layout-native-run-49606840429-shows.md`).
D891 says what the probe does.
