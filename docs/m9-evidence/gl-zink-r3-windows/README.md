# m10_gl_zink native run r3 (D491's first check)

Run 46142153462 of `.github/workflows/m9-inherit-windows.yml` (attempt 1,
windows-2025, built from 8c2a70b), with `mesa` set. Every check passed,
exit code 0; the renderer was `zink Vulkan 1.4(llvmpipe (LLVM 22.1.6, 256
bits) (MESA_LLVMPIPE))` at OpenGL 4.6 (Compatibility and Core profiles).

`SHA256SUMS` is the run's own listing, copied from its job log. The run's
evidence tar could not be brought here byte for byte: the artifact's
storage host is not reachable from this environment and the job log's
base64 copy did not survive transcription. So this folder holds the files
that could be rebuilt from the job log and match the run's hashes exactly:
`m10_gl_zink-stdout.txt`, `m10_gl_zink-stderr.txt` (empty),
`m10_gl_zink-exit.txt`, `runtime-vulkan-loader.txt`, `run.ps1` and
`winver.txt`. Not here: `build-SHA256SUMS`, `environment.txt`,
`hashes-run.txt`, `imports-m10_gl_zink.txt`, `observation.txt` and
`source-revision.txt`; they are in the run's artifact
`m9-inherit-windows-46142153462` (id 15261764760) while GitHub keeps it.
