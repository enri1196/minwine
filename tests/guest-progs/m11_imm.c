// level: crt
// link: imm32 user32
//
// D1354, self-checking: input contexts (imm32) without an input method, on a
// message-only window. m11_wow64_imm.c is this program in a 32-bit process,
// linked /LARGEADDRESSAWARE, whose structures are above 2 GB.
//
//   high.*     every function that takes a structure reads and writes it where
//              it is, above 2 GB in the 32-bit program
//   font.*     the A and the W form are one font, through the code page
//   lock.*     ImmLockIMC's INPUTCONTEXT, in the program's own layout, follows
//              the changes made while it is locked (D417)
//   message.*  the messages that a change sends, wParam and lParam in the
//              program's width (D410, D417)
//   dead.*     what a NULL or destroyed context answers (D417)
//   threads.*  several threads that lock and change one context
//
// Each check prints "check <id> pass|fail"; the program exits 1 if any failed.
//
// Native run r2 (52106714478, D1419) had the context made before the thread had
// a window: every function that needs the context's data failed, in both widths.
// The native runs behind D410 and D417 made theirs after a window had the focus,
// and so does this program now. The ids that end in ".minwine" are what Windows
// answered otherwise for a reason that is not known: a context locked by other
// threads than its own, and the last error of a getter for a destroyed one.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <imm.h>
#include <stdio.h>
#include <string.h>

DWORD WINAPI ImmGetIMCLockCount(HIMC);

/// INPUTCONTEXT, as immdev.h, which the toolchain lacks, declares it.
typedef struct {
    HWND hWnd;
    BOOL fOpen;
    POINT ptStatusWndPos, ptSoftKbdPos;
    DWORD fdwConversion, fdwSentence;
    LOGFONTW lfFont;
    COMPOSITIONFORM cfCompForm;
    CANDIDATEFORM cfCandForm[4];
    HANDLE hCompStr, hCandInfo, hGuideLine, hPrivate;
    DWORD dwNumMsgBuf;
    HANDLE hMsgBuf;
    DWORD fdwInit, dwReserve[3];
} CONTEXT_BLOCK;

CONTEXT_BLOCK *WINAPI ImmLockIMC(HIMC);
BOOL WINAPI ImmUnlockIMC(HIMC);

static int failures;

static void check(int ok, const char *id) {
    printf("check %s %s\n", id, ok ? "pass" : "fail");
    fflush(stdout);
    if (!ok) failures++;
}

/// The program's structures, above 2 GB in a 32-bit program.
typedef struct {
    LOGFONTW w, w2;
    LOGFONTA a, a2;
    COMPOSITIONFORM comp, comp2;
    CANDIDATEFORM cand, cand2;
    POINT pos, pos2;
    DWORD conversion, sentence, count;
    char text[16];
} DATA;
static DATA *d;

static struct {
    UINT msg;
    WPARAM wp;
    LPARAM lp;
} got[32];
static int n;

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp) {
    if ((msg == WM_IME_NOTIFY || msg == WM_IME_SETCONTEXT) && n < 32) {
        got[n].msg = msg, got[n].wp = wp, got[n].lp = lp, n++;
        return 0;
    }
    return DefWindowProcW(w, msg, wp, lp);
}

static int sent(int i, UINT msg, WPARAM wp, LPARAM lp) {
    return i < n && got[i].msg == msg && got[i].wp == wp && got[i].lp == lp;
}

static DWORD WINAPI hammer(void *arg) {
    HIMC c = arg;
    DWORD bad = 0;
    for (int i = 0; i < 2000; i++) {
        CONTEXT_BLOCK *ic = ImmLockIMC(c);
        if (!ic) {
            bad++;
            continue;
        }
        ImmSetConversionStatus(c, 9, 8);
        if (ic->fdwConversion != 9 || ic->fdwSentence != 8 || ic->lfFont.lfHeight != 16) bad++;
        if (!ImmUnlockIMC(c)) bad++;
    }
    return bad;
}

