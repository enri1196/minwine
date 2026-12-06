# Benchmark report

Revision bc11c07ecc72-dirty, host cachyos-pc, 5 warmups and 30 samples per engine and workload. Engines: wine znver4 build (wine 11.23-1.1 from cachyos-extra-znver4, x86_64_v4; not pinned), proton pinned to GE-Proton11-7 (D101, D102; see metadata.txt). ns-per-op comes from the guest's own QPC-timed batch, including validation and loop overhead; entry-ms is launch to the CRT-less entry point's first output, lifetime-ms launch to exit, both host-measured. Wine and Proton run with a warm persistent wineserver; Proton through `proton runinprefix`.

| workload | metric | minwine median (IQR) | wine median (IQR) | proton median (IQR) | wine/minwine | proton/minwine |
|---|---|---:|---:|---:|---:|---:|
| iocp-pipes | lifetime-ms | 158.973 (4.187) | 531.041 (12.393) | 834.164 (13.279) | 3.34 | 5.25 |
| iocp-pipes | ns-per-op | 2112.006 (33.168) | 8041.682 (190.297) | 8109.152 (182.719) | 3.81 | 3.84 |
| pipe-stream | lifetime-ms | 8.520 (0.257) | 22.256 (2.041) | 318.188 (10.515) | 2.61 | 37.35 |
| pipe-stream | ns-per-op | 1224.023 (25.500) | 4547.473 (452.930) | 4495.325 (446.698) | 3.72 | 3.67 |
