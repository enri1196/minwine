# D237. Enable SDL's GLES presentation dependency for its Wayland surface API

- **Status:** superseded
- **Recorded:** 2026-11-08
- **Milestone:** —
- **Amended by:** D1028
- **Superseded by:** D1030

Recorded 2026-11-08 before changing the build. The first actual Task 04 run
(`target/m9/task-04/window-initial.log`, exit 0 for semantic assertions only)
created an xdg role and received configure, but SDL_GetWindowSurface failed
with "Window framebuffer support not available" and no buffer attached. The
Task 02 build disabled every renderer usable by SDL's Wayland surface path.
The pinned SDL_video.c implements that API through an internal texture renderer
when the video driver has no direct framebuffer. Enable SDL_OPENGLES=ON
(desktop OpenGL/Vulkan/X11 stay OFF), and select its `opengles2` framebuffer
renderer. minwine continues calling only SDL_GetWindowSurface/Fill/Update;
SDL owns EGL, buffers, surface roles and Wayland dispatch. This is SDL's native
Wayland presentation path, with no new display backend, raw protocol code,
guest GL API or M10 graphics claim. CI needs EGL/GLES development headers;
runtime needs the working host EGL/GLES driver. The first successful show must
present or fail visibly; construction/guest assertion success never proves mapping.

Source: pinned SDL 3.4.20 `src/video/SDL_video.c`,
https://raw.githubusercontent.com/libsdl-org/SDL/release-3.4.20/src/video/SDL_video.c
(SDL_CreateWindowFramebuffer/SDL_CreateWindowTexture). D236's assumption that
the original pinned configuration could present a software surface was disproved.
