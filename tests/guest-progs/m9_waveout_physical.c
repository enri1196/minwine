// level: kernel32-only
// link: winmm
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 33 (D503 item 3, D529 item 3): the physical session's waveOut
// tones, for the supervised run of D477 item 3 and for the audio-loopback
// profile. Self-checking with documented calls only (oracle = no: Wine's
// winmm is not Windows'). Both streams open WAVE_MAPPER, so they play to
// the render default: the output the user selected in the physical
// session, `minwine test sink` in the owned instance. No device name is
// used.
//
// - tone A: left 440 Hz at 0.5, right silent, 600 ms, 44100 Hz 16-bit
//   stereo;
// - tone B: right 770 Hz written at 0.5 with waveOutSetVolume 0x80008000
//   on its handle (D513 item 7: the stream's volume), so it plays at 0.25,
//   left silent, 600 ms, 48000 Hz 16-bit stereo.
// xtask records the tones: the sink's monitor in audio-loopback (D476),
// the analog input through the cable in physical-audio (D529 item 5).
// Each stream closes right after its last WHDR_DONE, with no wait: what
// the engine has read still plays (D531), so the recorded tones must be
// whole.
//
// Families: tone-a, tone-b. Each prints "<family>: ok" or "FAIL <family>
// <what>" for its first failed check (names only, no values), then
// "m9 waveout physical: pass|fail"; the exit code is the failures.

#include "k32.h"
#include <mmsystem.h>

static void fill(void *p, unsigned n, unsigned char v) {
    volatile unsigned char *b = (volatile unsigned char *)p;
    for (unsigned i = 0; i < n; i++)
        b[i] = v;
}

typedef struct {
    const char *name;
    int failures;
    const char *first;
} Family;

static Family tone_a_ = {"tone-a"}, tone_b_ = {"tone-b"};

static void yes(Family *f, const char *what, int cond) {
    if (cond)
        return;
    if (!f->failures++)
        f->first = what;
}

static long long now_ms(void) {
    LARGE_INTEGER c, f;
    QueryPerformanceCounter(&c);
    QueryPerformanceFrequency(&f);
    return c.QuadPart * 1000 / f.QuadPart;
}

// ------------------------------------------------------------ signals

#define PI 3.14159265358979323846

static double cosine(double x) {
    double term = 1, sum = 1;
    for (int k = 1; k < 20; k++) {
        term *= -x * x / ((2 * k - 1) * (2 * k));
        sum += term;
    }
    return sum;
}
static double sine(double x) {
    double term = x, sum = x;
    for (int k = 1; k < 20; k++) {
        term *= -x * x / ((2 * k) * (2 * k + 1));
        sum += term;
    }
    return sum;
}

#define R44 44100
#define R48 48000
#define TONE_MS 600
#define A_FRAMES (R44 * TONE_MS / 1000)
#define B_FRAMES (R48 * TONE_MS / 1000)
static short tone_a_buf_[2 * A_FRAMES]; // left 440 Hz at 0.5, 44100 Hz
static short tone_b_buf_[2 * B_FRAMES]; // right 770 Hz at 0.5, 48000 Hz

/// One channel at 0.5 from phase 0, the other silent.
static void tone(short *b, int frames, int rate, int hz, int right) {
    double w = 2 * PI * hz / rate, cw = cosine(w), sw = sine(w), x = 1, y = 0;
    for (int i = 0; i < frames; i++) {
        double v = 0.5 * 32767 * y;
        b[2 * i + right] = (short)(v < 0 ? v - 0.5 : v + 0.5);
        b[2 * i + !right] = 0;
        double nx = x * cw - y * sw, ny = y * cw + x * sw;
        x = nx, y = ny;
    }
}

static WAVEFORMATEX pcm(DWORD rate) {
    WAVEFORMATEX f;
    fill(&f, sizeof f, 0);
    f.wFormatTag = WAVE_FORMAT_PCM;
    f.nChannels = 2;
    f.nSamplesPerSec = rate;
    f.wBitsPerSample = 16;
    f.nBlockAlign = 4;
    f.nAvgBytesPerSec = rate * 4;
    return f;
}

// ------------------------------------------------------------ one stream

static WAVEHDR th_[8];

