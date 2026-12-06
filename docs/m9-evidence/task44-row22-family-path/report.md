# Benchmark report

Revision 7392dcbc5d01-dirty, host cachyos-pc, 5 warmups and 30 samples per engine and workload. Engines: wine znver4 build (wine 11.23-1.1 from cachyos-extra-znver4, x86_64_v4; not pinned), proton pinned to GE-Proton11-7 (D101, D102; see metadata.txt). ns-per-op comes from the guest's own QPC-timed batch, including validation and loop overhead; entry-ms is launch to the CRT-less entry point's first output, lifetime-ms launch to exit, both host-measured. Wine and Proton run with a warm persistent wineserver; Proton through `proton runinprefix`.

| workload | metric | minwine median (IQR) | wine median (IQR) | proton median (IQR) | wine/minwine | proton/minwine |
|---|---|---:|---:|---:|---:|---:|
| event-ping-pong | lifetime-ms | 5.690 (0.259) | 44.366 (7.464) | 337.413 (7.643) | 7.80 | 59.30 |
| event-ping-pong | ns-per-op | 120.977 (5.847) | 2037.938 (370.332) | 2045.015 (270.118) | 16.85 | 16.90 |
| event-ping-pong-named | lifetime-ms | 18.743 (0.433) | 42.025 (4.915) | 338.447 (6.915) | 2.24 | 18.06 |
| event-ping-pong-named | ns-per-op | 763.413 (21.477) | 1918.287 (240.851) | 2116.047 (304.949) | 2.51 | 2.77 |
| event-ping-pong-process | lifetime-ms | 19.235 (0.262) | 43.141 (7.551) | 335.169 (7.221) | 2.24 | 17.43 |
| event-ping-pong-process | ns-per-op | 637.832 (7.941) | 1815.762 (361.401) | 1776.895 (211.910) | 2.85 | 2.79 |
