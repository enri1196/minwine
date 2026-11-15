# Benchmark report

Revision f5d592ec5bbf, host cachyos-pc, 5 warmups and 30 samples per engine and workload. Engines: wine znver4 build (wine 11.21-1.1 from cachyos-extra-znver4, x86_64_v4; not pinned), proton pinned to GE-Proton11-7 (D101, D102; see metadata.txt). ns-per-op comes from the guest's own QPC-timed batch, including validation and loop overhead; entry-ms is launch to the CRT-less entry point's first output, lifetime-ms launch to exit, both host-measured. Wine and Proton run with a warm persistent wineserver; Proton through `proton runinprefix`.

| workload | metric | minwine median (IQR) | wine median (IQR) | proton median (IQR) | wine/minwine | proton/minwine |
|---|---|---:|---:|---:|---:|---:|
| critical-section | lifetime-ms | 19.175 (0.116) | 20.257 (0.210) | 316.923 (4.768) | 1.06 | 16.53 |
| critical-section | ns-per-op | 8.161 (0.014) | 8.222 (0.011) | 8.586 (0.039) | 1.01 | 1.05 |
| critical-section-contention | lifetime-ms | 35.285 (2.147) | 81.460 (1.209) | 388.054 (8.315) | 2.31 | 11.00 |
| critical-section-contention | ns-per-op | 32.384 (2.191) | 77.371 (1.295) | 88.459 (2.550) | 2.39 | 2.73 |
| directory-list | lifetime-ms | 664.275 (3.839) | 888.467 (7.002) | 1212.311 (6.541) | 1.34 | 1.83 |
| directory-list | ns-per-op | 2490806.250 (19849.125) | 2947497.750 (17919.875) | 2956033.000 (17908.750) | 1.18 | 1.19 |
| event-ping-pong | lifetime-ms | 20.000 (0.469) | 42.896 (7.211) | 339.767 (8.061) | 2.14 | 16.99 |
| event-ping-pong | ns-per-op | 854.237 (22.285) | 1951.585 (357.174) | 2057.645 (359.005) | 2.28 | 2.41 |
| file-open-read-close | lifetime-ms | 78.638 (0.427) | 366.428 (2.555) | 772.508 (5.624) | 4.66 | 9.82 |
| file-open-read-close | ns-per-op | 3785.868 (25.534) | 18123.312 (129.441) | 23580.248 (209.362) | 4.79 | 6.23 |
| file-read-write | lifetime-ms | 77.165 (0.675) | 79.509 (0.857) | 376.010 (5.581) | 1.03 | 4.87 |
| file-read-write | ns-per-op | 741.786 (6.872) | 754.625 (7.277) | 762.431 (5.768) | 1.02 | 1.03 |
| heap-alloc-free | lifetime-ms | 7.192 (0.150) | 12.354 (0.178) | 308.110 (4.651) | 1.72 | 42.84 |
| heap-alloc-free | ns-per-op | 21.785 (0.051) | 42.781 (0.268) | 40.633 (0.366) | 1.96 | 1.87 |
| iocp-read | lifetime-ms | 63.137 (8.692) | 112.135 (6.592) | 407.416 (8.951) | 1.78 | 6.45 |
| iocp-read | ns-per-op | 3013.845 (442.015) | 5410.350 (329.085) | 5347.515 (371.279) | 1.80 | 1.77 |
| load-library-loaded | lifetime-ms | 42.689 (0.444) | 183.066 (2.199) | 635.761 (3.117) | 4.29 | 14.89 |
| load-library-loaded | ns-per-op | 794.576 (10.979) | 3579.106 (45.374) | 6678.615 (62.002) | 4.50 | 8.41 |
| nt-query | lifetime-ms | 14.574 (0.118) | 258.617 (17.057) | 545.164 (23.647) | 17.74 | 37.41 |
| nt-query | ns-per-op | 129.910 (0.612) | 2547.176 (167.760) | 2422.596 (247.287) | 19.61 | 18.65 |
| pipe-ping-pong | lifetime-ms | 102.543 (5.299) | 424.968 (12.264) | 719.921 (12.344) | 4.14 | 7.02 |
| pipe-ping-pong | ns-per-op | 4971.300 (264.631) | 21045.638 (602.959) | 20997.688 (596.653) | 4.23 | 4.22 |
| pipe-stream | lifetime-ms | 8.171 (0.189) | 22.429 (0.682) | 320.167 (4.596) | 2.75 | 39.19 |
| pipe-stream | ns-per-op | 1261.841 (32.910) | 4563.416 (145.282) | 4684.460 (314.117) | 3.62 | 3.71 |
| printf | lifetime-ms | 13.052 (0.334) | 23.263 (0.242) | 320.308 (4.523) | 1.78 | 24.54 |
| printf | ns-per-op | 75.905 (0.913) | 177.038 (1.176) | 186.016 (1.413) | 2.33 | 2.45 |
| qpc | lifetime-ms | 16.707 (0.095) | 60.227 (0.258) | 364.333 (5.326) | 3.60 | 21.81 |
| qpc | ns-per-op | 13.873 (0.057) | 56.449 (0.266) | 65.223 (0.187) | 4.07 | 4.70 |
| registry-enum | lifetime-ms | 55.473 (1.598) | 145.993 (10.097) | 437.755 (5.063) | 2.63 | 7.89 |
| registry-enum | ns-per-op | 975.139 (18.850) | 2793.738 (199.157) | 2657.089 (157.312) | 2.86 | 2.72 |
| registry-hkcr | lifetime-ms | 57.536 (1.013) | 168.790 (8.404) | 462.604 (9.810) | 2.93 | 8.04 |
| registry-hkcr | ns-per-op | 2568.052 (38.124) | 8216.708 (417.716) | 8106.637 (557.105) | 3.20 | 3.16 |
| registry-query | lifetime-ms | 31.422 (1.165) | 173.888 (11.957) | 463.051 (16.972) | 5.53 | 14.74 |
| registry-query | ns-per-op | 1261.060 (19.130) | 8476.025 (603.650) | 8058.673 (692.959) | 6.72 | 6.39 |
| registry-set | lifetime-ms | 40.211 (2.280) | 57.788 (5.638) | 353.251 (4.509) | 1.44 | 8.78 |
| registry-set | ns-per-op | 1758.430 (86.174) | 2673.495 (276.511) | 2537.460 (267.450) | 1.52 | 1.44 |
| seh-throw-catch | lifetime-ms | 33.724 (0.309) | 65.989 (0.863) | 362.134 (5.001) | 1.96 | 10.74 |
| seh-throw-catch | ns-per-op | 1542.932 (14.342) | 3105.338 (35.257) | 3105.290 (41.343) | 2.01 | 2.01 |
| sleep-1ms | lifetime-ms | 528.180 (0.181) | 529.202 (0.612) | 825.846 (4.626) | 1.00 | 1.56 |
| sleep-1ms | ns-per-op | 1050329.400 (412.100) | 1050487.400 (777.700) | 1050380.600 (523.800) | 1.00 | 1.00 |
| srw-contention | lifetime-ms | 34.105 (0.853) | 104.396 (1.196) | 402.217 (5.020) | 3.06 | 11.79 |
| srw-contention | ns-per-op | 31.186 (0.863) | 100.579 (1.172) | 101.688 (1.478) | 3.23 | 3.26 |
| startup-entry | entry-ms | 2.451 (0.147) | 3.612 (0.182) | 289.915 (4.763) | 1.47 | 118.28 |
| startup-entry | lifetime-ms | 2.743 (0.135) | 3.704 (0.173) | 300.404 (5.239) | 1.35 | 109.53 |
| threadpool-work | lifetime-ms | 47.256 (1.526) | 71.754 (25.749) | 352.895 (18.126) | 1.52 | 7.47 |
| threadpool-work | ns-per-op | 888.934 (27.893) | 1354.951 (516.087) | 1047.791 (310.436) | 1.52 | 1.18 |
| virtual-alloc-free | lifetime-ms | 142.672 (1.431) | 150.372 (1.899) | 428.802 (4.761) | 1.05 | 3.01 |
| virtual-alloc-free | ns-per-op | 2795.086 (25.692) | 2929.254 (40.142) | 2546.585 (25.338) | 1.05 | 0.91 |
| wait-multiple | lifetime-ms | 98.871 (0.643) | 103.260 (0.544) | 401.213 (4.068) | 1.04 | 4.06 |
| wait-multiple | ns-per-op | 479.689 (2.825) | 496.531 (1.971) | 504.099 (2.225) | 1.04 | 1.05 |