int main(void) {
    for (SIZE_T at = 0x90000000u; !d && at < 0xF0000000u; at += 0x1000000)
        d = VirtualAlloc((void *)at, sizeof *d, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    check(d != NULL, "high.memory");
    if (!d) return 1;
    WNDCLASSW wc = {.lpfnWndProc = proc, .lpszClassName = L"m11-imm"};
    RegisterClassW(&wc);
    HWND w = CreateWindowExW(0, L"m11-imm", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
    SetFocus(w);
    printf("observe focus %d\n", w && GetFocus() == w);
    HIMC c = ImmCreateContext();

    d->w.lfHeight = -21, d->w.lfWeight = 700;
    lstrcpyW(d->w.lfFaceName, L"Caf\u00e9");
    check(ImmSetCompositionFontW(c, &d->w), "high.set-font-w");
    check(ImmGetCompositionFontW(c, &d->w2) && !memcmp(&d->w, &d->w2, sizeof d->w), "high.get-font-w");
    check(ImmGetCompositionFontA(c, &d->a) && d->a.lfHeight == -21 && !strcmp(d->a.lfFaceName, "Caf\xe9"),
          "font.w-as-a");
    d->a.lfHeight = 33;
    lstrcpyA(d->a.lfFaceName, "\xc9t\xe9");
    check(ImmSetCompositionFontA(c, &d->a), "high.set-font-a");
    check(ImmGetCompositionFontA(c, &d->a2) && !memcmp(&d->a, &d->a2, sizeof d->a), "high.get-font-a");
    check(ImmGetCompositionFontW(c, &d->w2) && d->w2.lfHeight == 33 && !lstrcmpW(d->w2.lfFaceName, L"\u00c9t\u00e9"),
          "font.a-as-w");

    d->comp = (COMPOSITIONFORM){CFS_RECT, {3, -4}, {1, 2, 30, 40}};
    check(!ImmGetCompositionWindow(c, &d->comp2), "high.composition-never-set");
    check(ImmSetCompositionWindow(c, &d->comp) && ImmGetCompositionWindow(c, &d->comp2) &&
              !memcmp(&d->comp, &d->comp2, sizeof d->comp),
          "high.composition-window");
    d->cand = (CANDIDATEFORM){2, CFS_CANDIDATEPOS, {5, 6}, {0}};
    check(ImmSetCandidateWindow(c, &d->cand) && ImmGetCandidateWindow(c, 2, &d->cand2) &&
              !memcmp(&d->cand, &d->cand2, sizeof d->cand),
          "high.candidate-window");
    d->pos = (POINT){-7, 8};
    check(ImmSetStatusWindowPos(c, &d->pos) && ImmGetStatusWindowPos(c, &d->pos2) && d->pos2.x == -7 && d->pos2.y == 8,
          "high.status-window");
    check(ImmSetConversionStatus(c, 0x19, 4) && ImmGetConversionStatus(c, &d->conversion, &d->sentence) &&
              d->conversion == 0x19 && d->sentence == 4,
          "high.conversion");
    d->count = 5;
    check(ImmGetCandidateListCountW(c, &d->count) == 0 && d->count == 0, "high.candidate-count");
    check(ImmGetCompositionStringA(c, GCS_COMPSTR, d->text, sizeof d->text) == 0 &&
              ImmGetCompositionStringW(c, GCS_COMPSTR, d->text, sizeof d->text) == 0,
          "high.no-composition");

    CONTEXT_BLOCK *ic = ImmLockIMC(c);
    check(ic && ic->fdwConversion == 0x19 && ic->cfCompForm.ptCurrentPos.y == -4 && ic->cfCandForm[2].dwIndex == 2 &&
              ic->cfCandForm[1].dwIndex == (DWORD)-1 && ic->ptStatusWndPos.x == -7,
          "lock.layout");
    check(ic && *(DWORD *)ic->hCompStr == 64 && *(DWORD *)ic->hPrivate == 64, "lock.sub-blocks");
    check(ImmLockIMC(c) == ic && ImmGetIMCLockCount(c) == 2, "lock.shared");
    ImmSetOpenStatus(c, TRUE);
    check(ic && ic->fOpen == 1 && ImmGetOpenStatus(c) == 1, "lock.follows-a-change");
    check(ImmUnlockIMC(c) && ImmUnlockIMC(c) && ImmGetIMCLockCount(c) == 0 && !ImmUnlockIMC(c), "lock.last-unlock");

    HIMC first = ImmGetContext(w);
    check(first && first != c, "message.default-context");
    n = 0;
    check(ImmAssociateContext(w, c) == first && ImmGetContext(w) == c, "message.associate");
    if (GetFocus() == w) {
        check(n == 2 && sent(0, WM_IME_SETCONTEXT, 0, (LPARAM)(LONG_PTR)(DWORD_PTR)0xC000000Fu) &&
                  sent(1, WM_IME_SETCONTEXT, 1, (LPARAM)(LONG_PTR)(DWORD_PTR)0xC000000Fu),
              "message.setcontext");
        n = 0;
        ImmSetCandidateWindow(c, &d->cand);
        check(n == 1 && sent(0, WM_IME_NOTIFY, 9, 1 << 2), "message.candidate");
        n = 0;
        ImmSetConversionStatus(c, 0, 0);
        check(n == 2 && sent(0, WM_IME_NOTIFY, 6, 0) && sent(1, WM_IME_NOTIFY, 7, 0), "message.conversion");
    }
    check(ImmAssociateContextEx(w, NULL, IACE_DEFAULT) && ImmGetContext(w) == first, "message.associate-default");
    check(!ImmDestroyContext(first), "message.default-stays");
    DestroyWindow(w);

    HIMC shared = ImmCreateContext();
    HANDLE t[4];
    DWORD bad = 0;
    for (int i = 0; i < 4; i++) t[i] = CreateThread(NULL, 0, hammer, shared, 0, NULL);
    for (int i = 0; i < 4; i++) {
        DWORD r = 1;
        if (WaitForSingleObject(t[i], 60000) == WAIT_OBJECT_0) GetExitCodeThread(t[i], &r);
        bad += r;
    }
    check(bad == 0 && ImmGetIMCLockCount(shared) == 0, "threads.lock-and-change.minwine");
    check(HeapValidate(GetProcessHeap(), 0, NULL), "threads.heap");

    ImmLockIMC(c);
    check(ImmDestroyContext(c), "dead.destroy-locked");
    SetLastError(12345);
    check(!ImmDestroyContext(c) && GetLastError() == ERROR_INVALID_HANDLE, "dead.destroy-again");
    SetLastError(12345);
    check(!ImmGetCompositionFontW(c, &d->w) && GetLastError() == 12345, "dead.getter.minwine");
    SetLastError(12345);
    check(!ImmSetCompositionFontW(c, &d->w) && GetLastError() == ERROR_INVALID_HANDLE, "dead.setter");
    check(!ImmLockIMC(c) && !ImmLockIMC(NULL) && !ImmGetIMCLockCount(NULL), "dead.lock");
    printf("failures %d\n", failures);
    return failures != 0;
}
