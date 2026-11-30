# D17. Wine oracle pinned to 11.20, Vulkan drivers off (M0)

- **Status:** active
- **Recorded:** —
- **Milestone:** M0
- **Amended by:** D172, D602
- **Superseded by:** —

The plan asked for a pinned Wine version, but nothing enforced one. `cargo xtask oracle` now refuses to record unless `wine --version` prints `wine-11.20` (`oracle::WINE_VERSION`; the Arch package `wine 11.20-1.1` at `/usr/bin/wine`). Wine's `win10` setting reports 10.0.19045 in this version (D9; checked with `cmd /c ver`). Changing the pin means re-recording every case under `tests/conformance/`.

The oracle also sets `VK_LOADER_DRIVERS_DISABLE=*`. Wine's display side probes Vulkan even with no display, and on the recording machine Mesa wrote `WARNING: radv is not a conformant Vulkan implementation` into the program's stderr. That line depends on the host GPU and must not end up in golden files.
