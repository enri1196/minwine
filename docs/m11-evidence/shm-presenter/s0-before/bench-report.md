# Benchmark report

Revision 95cdc6f99a77-dirty, host cachyos-pc, 5 warmups and 25 samples per engine and workload. Engines: minwine only (D101, D102; see metadata.txt). ns-per-op comes from the guest's own QPC-timed batch, including validation and loop overhead; entry-ms is launch to the CRT-less entry point's first output, lifetime-ms launch to exit, both host-measured. Wine and Proton run with a warm persistent wineserver; Proton through `proton runinprefix`.

| workload | metric | minwine median (IQR) |
|---|---|---:|
| gdi-bitblt | lifetime-ms | 85.669 (1.779) |
| gdi-bitblt | ns-per-op | 39064.300 (650.350) |
| gdi-stretchdib-8bpp | lifetime-ms | 194.205 (2.239) |
| gdi-stretchdib-8bpp | ns-per-op | 93570.100 (771.800) |
| gdi-window-present | lifetime-ms | 413.994 (5.029) |
| gdi-window-present | ns-per-op | 89247.100 (2229.400) |
| peek-message-empty | lifetime-ms | 406.644 (3.883) |
| peek-message-empty | ns-per-op | 171.655 (3.246) |
| startup-entry | entry-ms | 6.571 (0.427) |
| startup-entry | lifetime-ms | 7.124 (0.443) |
