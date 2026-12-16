# D932. M11 installer slice 4b: EXE custom actions run as child processes through CreateProcessW

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D933
- **Superseded by:** —

Installer slice 4b (D930) runs EXE custom actions of types 2 (an EXE in the Binary table), 18 (an EXE the install put in place), 34 (a command line run in a directory) and 50 (an EXE whose path is a property's value) as child processes of the installing process, started with `CreateProcessW` (D278). The install engine (`crates/msi-install`) builds the command line and decides what the exit code means. The machine (`Machine`, D927) starts, waits for and releases processes, with defaults that fail as `run_dll`'s does. The user asked to go on with 4b on 2026-12-16.

**Command lines.**
- Type 2 writes the Binary row's bytes to `MSI<n>.tmp` in `TempFolder`, as type 1 does (D930), and runs `"<that file>" <Target>`.
- Type 18 runs `"<[#Source]>" <Target>`: the installed file's path.
- Type 50 runs `"<[Source]>" <Target>`: the value of the property named by Source.
- Type 34 runs the formatted Target as the whole command line, in the directory that the Directory key in Source resolves to.

Target is formatted text in every type. Types 2, 18 and 50 run in the installing process's current directory, because Learn names no other directory for them.

**Exit codes and options.**
- An exit code of 0 is success. Any other exit code fails the install with 1603, as Learn's "Custom Action Return Values" gives for executables. The DLL codes 259 and 1602 (D930) mean nothing special for an EXE.
- The Continue option (0x40) ignores the exit code.
- The asynchronous option (0x80) starts the process and goes on. The engine waits for it, and checks its exit code unless Continue is set, when the sequence that started it ends, whether that sequence succeeded or failed.
- The two options together (0xC0) start the process and never wait for it. The process handle is closed at once. A type 2 file then stays in `TempFolder`, because the program may still be running from it.
- The asynchronous option on a DLL action (types 1 and 17) still fails the install visibly. On Windows it runs the DLL on another thread, and no target needs that yet.
- The in-script options (0x400 and up) still fail until 4c.

**WoW64.** A 32-bit EXE fails visibly today, because `CreateProcessW` refuses 32-bit images (D278). Once WoW64 starts them (D875, D876), it needs no change here: the engine never looks at the image's machine type. This keeps D931's rule that WoW64 plugs in behind the machine.

**Exit of 4b.**
- Conformance case `m11_msi_custom_action` (D931) gains EXE actions in `ca.msi`. They run our own 64-bit test EXE, built from `tests/guest-progs/m11_msi_ca_exe.c` and committed as `tests/fixtures/msi/caexe64.exe`, through types 2, 34 and 50:
  - a success;
  - a failing exit code;
  - a failing exit code ignored by Continue;
  - an asynchronous action waited for at the sequence's end;
  - an asynchronous action not waited for;
  - type 34's working directory.
- Type 18 is covered by msi-install's unit tests only, because `ca.msi` installs no files.
- The checker runs on native Windows once (`m11-three-games-windows.yml`, with the user's yes for the run), and its checks are filed as evidence before 4b closes. A check that fails there means the rule above is wrong: a new decision replaces it, and this one stays as decided.

This rules out a shell (`cmd /c`) between the installer and the program, and polling for exit codes. It also rules out running EXE actions inside the installing process.
