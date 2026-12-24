// level: kernel32-only
// link: user32 gdi32
// cflags: -ffreestanding -fno-builtin -mno-stack-arg-probe
// Common benchmark `gl-frame` (docs/zink-plan.md slice 8): OpenGL frames of a
// real size, where the graphics card has work too. Each frame draws 1,200
// objects of 512 triangles, from the back to the front, into a 1920x1080
// half-float picture with a depth buffer: two textures of 512x512 with
// mipmaps, twelve lights with a highlight, eight surfaces and three programs in
// turn. A second pass filters that picture with 25 samples and maps it to the
// window. One operation is one frame with its swap.
//
// The last frame is read back. Two flat squares on the same place check the
// depth buffer and the second pass by their exact colour, and most of the
// picture must not be background.

#include "bench_gl.h"

#define W 1920
#define H 1080
#define OBJECTS 1200
#define SIDE 16
#define TEXELS 512
#define FRAMES 300

static const char OBJECT[] =
    "#version 330\n"
    "layout(location = 0) in vec2 grid; uniform vec4 place; uniform vec4 turn;\n"
    "out vec3 normal; out vec3 position; out vec2 at;\n"
    "void main() {\n"
    "    float a = grid.x * 6.2831853, b = grid.y * 3.14159265;\n"
    "    vec3 n = vec3(cos(a) * sin(b), cos(b), sin(a) * sin(b));\n"
    "    n.xz = mat2(turn.x, turn.y, -turn.y, turn.x) * n.xz;\n"
    "    normal = n; at = grid * 3.0 + turn.zw;\n"
    "    position = place.xyz + n * place.w * (1.0 + 0.1 * sin(a * 5.0));\n"
    "    float z = position.z;\n"
    "    gl_Position = vec4(position.x * 0.9, position.y * 1.6, (z - 1.0) * 64.0 / 63.0 * 2.0 - z, z);\n"
    "}\n";
// The three kinds of surface differ in how they mix the two textures.
#define LIT(mix)                                                                                                      \
    "#version 330\n"                                                                                                  \
    "in vec3 normal; in vec3 position; in vec2 at; out vec4 colour;\n"                                                \
    "uniform sampler2D image; uniform sampler2D detail; uniform vec4 tint;\n"                                         \
    "void main() {\n"                                                                                                 \
    "    vec3 d = texture(detail, at * 4.0).rgb, base = texture(image, at).rgb;\n"                                    \
    "    vec3 n = normalize(normal + (d - 0.5) * 0.4), eye = normalize(-position), sum = vec3(0.05);\n"               \
    "    base = " mix ";\n"                                                                                           \
    "    for (int i = 0; i < 12; i++) {\n"                                                                            \
    "        float k = float(i);\n"                                                                                   \
    "        vec3 l = vec3(k * 3.0 - 16.0, 8.0 - mod(k, 3.0) * 8.0, 2.0 + mod(k, 4.0) * 6.0) - position;\n"           \
    "        float far = dot(l, l); l *= inversesqrt(far);\n"                                                         \
    "        float light = max(dot(n, l), 0.0), shine = pow(max(dot(n, normalize(l + eye)), 0.0), tint.w);\n"         \
    "        sum += (light + shine) * 30.0 / (1.0 + far) * vec3(1.0, 0.9 - k * 0.02, 0.6 + k * 0.03);\n"              \
    "    }\n"                                                                                                         \
    "    colour = vec4(base * tint.rgb * sum, 1);\n"                                                                  \
    "}\n"
static const char *const SURFACES[3] = {LIT("base * d"), LIT("mix(base, d, 0.3)"), LIT("base * base + d * 0.2")};
static const char FLAT_VERTEX[] = "#version 330\n"
                                  "layout(location = 0) in vec2 grid; uniform vec4 place;\n"
                                  "void main() { gl_Position = vec4(place.xy + grid * place.w, place.z, 1); }\n";
