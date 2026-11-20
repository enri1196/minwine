#define _GNU_SOURCE
#include <dirent.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/xattr.h>
#include <time.h>
#include <unistd.h>
struct xa { unsigned long long value; unsigned size, flags; };
static long gx(int d, const char *n) { char v[4]; struct xa a = {(unsigned long long)v, 4, 0};
  return syscall(464, d, n, 0, "user.minwine.sparse", &a, sizeof a); }
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec * 1e-9; }
int main(int argc, char **argv) {
  const char *dir = argv[1]; int mode = atoi(argv[2]), passes = 200;
  int d = open(dir, O_RDONLY | O_DIRECTORY); char names[2100][32]; int n = 0;
  DIR *dd = fdopendir(dup(d)); struct dirent *e; while ((e = readdir(dd))) if (e->d_name[0] != '.') strcpy(names[n++], e->d_name);
  char path[512]; double t0 = now(); long ok = 0;
  for (int p = 0; p < passes; p++) for (int i = 0; i < n; i++) {
    struct stat st; struct statx sx;
    if (mode == 0) { int f = openat(d, names[i], O_PATH | O_CLOEXEC); fstat(f, &st); close(f); ok += gx(d, names[i]) < 0; }
    else if (mode == 1) { statx(d, names[i], 0, STATX_BASIC_STATS | STATX_BTIME, &sx); ok += gx(d, names[i]) < 0; }
    else if (mode == 2) { statx(d, names[i], 0, STATX_BASIC_STATS | STATX_BTIME, &sx); ok++; }
    else { snprintf(path, sizeof path, "%s/%s", dir, names[i]); char v[64]; fstatat(AT_FDCWD, path, &st, 0);
           getxattr(path, "user.DOSATTRIB", v, sizeof v); getxattr(path, "user.WINEREPARSE", v, sizeof v); ok++; }
  }
  printf("mode %d: %.0f ns/entry (%d entries, ok=%ld)\n", mode, (now() - t0) * 1e9 / passes / n, n, ok);
}
