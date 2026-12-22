# Benchmark report

Revision d16a82427063, host cachyos-pc, 5 warmups and 25 samples per engine and workload. Engines: minwine only (D101, D102; see metadata.txt). ns-per-op comes from the guest's own QPC-timed batch, including validation and loop overhead; entry-ms is launch to the CRT-less entry point's first output, lifetime-ms launch to exit, both host-measured. Wine and Proton run with a warm persistent wineserver; Proton through `proton runinprefix`.

| workload | metric | minwine median (IQR) |
|---|---|---:|
| gdi-bitblt | lifetime-ms | 85.409 (1.369) |
| gdi-bitblt | ns-per-op | 38358.250 (212.950) |
| gdi-stretchdib-8bpp | lifetime-ms | 191.887 (0.457) |
| gdi-stretchdib-8bpp | ns-per-op | 92528.400 (372.700) |
| gdi-window-present | lifetime-ms | 352.650 (1.618) |
| gdi-window-present | ns-per-op | 68709.700 (1025.800) |
| peek-message-empty | lifetime-ms | 382.332 (1.424) |
| peek-message-empty | ns-per-op | 170.273 (1.077) |
| startup-entry | entry-ms | 6.520 (0.514) |
| startup-entry | lifetime-ms | 7.050 (0.588) |