static const char FLAT[] = "#version 330\n"
                           "uniform vec4 tint; out vec4 colour; void main() { colour = tint; }\n";
static const char WHOLE[] = "#version 330\n"
                            "void main() { gl_Position = vec4(gl_VertexID == 1 ? 3 : -1, gl_VertexID == 2 ? 3 : -1,\n"
                            "                                 0, 1); }\n";
static const char POST[] = "#version 330\n"
                           "uniform sampler2D image; out vec4 colour;\n"
                           "void main() {\n"
                           "    vec3 sum = vec3(0); ivec2 at = ivec2(gl_FragCoord.xy);\n"
                           "    for (int y = -2; y <= 2; y++) for (int x = -2; x <= 2; x++)\n"
                           "        sum += texelFetch(image, clamp(at + ivec2(x, y) * 2, ivec2(0),\n"
                           "                                       ivec2(1919, 1079)), 0).rgb;\n"
                           "    vec3 c = mix(texelFetch(image, at, 0).rgb, sum / 25.0, 0.3);\n"
                           "    colour = vec4(c / (1.0 + c), 1);\n"
                           "}\n";

static struct program {
    GLuint id;
    int place, turn, tint;
} lit[3], flat;
static GLuint post, mesh, target, picture, textures[8], details[2];
static unsigned char texels[TEXELS * TEXELS * 4];
static unsigned char pixels[H][W][4];

static struct program program(const char *vertex, const char *fragment) {
    struct program p;
    p.id = gl_program(vertex, fragment);
    p.place = glGetUniformLocation(p.id, "place");
    p.turn = glGetUniformLocation(p.id, "turn");
    p.tint = glGetUniformLocation(p.id, "tint");
    glUseProgram(p.id);
    glUniform1i(glGetUniformLocation(p.id, "image"), 0);
    glUniform1i(glGetUniformLocation(p.id, "detail"), 1);
    return p;
}

/// A square of `rgb` at depth `z` in the window's lower left corner.
static void square(float z, float r, float g, float b) {
    glUniform4f(flat.place, -1, -1, z, 0.1f);
    glUniform4f(flat.tint, r, g, b, 1);
    glDrawElements(GL_TRIANGLES, SIDE * SIDE * 6, GL_UNSIGNED_SHORT, 0);
}

static void draw(int frame) {
    glBindFramebuffer(GL_FRAMEBUFFER, target);
    glEnable(GL_DEPTH_TEST);
    glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    glBindVertexArray(mesh);
    for (int i = 0; i < OBJECTS; i++) {
        // Four layers of 20 by 15, each of which fills the window.
        int layer = i / 300, x = i % 300 % 20, y = i % 300 / 20;
        float z = 26.0f - layer * 6.0f;
        struct program *p = &lit[i / 100 % 3];
        if (i % 100 == 0) {
            glUseProgram(p->id);
            glActiveTexture(GL_TEXTURE0 + 1);
            glBindTexture(GL_TEXTURE_2D, details[i / 100 % 2]);
            glActiveTexture(GL_TEXTURE0);
        }
        glBindTexture(GL_TEXTURE_2D, textures[(i + layer) % 8]);
        glUniform4f(p->place, (x - 9.5f) * z * 0.111f, (y - 7) * z * 0.084f, z, z * 0.05f);
        // A rotation by a rational point of the circle, no sine needed.
        float t = (float)((i * 17 + frame) % 200) / 100 - 1, d = 1 / (1 + t * t);
        glUniform4f(p->turn, (1 - t * t) * d, 2 * t * d, (float)(i % 7) / 7, (float)(i % 5) / 5);
        glUniform4f(p->tint, 0.5f + (i % 3) * 0.25f, 0.5f + (i % 5) * 0.12f, 0.5f + (i % 4) * 0.16f, 8 + i % 5 * 8);
        glDrawElements(GL_TRIANGLES, SIDE * SIDE * 6, GL_UNSIGNED_SHORT, 0);
    }
    glUseProgram(flat.id);
    square(-0.9f, 1, 3, 0.25f);
    square(0, 5, 5, 5);

    glBindFramebuffer(GL_FRAMEBUFFER, 0);
    glDisable(GL_DEPTH_TEST);
    glUseProgram(post);
    glBindTexture(GL_TEXTURE_2D, picture);
    glDrawArrays(GL_TRIANGLES, 0, 3);
}

