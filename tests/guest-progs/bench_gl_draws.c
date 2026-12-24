// level: kernel32-only
// link: user32 gdi32
// cflags: -ffreestanding -fno-builtin -mno-stack-arg-probe
// Common benchmark `gl-draws` (docs/zink-plan.md slice 8): many small OpenGL
// draws with a state change before each, so mostly processor time in the
// API's path. A 640x480 window is drawn as 80x60 cells of 8x8 pixels, one
// glDrawElements of two triangles each. Before every draw: the other of
// two programs with its vertex array, another texture (of eight) and two
// uniforms; every eighth draw blending on or off. One operation is one draw
// with its changes. Every cell of the last frame is read back and must have
// its own colour, which depends on the frame, the texture and the program.

#include "bench_gl.h"

#define COLUMNS 80
#define ROWS 60
#define CELL 8
#define DRAWS (COLUMNS * ROWS)
#define FRAMES 100

static const char VERTEX[] = "#version 330\n"
                             "layout(location = 0) in vec2 corner; uniform vec4 place; out vec2 at;\n"
                             "void main() { at = corner; gl_Position = vec4(place.xy + corner * place.zw, 0, 1); }\n";
static const char PLAIN[] = "#version 330\n"
                            "in vec2 at; uniform sampler2D image; uniform vec4 tint; out vec4 colour;\n"
                            "void main() { colour = vec4((texture(image, at) * tint).rgb, 1); }\n";
static const char SWAPPED[] = "#version 330\n"
                              "in vec2 at; uniform sampler2D image; uniform vec4 tint; out vec4 colour;\n"
                              "void main() { colour = vec4((texture(image, at) * tint).bgr, 1); }\n";

static GLuint programs[2], arrays[2], textures[8];
static int place[2], tint[2];
static unsigned char pixels[ROWS * CELL][COLUMNS * CELL][4];

/// Channel `c` of a cell's tint in a frame: 64 to 255.
static int channel(int i, int frame, int c) {
    return 64 + (i * (7 + 6 * c) + frame * 29) % 192;
}

static void draw(int frame) {
    glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    for (int i = 0; i < DRAWS; i++) {
        int p = i & 1;
        glUseProgram(programs[p]);
        glBindVertexArray(arrays[p]);
        glBindTexture(GL_TEXTURE_2D, textures[i % 8]);
        if (i % 8 == 0) {
            if (i & 8)
                glEnable(GL_BLEND);
            else
                glDisable(GL_BLEND);
        }
        glUniform4f(place[p], (float)(i % COLUMNS) * 2 / COLUMNS - 1, (float)(i / COLUMNS) * 2 / ROWS - 1,
                    2.0f / COLUMNS, 2.0f / ROWS);
        glUniform4f(tint[p], channel(i, frame, 0) / 255.0f, channel(i, frame, 1) / 255.0f,
                    channel(i, frame, 2) / 255.0f, 1);
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, 0);
    }
}

/// The cells of frame `frame` that have their colour.
static int right(int frame) {
    int n = 0;
    glReadBuffer(GL_BACK);
    glReadPixels(0, 0, COLUMNS * CELL, ROWS * CELL, GL_RGBA, GL_UNSIGNED_BYTE, pixels);
    for (int i = 0; i < DRAWS; i++) {
        int want[3];
        for (int c = 0; c < 3; c++) {
            int from = i & 1 ? 2 - c : c;
            // Texture i has the channels of the bits of i + 1; the last all.
            int bits = i % 8 == 7 ? 7 : i % 8 + 1;
            want[c] = bits >> from & 1 ? channel(i, frame, from) : 0;
        }
        n += gl_near(pixels[i / COLUMNS * CELL + CELL / 2][i % COLUMNS * CELL + CELL / 2], want, 1);
    }
    return n;
}

void entry(void) {
    static const GLfloat corners[2][8] = {{0, 0, 1, 0, 1, 1, 0, 1}, {1, 1, 0, 1, 0, 0, 1, 0}};
    static const unsigned short indices[6] = {0, 1, 2, 0, 2, 3};
    static unsigned char image[4 * 4 * 4];
    gl_start(COLUMNS * CELL, ROWS * CELL);
    for (int i = 0; i < 2; i++) {
        programs[i] = gl_program(VERTEX, i ? SWAPPED : PLAIN);
        place[i] = glGetUniformLocation(programs[i], "place");
        tint[i] = glGetUniformLocation(programs[i], "tint");
        arrays[i] = gl_mesh(corners[i], sizeof corners[i], 2, indices, sizeof indices);
    }
    glGenTextures(8, textures);
    for (int i = 0; i < 8; i++) {
        int bits = i == 7 ? 7 : i + 1;
        for (int k = 0; k < (int)sizeof image; k++)
            image[k] = k % 4 == 3 || bits >> k % 4 & 1 ? 255 : 0;
        glBindTexture(GL_TEXTURE_2D, textures[i]);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, image);
    }
    // The new colour alone: blending changes the state and not the picture.
    glBlendFunc(1, 0);
    glClearColor(0, 0, 0, 1);

    gl_warm(draw, 60);
    LONGLONG frequency = bench_frequency(), start, end;
    gl_time(draw, FRAMES, &start, &end);
    if (right(FRAMES - 1) != DRAWS)
        bench_fail("the picture");
    bench_report("gl-draws", (long long)FRAMES * DRAWS, frequency, start, end, (long long)FRAMES * DRAWS);
}
