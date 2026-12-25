// arch: x86
// level: crt
// link: user32 gdi32 d3d11 dxgi
// cflags: -fms-extensions
//
// M11 WoW64: what SwapBuffers does to opengl32.dll's swap interval, an
// exception through it included, `m10_gl_swap_bracket` built for
// x86 over Mesa's i686 DLLs (D1149, D1173).
#include "m10_gl_swap_bracket.c"
