// Shared by m10_gl_fake.c and m10_gl_swap_bracket.c (D1089).
#include <windows.h>

struct fake_state {
    /// The swap interval, and what it was when the last swap started.
    int interval;
    int seen;
    /// Calls of wglSwapBuffers and of wglGetProcAddress.
    int swaps;
    int lookups;
    /// The rest of a swap, the test's; NULL: nothing, successfully.
    BOOL (*swap)(HDC dc);
};
