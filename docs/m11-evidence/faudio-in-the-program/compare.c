/* Renders fixed voice graphs through FAudio's own pass and writes the samples
 * and the time of the passes: built once against the host library and once
 * against the objects in xaudio2_9.dll (D1601). */
#include <FAudio.h>
#include <FAudioFX.h>
#include <FAPOFX.h>
#include <F3DAudio.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <windows.h>
static double now(void) {
    LARGE_INTEGER t, f;
    QueryPerformanceCounter(&t);
    QueryPerformanceFrequency(&f);
    return (double)t.QuadPart / (double)f.QuadPart;
}
#else
#include <time.h>
static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec + t.tv_nsec * 1e-9;
}
#endif
void FAudio_INTERNAL_UpdateEngine(FAudio *, float *);
void FAudio_INTERNAL_InitSIMDFunctions(uint8_t, uint8_t);
#ifndef _WIN32
#define F(r, n, a, c) r SDL_##n a { return c; }
F(void *, malloc, (size_t n), malloc(n))
F(void *, realloc, (void *p, size_t n), realloc(p, n))
void SDL_free(void *p) { free(p); }
F(float, acosf, (float x), acosf(x))
F(float, atan2f, (float y, float x), atan2f(y, x))
F(float, cosf, (float x), cosf(x))
F(float, sinf, (float x), sinf(x))
F(float, sqrtf, (float x), sqrtf(x))
F(float, fabsf, (float x), fabsf(x))
F(double, ceil, (double x), ceil(x))
F(double, log10, (double x), log10(x))
F(double, tan, (double x), tan(x))
F(double, pow, (double x, double y), pow(x, y))
F(int, memcmp, (const void *a, const void *b, size_t n), memcmp(a, b, n))
void SDL_Log(const char *f, ...) { fprintf(stderr, "%s\n", f); }
#endif
#ifdef STUBS
void FAudio_PlatformAddRef(void) {}
void FAudio_PlatformRelease(void) {}
void FAudio_PlatformInit(FAudio *a, uint32_t fl, uint32_t d, FAudioWaveFormatExtensible *m, uint32_t *n, void **dev) {
    (void)fl; (void)d;
    m->Format.wBitsPerSample = 32;
    m->Format.wFormatTag = FAUDIO_FORMAT_EXTENSIBLE;
    m->Format.nBlockAlign = m->Format.nChannels * 4;
    m->Format.nAvgBytesPerSec = m->Format.nSamplesPerSec * m->Format.nBlockAlign;
    m->Format.cbSize = 22;
    m->Samples.wValidBitsPerSample = 32;
    m->dwChannelMask = m->Format.nChannels == 6 ? 0x3F : 3;
    static const uint8_t f[16] = {3, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71};
    memcpy(&m->SubFormat, f, 16);
    *n = m->Format.nSamplesPerSec / 100;
    *dev = a;
}
void FAudio_PlatformQuit(void *d) { (void)d; }
uint32_t FAudio_PlatformGetDeviceCount(void) { return 0; }
uint32_t FAudio_PlatformGetDeviceDetails(uint32_t i, FAudioDeviceDetails *d) { (void)i; (void)d; return 1; }
void *FAudio_PlatformCreateMutex(void) { return (void *)1; }
void FAudio_PlatformDestroyMutex(void *m) { (void)m; }
void FAudio_PlatformLockMutex(void *m) { (void)m; }
void FAudio_PlatformUnlockMutex(void *m) { (void)m; }
void FAudio_Log(char const *m) { fprintf(stderr, "FAudio: %s\n", m); }
#endif

#define FRAMES 96000
static int16_t s16[FRAMES * 2];
static uint8_t s8[FRAMES * 2];
static float sf[FRAMES * 2];
static uint8_t ad[2048 * 70];

/* xorshift, integers only: the same data everywhere */
static uint32_t seed = 0x12345678;
static uint32_t rnd(void) { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; return seed; }

static void fill(void) {
    int32_t a = 0, b = 0;
    for (int i = 0; i < FRAMES * 2; i++) {
        a += (int32_t)(rnd() % 2001) - 1000;
        a -= a / 32;
        b = (i / 2 % 109) * 300 - 16350;
        int32_t v = (a + b) / 2;
        if (v > 32767) v = 32767;
        if (v < -32768) v = -32768;
        s16[i] = (int16_t)v;
        s8[i] = (uint8_t)((v >> 8) + 128);
        sf[i] = (float)v / 32768.0f;
    }
    for (size_t i = 0; i < sizeof ad; i++) ad[i] = (uint8_t)rnd();
    for (size_t i = 0; i < sizeof ad; i += 70) { ad[i] = (uint8_t)(rnd() % 7); ad[i + 1] = 16; ad[i + 2] = 0; }
}

