# Benchmark report

Revision 87415b7f548b-dirty, host cachyos-pc, 5 warmups and 10 samples per engine and workload. Engines: wine znver4 build (wine 11.23-1.1 from cachyos-extra-znver4, x86_64_v4; not pinned), proton pinned to GE-Proton11-7 (D101, D102; see metadata.txt). ns-per-op comes from the guest's own QPC-timed batch, including validation and loop overhead; entry-ms is launch to the CRT-less entry point's first output, lifetime-ms launch to exit, both host-measured. Wine and Proton run with a warm persistent wineserver; Proton through `proton runinprefix`.

| workload | metric | minwine median (IQR) | wine median (IQR) | proton median (IQR) | wine/minwine | proton/minwine |
|---|---|---:|---:|---:|---:|---:|
| gdi-bitblt | lifetime-ms | 81.090 (1.316) | 74.759 (43.608) | 410.856 (10.156) | 0.92 | 5.07 |
| gdi-bitblt | ns-per-op | 38675.575 (599.388) | 18375.250 (481.362) | 18427.475 (171.650) | 0.48 | 0.48 |
| gdi-stretchdib-8bpp | lifetime-ms | 186.678 (0.610) | 195.302 (3.446) | 525.746 (5.414) | 1.05 | 2.82 |
| gdi-stretchdib-8bpp | ns-per-op | 91549.925 (350.175) | 78156.250 (769.738) | 77154.825 (496.662) | 0.85 | 0.84 |
