# Benchmark report

Revision ef88d162e708, host cachyos-pc, 5 warmups and 30 samples per engine and workload. Engines: wine znver4 build (wine 11.22-1.1 from cachyos-extra-znver4, x86_64_v4; not pinned) (D101, D102; see metadata.txt). ns-per-op comes from the guest's own QPC-timed batch, including validation and loop overhead; entry-ms is launch to the CRT-less entry point's first output, lifetime-ms launch to exit, both host-measured. Wine and Proton run with a warm persistent wineserver; Proton through `proton runinprefix`.

| workload | metric | minwine median (IQR) | wine median (IQR) | wine/minwine |
|---|---|---:|---:|---:|
| critical-section | lifetime-ms | 19.027 (0.173) | 19.923 (0.118) | 1.05 |
| critical-section | ns-per-op | 8.166 (0.023) | 8.224 (0.011) | 1.01 |
| critical-section-contention | lifetime-ms | 34.828 (3.591) | 78.434 (1.885) | 2.25 |
| critical-section-contention | ns-per-op | 32.010 (3.656) | 74.747 (1.811) | 2.34 |
| directory-list | lifetime-ms | 569.426 (2.900) | 894.790 (5.668) | 1.57 |
| directory-list | ns-per-op | 2003174.250 (14054.375) | 2966354.000 (30660.125) | 1.48 |
| event-ping-pong | lifetime-ms | 5.271 (0.112) | 44.167 (5.599) | 8.38 |
| event-ping-pong | ns-per-op | 128.400 (7.412) | 2031.423 (273.643) | 15.82 |
| file-open-read-close | lifetime-ms | 59.410 (0.294) | 368.650 (1.385) | 6.21 |
| file-open-read-close | ns-per-op | 2823.285 (10.646) | 18249.698 (57.142) | 6.46 |
| file-read-write | lifetime-ms | 78.437 (0.451) | 97.296 (1.479) | 1.24 |
| file-read-write | ns-per-op | 755.394 (4.276) | 935.812 (13.562) | 1.24 |
| heap-alloc-free | lifetime-ms | 5.537 (0.128) | 10.646 (0.162) | 1.92 |
| heap-alloc-free | ns-per-op | 13.769 (0.051) | 34.957 (0.140) | 2.54 |
| heap-contention | lifetime-ms | 39.512 (0.629) | 107.301 (6.415) | 2.72 |
| heap-contention | ns-per-op | 45.394 (0.754) | 129.562 (7.922) | 2.85 |
| iocp-read | lifetime-ms | 18.454 (0.275) | 121.403 (4.884) | 6.58 |
| iocp-read | ns-per-op | 773.520 (4.604) | 5886.233 (249.316) | 7.61 |
| load-library-loaded | lifetime-ms | 45.285 (0.719) | 186.704 (4.263) | 4.12 |
| load-library-loaded | ns-per-op | 834.677 (8.356) | 3650.460 (91.819) | 4.37 |
| nt-query | lifetime-ms | 15.213 (0.251) | 278.852 (15.538) | 18.33 |
| nt-query | ns-per-op | 136.748 (1.579) | 2755.024 (154.553) | 20.15 |
| pipe-ping-pong | lifetime-ms | 94.450 (3.067) | 417.559 (9.682) | 4.42 |
| pipe-ping-pong | ns-per-op | 4565.863 (155.398) | 20682.512 (492.244) | 4.53 |
| pipe-stream | lifetime-ms | 8.116 (0.230) | 22.535 (1.198) | 2.78 |
| pipe-stream | ns-per-op | 1250.232 (32.104) | 4611.206 (290.125) | 3.69 |
| printf | lifetime-ms | 12.944 (0.365) | 22.943 (0.301) | 1.77 |
| printf | ns-per-op | 75.450 (0.527) | 176.753 (1.709) | 2.34 |
| qpc | lifetime-ms | 16.720 (0.066) | 60.331 (0.249) | 3.61 |
| qpc | ns-per-op | 13.970 (0.110) | 56.810 (0.125) | 4.07 |
| registry-enum | lifetime-ms | 54.360 (0.988) | 147.135 (6.590) | 2.71 |
| registry-enum | ns-per-op | 956.046 (21.621) | 2821.914 (132.260) | 2.95 |
| registry-hkcr | lifetime-ms | 55.740 (0.734) | 179.768 (6.826) | 3.23 |
| registry-hkcr | ns-per-op | 2484.390 (23.090) | 8773.013 (351.560) | 3.53 |
| registry-query | lifetime-ms | 31.498 (0.638) | 186.196 (10.659) | 5.91 |
| registry-query | ns-per-op | 1261.352 (16.507) | 9090.400 (524.700) | 7.21 |
| registry-set | lifetime-ms | 39.388 (2.230) | 60.132 (2.601) | 1.53 |
| registry-set | ns-per-op | 1712.348 (96.606) | 2800.700 (124.624) | 1.64 |
| seh-throw-catch | lifetime-ms | 33.794 (0.290) | 65.247 (1.801) | 1.93 |
| seh-throw-catch | ns-per-op | 1547.938 (13.255) | 3081.625 (94.051) | 1.99 |
| sleep-1ms | lifetime-ms | 528.018 (0.367) | 528.669 (0.317) | 1.00 |
| sleep-1ms | ns-per-op | 1050210.400 (431.150) | 1050138.600 (363.900) | 1.00 |
| srw-contention | lifetime-ms | 30.877 (1.131) | 102.526 (1.709) | 3.32 |
| srw-contention | ns-per-op | 28.184 (1.110) | 98.926 (1.809) | 3.51 |
| startup-entry | entry-ms | 2.415 (0.096) | 3.345 (0.142) | 1.39 |
| startup-entry | lifetime-ms | 2.710 (0.105) | 3.450 (0.141) | 1.27 |
| threadpool-work | lifetime-ms | 28.356 (0.899) | 66.009 (23.321) | 2.33 |
| threadpool-work | ns-per-op | 501.174 (15.750) | 1247.326 (465.509) | 2.49 |
| virtual-alloc-free | lifetime-ms | 131.295 (1.639) | 150.097 (2.162) | 1.14 |
| virtual-alloc-free | ns-per-op | 2566.271 (30.182) | 2929.416 (44.447) | 1.14 |
| wait-multiple | lifetime-ms | 9.391 (0.197) | 101.907 (0.486) | 10.85 |
| wait-multiple | ns-per-op | 32.659 (0.098) | 491.712 (2.014) | 15.06 |
