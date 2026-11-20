#include <stdio.h>
#include <stdlib.h>
#include <sys/prctl.h>
#include <time.h>
int main(int c, char **v) {
  if (atoi(v[1])) prctl(PR_SET_TIMERSLACK, 1UL);
  struct timespec a, b, d = {0, 1000000}; double tot = 0; int n = 500;
  for (int i = 0; i < n; i++) { clock_gettime(CLOCK_MONOTONIC, &a); clock_nanosleep(CLOCK_MONOTONIC, 0, &d, 0); clock_gettime(CLOCK_MONOTONIC, &b);
    tot += (b.tv_sec - a.tv_sec) * 1e6 + (b.tv_nsec - a.tv_nsec) / 1e3; }
  printf("slack=%s: %.1f us per 1 ms sleep\n", atoi(v[1]) ? "1ns" : "default(50us)", tot / n);
}
