#!/bin/bash
# usage: run1.sh minwine|wine exe [prefix-cmd...]
# runs one bench program; prints its MWBENCH line
eng=$1; exe=$2; shift 2
R=<repo>/target/bench/cca01cc5f4df/arch/1795163415087429307-4989
W=<repo>/target/exp/work-$eng; mkdir -p $W; cd $W
E=<repo>/target/guest-progs/$exe
[ -f "$E" ] || E=$exe
if [ $eng = minwine ]; then
  exec "$@" ${MW:-<repo>/target/exp/minwine-base} run --prefix $R/engines/minwine/prefix --system32 ${SYS32:-<repo>/target/guest/system32} --work-dir $W $E
else
  export WINEDEBUG=-all WINEDLLOVERRIDES='mscoree,mshtml=;winedbg.exe=d' LANG=C.UTF-8 LC_ALL=C.UTF-8 TZ=UTC WINEPREFIX=$R/engines/wine/prefix
  unset DISPLAY WAYLAND_DISPLAY
  exec "$@" wine $E
fi
