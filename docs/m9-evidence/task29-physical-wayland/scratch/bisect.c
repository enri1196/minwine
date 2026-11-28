// Scratch (not part of minwine): which of minwine's SDL habits shortens a
// DualSense rumble? Variant v in argv[1]: 1 open on ADDED, 2 + read state
// each pump, 3 + pinned mappings before init, 4 + same rumble every pump.
#include <SDL3/SDL.h>
#include <SDL3/SDL_main.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static SDL_Gamepad *ds;
static int variant;
static void pump_for(Uint64 ms, int rumble_each) {
    Uint64 end = SDL_GetTicks() + ms;
    while (SDL_GetTicks() < end) {
        SDL_Event e;
        while (SDL_PollEvent(&e)) {
            if (e.type == SDL_EVENT_GAMEPAD_ADDED) {
                SDL_Gamepad *g = SDL_OpenGamepad(e.gdevice.which);
                if (g && SDL_GetGamepadVendor(g) == 0x054c) ds = g;
            }
        }
        if (variant >= 2 && ds) {
            for (int b = 0; b < 15; b++) (void)SDL_GetGamepadButton(ds, (SDL_GamepadButton)b);
            for (int a = 0; a < 6; a++) (void)SDL_GetGamepadAxis(ds, (SDL_GamepadAxis)a);
        }
        if (rumble_each && ds) SDL_RumbleGamepad(ds, 0xFFFF, 0, 0xFFFF);
        SDL_Delay(4);
    }
}
int main(int argc, char **argv) {
    (void)argc;
    variant = atoi(argv[1]);
    SDL_SetMainReady();
    SDL_SetHint(SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, "1");
    if (variant >= 3) {
        FILE *f = fopen(argv[2], "r"); char line[4096]; int n = 0, bad = 0;
        while (f && fgets(line, sizeof line, f)) {
            line[strcspn(line, "\r\n")] = 0;
            if (!line[0] || line[0] == '#') continue;
            if (SDL_AddGamepadMapping(line) < 0) bad++; n++;
        }
        if (f) fclose(f);
        printf("mappings %d refused %d\n", n, bad);
    }
    if (!SDL_InitSubSystem(SDL_INIT_GAMEPAD)) { printf("init: %s\n", SDL_GetError()); return 1; }
    pump_for(500, 0);
    if (!ds) { printf("no dualsense\n"); return 1; }
    printf("V%d: rumble 5 s\n", variant); fflush(stdout);
    SDL_RumbleGamepad(ds, 0xFFFF, 0, 0xFFFF);
    pump_for(5000, variant >= 4);
    SDL_RumbleGamepad(ds, 0, 0, 0);
    pump_for(300, 0);
    SDL_QuitSubSystem(SDL_INIT_GAMEPAD);
    return 0;
}
