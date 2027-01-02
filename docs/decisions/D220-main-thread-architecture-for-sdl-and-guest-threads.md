# D220. Main-thread architecture for SDL and guest threads

- **Status:** active
- **Recorded:** 2026-11-07
- **Milestone:** —
- **Amended by:** D1647, D1655
- **Superseded by:** —

Recorded 2026-11-07 from the user's M9 plan (§4).

- The original host main thread owns SDL video initialization and event pumping.
- The initial guest Windows thread runs on a registered runtime host worker. Its
  TEB/GS, loader, exit and status behaviour stays as before (Task 03).
- Guest requests reach SDL through `SDL_RunOnMainThread` or a reviewed command
  queue. The main thread never blocks on a guest that is itself waiting for SDL.
- A console-only run needs neither a Wayland connection nor an audio device, and
  SDL is initialized on demand when a program first creates a window or audio
  object.

Rules out: running guest code on an SDL callback's native stack, and calling
guest pointers through a host SysV function-pointer cast.