/// Queue `frames` of `data` as 100 ms headers and wait for every one.
static void stream_out(Family *f, HWAVEOUT h, short *data, int frames, int rate) {
    int per = rate / 10, n = 0;
    for (int i = 0; i < frames && n < 8; i += per, n++) {
        int len = frames - i < per ? frames - i : per;
        fill(&th_[n], sizeof th_[n], 0);
        th_[n].lpData = (LPSTR)(data + 2 * i);
        th_[n].dwBufferLength = (DWORD)len * 4;
        yes(f, "waveOutPrepareHeader", waveOutPrepareHeader(h, &th_[n], sizeof th_[n]) == MMSYSERR_NOERROR);
    }
    for (int i = 0; i < n; i++)
        yes(f, "waveOutWrite", waveOutWrite(h, &th_[i], sizeof th_[i]) == MMSYSERR_NOERROR);
    long long end = now_ms() + 5000;
    for (int i = 0; i < n; i++) {
        while (!(th_[i].dwFlags & WHDR_DONE) && now_ms() < end)
            Sleep(1);
        yes(f, "every header returned within 5 s", (th_[i].dwFlags & WHDR_DONE) != 0);
        waveOutUnprepareHeader(h, &th_[i], sizeof th_[i]);
    }
    MMTIME t;
    t.wType = TIME_BYTES;
    t.u.cb = 0;
    yes(f, "waveOutGetPosition", waveOutGetPosition(h, &t, sizeof t) == MMSYSERR_NOERROR);
    yes(f, "the position is every byte written", t.wType == TIME_BYTES && t.u.cb == (DWORD)frames * 4);
}

static void tone_a(void) {
    Family *f = &tone_a_;
    WAVEFORMATEX fmt = pcm(R44);
    HWAVEOUT h = 0;
    yes(f, "waveOutOpen(WAVE_MAPPER)", waveOutOpen(&h, WAVE_MAPPER, &fmt, 0, 0, CALLBACK_NULL) == MMSYSERR_NOERROR);
    if (!h)
        return;
    stream_out(f, h, tone_a_buf_, A_FRAMES, R44);
    yes(f, "waveOutClose", waveOutClose(h) == MMSYSERR_NOERROR);
}

static void tone_b(void) {
    Family *f = &tone_b_;
    WAVEFORMATEX fmt = pcm(R48);
    HWAVEOUT h = 0;
    yes(f, "waveOutOpen(WAVE_MAPPER)", waveOutOpen(&h, WAVE_MAPPER, &fmt, 0, 0, CALLBACK_NULL) == MMSYSERR_NOERROR);
    if (!h)
        return;
    DWORD v = 0;
    yes(f, "waveOutSetVolume", waveOutSetVolume(h, 0x80008000u) == MMSYSERR_NOERROR);
    yes(f, "waveOutGetVolume", waveOutGetVolume(h, &v) == MMSYSERR_NOERROR);
    yes(f, "the volume read back", v == 0x80008000u);
    stream_out(f, h, tone_b_buf_, B_FRAMES, R48);
    yes(f, "the volume restored", waveOutSetVolume(h, 0xffffffffu) == MMSYSERR_NOERROR);
    yes(f, "waveOutClose", waveOutClose(h) == MMSYSERR_NOERROR);
}

void entry(void) {
    tone(tone_a_buf_, A_FRAMES, R44, 440, 0);
    tone(tone_b_buf_, B_FRAMES, R48, 770, 1);
    if (!waveOutGetNumDevs()) {
        out("FAIL tone-a no wave device\nm9 waveout physical: fail\n");
        ExitProcess(1);
    }
    tone_a();
    Sleep(300);
    tone_b();
    Family *fams[] = {&tone_a_, &tone_b_};
    int total = 0;
    for (int i = 0; i < 2; i++) {
        total += fams[i]->failures;
        out(fams[i]->failures ? "FAIL " : "");
        out(fams[i]->name);
        if (fams[i]->failures) {
            out(" ");
            out(fams[i]->first);
            out("\n");
        } else {
            out(": ok\n");
        }
    }
    out(total ? "m9 waveout physical: fail\n" : "m9 waveout physical: pass\n");
    ExitProcess(total > 255 ? 255 : total);
}