/// The last frame is what was asked for.
static int right(void) {
    // c / (1 + c) of the nearer square, and of the background.
    static const int marker[3] = {128, 191, 51}, background[3] = {2, 5, 23};
    int seen = 0;
    glReadBuffer(GL_BACK);
    glReadPixels(0, 0, W, H, GL_RGBA, GL_UNSIGNED_BYTE, pixels);
    for (int y = 15; y < H; y += 30)
        for (int x = 15; x < W; x += 30)
            seen += !gl_near(pixels[y][x], background, 2);
    return gl_near(pixels[30][50], marker, 1) && seen > 64 * 36 * 3 / 4;
}

void entry(void) {
    static GLfloat vertices[(SIDE + 1) * (SIDE + 1)][2];
    static unsigned short indices[SIDE * SIDE][6];
    gl_start(W, H);
    for (int i = 0; i < 3; i++)
        lit[i] = program(OBJECT, SURFACES[i]);
    flat = program(FLAT_VERTEX, FLAT);
    post = program(WHOLE, POST).id;
    for (int i = 0; i < (SIDE + 1) * (SIDE + 1); i++) {
        vertices[i][0] = (float)(i % (SIDE + 1)) / SIDE;
        vertices[i][1] = (float)(i / (SIDE + 1)) / SIDE;
    }
    for (int i = 0; i < SIDE * SIDE; i++) {
        unsigned short a = i / SIDE * (SIDE + 1) + i % SIDE, *t = indices[i];
        t[0] = a, t[1] = a + 1, t[2] = a + SIDE + 2, t[3] = a, t[4] = a + SIDE + 2, t[5] = a + SIDE + 1;
    }
    mesh = gl_mesh(vertices[0], sizeof vertices, 2, indices[0], sizeof indices);
    glGenTextures(8, textures);
    glGenTextures(2, details);
    for (int k = 0; k < 10; k++) {
        unsigned noise = 12345 + k;
        for (int i = 0; i < TEXELS * TEXELS * 4; i++) {
            noise = noise * 1664525 + 1013904223;
            int check = (i / 4 % TEXELS / 32 + i / 4 / TEXELS / 32 + k) % 4;
            texels[i] = 80 + check * 30 + (noise >> 24) / 4 + (i % 4 == k % 3 ? 20 : 0);
        }
        glBindTexture(GL_TEXTURE_2D, k < 8 ? textures[k] : details[k - 8]);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, TEXELS, TEXELS, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels);
        glGenerateMipmap(GL_TEXTURE_2D);
    }
    glGenTextures(1, &picture);
    glBindTexture(GL_TEXTURE_2D, picture);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA16F, W, H, 0, GL_RGBA, GL_FLOAT, 0);
    GLuint depth;
    glGenRenderbuffers(1, &depth);
    glBindRenderbuffer(GL_RENDERBUFFER, depth);
    glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT24, W, H);
    glGenFramebuffers(1, &target);
    glBindFramebuffer(GL_FRAMEBUFFER, target);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, picture, 0);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, depth);
    if (glCheckFramebufferStatus(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE)
        bench_fail("the framebuffer");
    glDepthFunc(GL_LEQUAL);
    glClearColor(0.01f, 0.02f, 0.1f, 1);

    gl_warm(draw, 60);
    LONGLONG frequency = bench_frequency(), start, end;
    gl_time(draw, FRAMES, &start, &end);
    if (!right())
        bench_fail("the picture");
    bench_report("gl-frame", FRAMES, frequency, start, end, FRAMES);
}
