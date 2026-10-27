# Benchmark report

Revision 65028791038a, host cachyos-pc, 5 warmups and 30 samples per engine and workload. Engines: wine pinned to wine-11.20, proton pinned to GE-Proton11-7 (D101; see metadata.txt). ns-per-op comes from the guest's own QPC-timed batch, including validation and loop overhead; entry-ms is launch to the CRT-less entry point's first output, lifetime-ms launch to exit, both host-measured. Wine and Proton run with a warm persistent wineserver; Proton through `proton runinprefix`.

| workload | metric | minwine median (IQR) | wine median (IQR) | proton median (IQR) | wine/minwine | proton/minwine |
|---|---|---:|---:|---:|---:|---:|
| critical-section | lifetime-ms | 19.674 (0.144) | 61.050 (1.529) | 314.660 (4.924) | 3.10 | 15.99 |
| critical-section | ns-per-op | 8.563 (0.008) | 8.228 (0.032) | 8.579 (0.019) | 0.96 | 1.00 |
| critical-section-contention | lifetime-ms | 154.481 (24.675) | 121.581 (2.587) | 382.577 (3.269) | 0.79 | 2.48 |
| critical-section-contention | ns-per-op | 151.900 (24.458) | 76.263 (3.790) | 87.478 (2.373) | 0.50 | 0.58 |
| event-ping-pong | lifetime-ms | 58.781 (6.366) | 93.109 (6.104) | 344.789 (7.718) | 1.58 | 5.87 |
| event-ping-pong | ns-per-op | 2799.100 (316.820) | 2381.460 (391.034) | 2477.863 (440.760) | 0.85 | 0.89 |
| file-open-read-close | lifetime-ms | 83.841 (0.792) | 433.183 (10.732) | 796.385 (12.857) | 5.17 | 9.50 |
| file-open-read-close | ns-per-op | 4062.807 (34.327) | 19409.425 (557.354) | 24995.195 (569.899) | 4.78 | 6.15 |
| heap-alloc-free | lifetime-ms | 10.548 (0.116) | 51.446 (1.333) | 303.602 (6.360) | 4.88 | 28.78 |
| heap-alloc-free | ns-per-op | 40.028 (0.063) | 33.538 (0.120) | 39.947 (0.099) | 0.84 | 1.00 |
| nt-query | lifetime-ms | 16.421 (0.194) | 307.946 (10.375) | 561.011 (7.737) | 18.75 | 34.16 |
| nt-query | ns-per-op | 148.524 (1.354) | 2629.385 (96.813) | 2624.590 (93.493) | 17.70 | 17.67 |
| qpc | lifetime-ms | 86.654 (0.449) | 101.594 (1.430) | 361.660 (4.242) | 1.17 | 4.17 |
| qpc | ns-per-op | 84.044 (0.544) | 56.339 (0.123) | 65.138 (0.070) | 0.67 | 0.78 |
| seh-throw-catch | lifetime-ms | 39.946 (1.855) | 59.040 (1.294) | 361.329 (4.783) | 1.48 | 9.05 |
| seh-throw-catch | ns-per-op | 1868.935 (92.600) | 693.775 (5.903) | 3218.880 (33.344) | 0.37 | 1.72 |
| srw-contention | lifetime-ms | 37.085 (1.467) | 144.576 (1.660) | 398.027 (5.746) | 3.90 | 10.73 |
| srw-contention | ns-per-op | 34.541 (1.412) | 99.537 (1.221) | 101.849 (1.187) | 2.88 | 2.95 |
| startup-entry | entry-ms | 2.295 (0.119) | 44.112 (1.937) | 286.313 (4.913) | 19.22 | 124.77 |
| startup-entry | lifetime-ms | 2.460 (0.120) | 44.453 (1.979) | 296.306 (4.441) | 18.07 | 120.44 |
