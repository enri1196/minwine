# Benchmark report

Revision 689240720f04, host cachyos-pc, 5 warmups and 25 samples per engine and workload. Engines: minwine only (D101, D102; see metadata.txt). ns-per-op comes from the guest's own QPC-timed batch, including validation and loop overhead; entry-ms is launch to the CRT-less entry point's first output, lifetime-ms launch to exit, both host-measured. Wine and Proton run with a warm persistent wineserver; Proton through `proton runinprefix`.

| workload | metric | minwine median (IQR) |
|---|---|---:|
| gdi-bitblt | lifetime-ms | 86.844 (1.071) |
| gdi-bitblt | ns-per-op | 39256.300 (402.700) |
| gdi-stretchdib-8bpp | lifetime-ms | 195.133 (2.276) |
| gdi-stretchdib-8bpp | ns-per-op | 94170.050 (1075.500) |
| gdi-window-present | lifetime-ms | 480.530 (41.424) |
| gdi-window-present | ns-per-op | 132653.150 (21014.950) |
| peek-message-empty | lifetime-ms | 388.396 (2.567) |
| peek-message-empty | ns-per-op | 177.372 (2.600) |
| startup-entry | entry-ms | 7.418 (0.894) |
| startup-entry | lifetime-ms | 7.953 (0.926) |
