# C31

Run 52309937701 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), from commit
41999b12ea471fba3820b3308a3a56a37e44dbda of `typed/c-crt`. It failed while building: `msvcrt_exitflush` links an import
library that the job does not make. Nothing ran on Windows. Run C32 asks the same without that program.