static void ok(uint32_t h, const char *w) { if (h) { fprintf(stderr, "%s: %08x\n", w, h); exit(1); } }

typedef struct { FAudioWaveFormatEx f; uint16_t spb, nc; int16_t c[14]; } __attribute__((packed)) Ad;

static FAudioSourceVoice *source(FAudio *a, int i, uint32_t fl, float ratio, FAudioVoiceSends *to, FAudioEffectChain *fx) {
    static const uint32_t rates[] = {48000, 44100, 22050, 11025, 32000, 96000};
    int kind = i % 4, ch = 1 + i / 4 % 2;
    uint32_t rate = rates[i % 6];
    Ad w = {0};
    FAudioBuffer b = {0};
    w.f.nChannels = (uint16_t)ch;
    w.f.nSamplesPerSec = rate;
    w.f.wFormatTag = kind == 2 ? 3 : 1;
    w.f.wBitsPerSample = kind == 0 ? 16 : kind == 1 ? 8 : 32;
    b.pAudioData = kind == 0 ? (uint8_t *)s16 : kind == 1 ? s8 : (uint8_t *)sf;
    if (kind == 3) {
        static const int16_t c[14] = {256, 0, 512, -256, 0, 0, 192, 64, 240, 0, 460, -208, 392, -232};
        ch = 1;
        w.f.nChannels = 1;
        w.f.wFormatTag = 2;
        w.f.wBitsPerSample = 4;
        w.f.cbSize = 32;
        w.spb = 128;
        w.nc = 7;
        memcpy(w.c, c, sizeof c);
        w.f.nBlockAlign = 70;
        b.pAudioData = ad;
        b.AudioBytes = sizeof ad;
    } else {
        w.f.nBlockAlign = (uint16_t)(ch * w.f.wBitsPerSample / 8);
        b.AudioBytes = FRAMES / 2 * w.f.nBlockAlign;
    }
    w.f.nAvgBytesPerSec = rate * w.f.nBlockAlign;
    b.LoopCount = FAUDIO_LOOP_INFINITE;
    FAudioSourceVoice *v;
    ok(FAudio_CreateSourceVoice(a, &v, &w.f, fl, 4.0f, NULL, to, fx), "source");
    ok(FAudioSourceVoice_SubmitSourceBuffer(v, &b, NULL), "submit");
    ok(FAudioSourceVoice_SetFrequencyRatio(v, ratio, 0), "ratio");
    ok(FAudioVoice_SetVolume(v, 0.02f + 0.01f * (float)(i % 5), 0), "volume");
    if (fl & FAUDIO_VOICE_USEFILTER) {
        FAudioFilterParameters p = {(FAudioFilterType)(i % 4), 0.1f + 0.1f * (float)(i % 7), 1.0f};
        ok(FAudioVoice_SetFilterParameters(v, &p, 0), "filter");
    }
    ok(FAudioSourceVoice_Start(v, 0, 0), "start");
    return v;
}

static FAPO *fx(const FAudioGUID *g) { FAPO *p; ok(FAPOFX_CreateFX(g, &p, NULL, 0), "fx"); return p; }

