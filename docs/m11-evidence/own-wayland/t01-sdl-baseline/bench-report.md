# Benchmark report

Revision f6e53aca28aa, host vm, 5 warmups and 25 samples per engine and workload. Engines: minwine only (D101, D102; see metadata.txt). ns-per-op comes from the guest's own QPC-timed batch, including validation and loop overhead; entry-ms is launch to the CRT-less entry point's first output, lifetime-ms launch to exit, both host-measured. Wine and Proton run with a warm persistent wineserver; Proton through `proton runinprefix`.

| workload | metric | minwine median (IQR) |
|---|---|---:|
| gdi-window-present | lifetime-ms | 950.087 (41.763) |
| gdi-window-present | ns-per-op | 358470.600 (20754.700) |
| peek-message-empty | lifetime-ms | 920.264 (310.824) |
| peek-message-empty | ns-per-op | 698.518 (312.367) |
| startup-entry | entry-ms | 7.736 (1.589) |
| startup-entry | lifetime-ms | 9.231 (1.591) |
