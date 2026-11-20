#!/bin/bash
# usage: cmp.sh rounds "variant..." "exe..."  -> prints raw lines "variant exe ns"
# a variant is minwine-<name> (binary target/exp/minwine-<name>, optional SYS32 from target/exp/sys32-<name>) or wine
rounds=$1; vars=($2); exes=($3); E=<repo>/target/exp
for r in $(seq 1 $rounds); do
  n=${#vars[@]}
  for exe in "${exes[@]}"; do
    for k in $(seq 0 $((n-1))); do
      v=${vars[$(( (k + r) % n ))]}
      if [ $v = wine ]; then line=$($E/run1.sh wine $exe)
      else s=$E/sys32-${v#minwine-}; [ -d $s ] && export SYS32=$s || unset SYS32
           line=$(MW=$E/$v $E/run1.sh minwine $exe); fi
      echo "$v $exe $(echo "$line" | awk '{for(i=1;i<=NF;i++){split($i,a,"=");m[a[1]]=a[2]} printf "%.3f", m["ticks"]*1e9/m["frequency"]/m["operations"]}')"
    done
  done
done