static void graph(int g, FILE *out) {
    int channels = g == 3 ? 6 : 2, passes = 300, voices = g == 0 ? 8 : 48;
    FAudio *a;
    FAudioMasteringVoice *m;
    ok(FAudioCreate(&a, 0, FAUDIO_DEFAULT_PROCESSOR), "create");
    FAudio_INTERNAL_InitSIMDFunctions(1, 0);
    ok(FAudio_CreateMasteringVoice(a, &m, channels, 48000, 0, 0, NULL), "master");
    FAudioVoiceSends *to = NULL;
    FAudioSendDescriptor sd[2];
    FAudioVoiceSends s = {2, sd};
    if (g >= 2) {
        FAPO *reverb, *meter;
        ok(FAudioCreateReverb9(&reverb, 0), "reverb");
        ok(FAudioCreateVolumeMeter(&meter, 0), "meter");
        FAudioEffectDescriptor d1[2] = {{reverb, 1, 2}, {meter, 1, 2}};
        FAudioEffectDescriptor d2[3] = {{fx(&FAPOFX_CLSID_FXEQ), 1, 2}, {fx(&FAPOFX_CLSID_FXEcho), 1, 2}, {fx(&FAPOFX_CLSID_FXMasteringLimiter), 1, 2}};
        FAudioEffectChain c1 = {2, d1}, c2 = {3, d2};
        FAudioSubmixVoice *s1, *s2;
        ok(FAudio_CreateSubmixVoice(a, &s1, 2, 48000, 0, 0, NULL, &c1), "submix 1");
        ok(FAudio_CreateSubmixVoice(a, &s2, 2, 48000, FAUDIO_VOICE_USEFILTER, 0, NULL, &c2), "submix 2");
        sd[0].Flags = FAUDIO_SEND_USEFILTER; sd[0].pOutputVoice = s1;
        sd[1].Flags = 0; sd[1].pOutputVoice = s2;
        to = &s;
    }
    for (int i = 0; i < voices; i++)
        source(a, i, g ? FAUDIO_VOICE_USEFILTER : 0, i % 3 ? 1.0f + 0.13f * (float)(i % 9) : 1.0f, to, NULL);
    static float buf[480 * 6];
    static double t[300];
    double total = 0;
    for (int p = 0; p < passes; p++) {
        memset(buf, 0, sizeof buf);
        double x = now();
        FAudio_INTERNAL_UpdateEngine(a, buf);
        t[p] = now() - x;
        total += t[p];
        fwrite(buf, 4 * channels, 480, out);
    }
    for (int i = 1; i < passes; i++) for (int j = i; j && t[j] < t[j - 1]; j--) { double q = t[j]; t[j] = t[j - 1]; t[j - 1] = q; }
    printf("graph %d: %d voices, median %.1f us, mean %.1f us\n", g, voices, t[passes / 2] * 1e6, total / passes * 1e6);
    FAudio_Release(a);
}

static void x3d(FILE *out) {
    for (int k = 0; k < 2000; k++) {
        F3DAUDIO_HANDLE h;
        F3DAudioInitialize8(k & 1 ? 0x3F : 3, 343.5f, h);
        F3DAUDIO_LISTENER l = {{0, 0, 1}, {0, 1, 0}, {0, 0, 0}, {0.1f, 0, 0}, NULL};
        F3DAUDIO_CONE cone = {1.0f, 2.0f, 1.0f, 0.3f, 0.1f, 0.9f, 0.2f, 0.8f};
        float az[2] = {4.7f, 1.6f}, mx[12] = {0}, dl[6] = {0}, r[6];
        for (int i = 0; i < 6; i++) r[i] = (float)(rnd() % 2000) / 50.0f - 20.0f;
        F3DAUDIO_EMITTER e = {0};
        e.pCone = k % 3 ? &cone : NULL;
        e.OrientFront.z = 1; e.OrientTop.y = 1;
        e.Position.x = r[0]; e.Position.y = r[1]; e.Position.z = r[2];
        e.Velocity.x = r[3]; e.Velocity.z = r[4];
        e.InnerRadius = 1.0f; e.InnerRadiusAngle = 0.7f;
        e.ChannelCount = 1 + k % 2; e.ChannelRadius = 1.0f; e.pChannelAzimuths = az;
        e.CurveDistanceScaler = 3.0f; e.DopplerScaler = 1.0f;
        F3DAUDIO_DSP_SETTINGS d = {0};
        d.pMatrixCoefficients = mx; d.pDelayTimes = dl;
        d.SrcChannelCount = e.ChannelCount; d.DstChannelCount = k & 1 ? 6 : 2;
        F3DAudioCalculate(h, &l, &e, F3DAUDIO_CALCULATE_MATRIX | F3DAUDIO_CALCULATE_DOPPLER | F3DAUDIO_CALCULATE_LPF_DIRECT | F3DAUDIO_CALCULATE_REVERB | F3DAUDIO_CALCULATE_EMITTER_ANGLE, &d);
        fwrite(mx, 4, 12, out);
        fwrite(&d.LPFDirectCoefficient, 4, 8, out);
    }
}

int main(int c, char **v) {
    char name[256];
    (void)c;
    fill();
    for (int g = 0; g < 4; g++) {
        snprintf(name, sizeof name, "%s-g%d.f32", v[1], g);
        FILE *f = fopen(name, "wb");
        graph(g, f);
        fclose(f);
    }
    snprintf(name, sizeof name, "%s-x3d.f32", v[1]);
    FILE *f = fopen(name, "wb");
    x3d(f);
    fclose(f);
    return 0;
}
