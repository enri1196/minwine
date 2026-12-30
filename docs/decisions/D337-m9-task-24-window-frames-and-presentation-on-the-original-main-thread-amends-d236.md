# D337. M9 Task 24: window frames and presentation on the original main thread (amends D236)

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** D340, D426, D443, D1031, D1646
- **Superseded by:** —

**Decision.** Each window has a *frame*: owned host memory of the client's
size, 32 bpp `0x00RRGGBB`, top-down (`platform::video::Frame`, shared by
the runtime and the platform owner). GDI drawing through a window DC
writes the frame and records the changed rectangle; the runtime then asks
the platform owner to present (a request set, coalesced, nobody waits).
The owner, on the original main thread (D231), copies the dirty rectangle
into SDL's window surface and updates that part of the window
(`SDL_BlitSurface` from a surface over the frame, `SDL_UpdateWindowSurfaceRects`).
The window surface is SDL's framebuffer, which under Wayland SDL makes with
its `opengles2` texture renderer (D237): that is the actual backend. A
surface larger than the window's size (a scaled output) gets the frame
scaled by nearest pixels; a hidden window presents nothing.

Presentation happens right after SDL's show (SDL owns the xdg-surface
configure handshake and creates the window surface for it), when drawing
changed the frame, and again on SDL's expose and
pixel-size events (the platform keeps the frame, so the compositor always
gets real pixels, never a placeholder). D236's clear-on-show and
clear-on-expose are gone: a new window's frame is black until its
WM_ERASEBKGND or WM_PAINT draws. A resize keeps the frame's top-left pixels
(D336).

**Guest memory.** DIB section bits and packed DIBs are guest memory, read
and written only by guarded copies (`gdi::format::GuestBits`, D92): a bad
bitmap pointer is a guest error (the bits of SetDIBitsToDevice and
StretchDIBits that cannot be read draw nothing and still answer their
count, as on Windows, run r3), never a host or SDL fault. The frame is the
only memory SDL reads, under the frame's lock.

**One render owner (for M10).** A window's frame has one writer kind, GDI.
M10's swapchains will take a window's surface instead of sharing its frame:
when a WSI swapchain owns a window, GDI presentation of that window stops;
GDI and WSI never write one surface at the same time.

**Rules out:** presenting from a guest thread, SDL calls outside `sys`, a
second display connection, guest Vulkan or GL for 2D.
