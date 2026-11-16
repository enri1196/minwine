# Benchmark report

Revision 58093736ac58, host cachyos-pc, 5 warmups and 30 samples per engine and workload. Engines: wine znver4 build (wine 11.21-1.1 from cachyos-extra-znver4, x86_64_v4; not pinned), proton pinned to GE-Proton11-7 (D101, D102; see metadata.txt). ns-per-op comes from the guest's own QPC-timed batch, including validation and loop overhead; entry-ms is launch to the CRT-less entry point's first output, lifetime-ms launch to exit, both host-measured. Wine and Proton run with a warm persistent wineserver; Proton through `proton runinprefix`.

| workload | metric | minwine median (IQR) | wine median (IQR) | proton median (IQR) | wine/minwine | proton/minwine |
|---|---|---:|---:|---:|---:|---:|
| critical-section | lifetime-ms | 19.103 (0.144) | 20.286 (0.177) | 312.398 (5.552) | 1.06 | 16.35 |
| critical-section | ns-per-op | 8.168 (0.013) | 8.221 (0.015) | 8.593 (0.024) | 1.01 | 1.05 |
| critical-section-contention | lifetime-ms | 36.159 (2.996) | 79.736 (1.188) | 381.542 (4.191) | 2.21 | 10.55 |
| critical-section-contention | ns-per-op | 33.321 (2.907) | 75.938 (1.076) | 87.069 (1.934) | 2.28 | 2.61 |
| directory-list | lifetime-ms | 665.377 (2.841) | 881.503 (6.677) | 1201.799 (14.424) | 1.32 | 1.81 |
| directory-list | ns-per-op | 2503014.500 (18515.000) | 2944346.000 (25600.500) | 2934412.750 (20850.750) | 1.18 | 1.17 |
| event-ping-pong | lifetime-ms | 15.367 (0.255) | 44.516 (7.439) | 336.971 (8.715) | 2.90 | 21.93 |
| event-ping-pong | ns-per-op | 629.517 (14.905) | 2041.957 (371.727) | 2144.465 (386.066) | 3.24 | 3.41 |
| file-open-read-close | lifetime-ms | 77.719 (0.465) | 363.102 (1.522) | 759.968 (6.542) | 4.67 | 9.78 |
| file-open-read-close | ns-per-op | 3742.700 (26.549) | 17963.570 (78.275) | 23244.215 (179.138) | 4.80 | 6.21 |
| file-read-write | lifetime-ms | 76.948 (0.485) | 78.978 (0.825) | 370.631 (5.211) | 1.03 | 4.82 |
| file-read-write | ns-per-op | 741.202 (4.870) | 751.867 (8.926) | 753.654 (6.534) | 1.01 | 1.02 |
| heap-alloc-free | lifetime-ms | 7.153 (0.153) | 12.410 (0.212) | 302.962 (4.327) | 1.73 | 42.36 |
| heap-alloc-free | ns-per-op | 21.795 (0.041) | 43.142 (0.192) | 40.820 (0.432) | 1.98 | 1.87 |
| iocp-read | lifetime-ms | 59.549 (7.431) | 117.356 (7.658) | 406.711 (9.214) | 1.97 | 6.83 |
| iocp-read | ns-per-op | 2825.392 (373.114) | 5670.733 (380.518) | 5591.702 (293.546) | 2.01 | 1.98 |
| load-library-loaded | lifetime-ms | 43.606 (0.578) | 183.528 (3.731) | 628.851 (5.204) | 4.21 | 14.42 |
| load-library-loaded | ns-per-op | 815.967 (13.283) | 3594.171 (73.979) | 6668.952 (77.090) | 4.40 | 8.17 |
| nt-query | lifetime-ms | 14.863 (0.117) | 264.311 (14.059) | 545.140 (24.720) | 17.78 | 36.68 |
| nt-query | ns-per-op | 133.361 (0.559) | 2605.020 (140.662) | 2516.503 (170.111) | 19.53 | 18.87 |
| pipe-ping-pong | lifetime-ms | 106.859 (11.090) | 420.428 (15.976) | 708.946 (13.132) | 3.93 | 6.63 |
| pipe-ping-pong | ns-per-op | 5147.620 (310.402) | 20829.745 (792.005) | 20655.007 (386.320) | 4.05 | 4.01 |
| pipe-stream | lifetime-ms | 7.834 (0.151) | 21.612 (1.483) | 314.327 (4.644) | 2.76 | 40.12 |
| pipe-stream | ns-per-op | 1209.717 (23.389) | 4349.561 (348.676) | 4495.227 (515.265) | 3.60 | 3.72 |
| printf | lifetime-ms | 13.056 (0.216) | 23.088 (0.219) | 315.078 (2.993) | 1.77 | 24.13 |
| printf | ns-per-op | 75.774 (0.252) | 176.858 (1.445) | 185.942 (1.060) | 2.33 | 2.45 |
| qpc | lifetime-ms | 16.670 (0.089) | 60.172 (0.380) | 358.425 (4.681) | 3.61 | 21.50 |
| qpc | ns-per-op | 13.891 (0.142) | 56.455 (0.305) | 65.194 (0.224) | 4.06 | 4.69 |
| registry-enum | lifetime-ms | 56.020 (0.836) | 146.187 (7.805) | 435.493 (11.072) | 2.61 | 7.77 |
| registry-enum | ns-per-op | 990.266 (16.898) | 2801.938 (152.787) | 2772.712 (154.375) | 2.83 | 2.80 |
| registry-hkcr | lifetime-ms | 60.360 (0.865) | 179.776 (10.231) | 461.257 (17.048) | 2.98 | 7.64 |
| registry-hkcr | ns-per-op | 2706.387 (24.484) | 8764.097 (513.673) | 8225.075 (771.298) | 3.24 | 3.04 |
| registry-query | lifetime-ms | 32.650 (1.036) | 182.081 (9.974) | 463.910 (8.258) | 5.58 | 14.21 |
| registry-query | ns-per-op | 1331.615 (24.796) | 8884.235 (502.595) | 8402.733 (565.339) | 6.67 | 6.31 |
| registry-set | lifetime-ms | 39.492 (1.768) | 59.683 (6.897) | 347.649 (7.512) | 1.51 | 8.80 |
| registry-set | ns-per-op | 1693.410 (68.665) | 2762.845 (322.872) | 2697.278 (279.960) | 1.63 | 1.59 |
| seh-throw-catch | lifetime-ms | 33.602 (0.185) | 66.136 (1.321) | 356.836 (2.442) | 1.97 | 10.62 |
| seh-throw-catch | ns-per-op | 1541.495 (5.029) | 3116.540 (63.851) | 3110.217 (44.910) | 2.02 | 2.02 |
| sleep-1ms | lifetime-ms | 527.948 (0.254) | 528.985 (0.295) | 820.481 (6.530) | 1.00 | 1.55 |
| sleep-1ms | ns-per-op | 1050209.500 (451.000) | 1050271.800 (338.300) | 1050422.900 (363.100) | 1.00 | 1.00 |
| srw-contention | lifetime-ms | 31.725 (0.870) | 103.991 (1.348) | 396.586 (4.779) | 3.28 | 12.50 |
| srw-contention | ns-per-op | 28.965 (0.935) | 100.231 (1.283) | 101.217 (1.500) | 3.46 | 3.49 |
| startup-entry | entry-ms | 2.381 (0.177) | 3.597 (0.234) | 284.660 (3.618) | 1.51 | 119.53 |
| startup-entry | lifetime-ms | 2.653 (0.191) | 3.695 (0.229) | 294.884 (3.638) | 1.39 | 111.15 |
| threadpool-work | lifetime-ms | 29.711 (0.731) | 71.954 (18.961) | 348.296 (20.746) | 2.42 | 11.72 |
| threadpool-work | ns-per-op | 524.967 (10.337) | 1363.084 (377.391) | 999.933 (407.078) | 2.60 | 1.90 |
| virtual-alloc-free | lifetime-ms | 129.458 (1.551) | 149.564 (1.685) | 425.399 (4.228) | 1.16 | 3.29 |
| virtual-alloc-free | ns-per-op | 2532.278 (31.966) | 2912.622 (32.077) | 2600.912 (25.332) | 1.15 | 1.03 |
| wait-multiple | lifetime-ms | 55.728 (0.713) | 102.625 (0.429) | 394.453 (6.584) | 1.84 | 7.08 |
| wait-multiple | ns-per-op | 264.202 (3.442) | 493.937 (1.771) | 500.122 (2.672) | 1.87 | 1.89 |
