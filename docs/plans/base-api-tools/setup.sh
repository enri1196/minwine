#!/bin/bash
# setup.sh: prepare a fresh cloud container (Ubuntu 24.04, root) for the broad API work. Run it in the
# background from the repository's root: it takes 30 to 60 minutes. Safe to run again.
# The steps are those of the first session, put together afterwards: read the output of each.
set -e; repo=$(git rev-parse --show-toplevel); here=$repo/docs/plans/base-api-tools
export DEBIAN_FRONTEND=noninteractive; mkdir -p /opt/tools/{dl,log,scratch}; cp "$here"/* /opt/tools/; chmod +x /opt/tools/{*.sh,bin-xtask,heavy}
if ! command -v wine >/dev/null; then
  dpkg --add-architecture i386; mkdir -p /etc/apt/keyrings
  curl -fsSL -o /etc/apt/keyrings/winehq-archive.key https://dl.winehq.org/wine-builds/winehq.key
  curl -fsSL -o /etc/apt/sources.list.d/winehq-noble.sources https://dl.winehq.org/wine-builds/ubuntu/dists/noble/winehq-noble.sources
  apt-get update -qq
  apt-get install -y -qq --no-install-recommends ninja-build build-essential pkg-config libwayland-dev wayland-protocols libxkbcommon-dev libegl-dev libdecor-0-dev libpipewire-0.3-dev libclang-dev libmpfr-dev libmpc-dev libvulkan1 mesa-vulkan-drivers sway zstd rsync > /opt/tools/log/apt.log
  apt-get install -y -qq --install-recommends winehq-devel > /opt/tools/log/wine.log   # 12.0-rc3 on 2026-12-24; goldens name their version
fi
f=llvm-mingw-20261006-ucrt-ubuntu-22.04-x86_64
if [ ! -d /opt/tools/$f ]; then
  curl -fsSL -o /opt/tools/dl/$f.tar.xz https://github.com/mstorsjo/llvm-mingw/releases/download/20261006/$f.tar.xz
  echo "5f9c6ed95b2d4bdb2869a488c5fd5857fbdabcf288a0aa3eb1da43f6a08d8ab4  /opt/tools/dl/$f.tar.xz" | sha256sum -c -; tar -xJf /opt/tools/dl/$f.tar.xz -C /opt/tools
fi
command -v codegraph >/dev/null || npm install -g @colbymchenry/codegraph@1.6.2
codegraph telemetry off; cd "$repo"; [ -f .codegraph/codegraph.db ] || codegraph init --yes; codegraph sync
. /opt/tools/env.sh; X=/opt/tools/bin-xtask; cargo build --release -p xtask
for s in sdl-build faudio-build; do $X $s > /opt/tools/log/$s.log 2>&1; done
$X guest-dlls --release > /opt/tools/log/guest.log 2>&1
for s in dxvk-stage vkd3d-stage nvapi-stage mesa-stage; do $X $s > /opt/tools/log/$s.log 2>&1 || echo "$s failed"; done
$X guest-progs > /opt/tools/log/progs.log 2>&1
cargo test --workspace --no-run > /opt/tools/log/test-build.log 2>&1
/opt/tools/sway.sh
# Merge drivers for the shared lists, in this checkout only.
cat > "$(git rev-parse --git-path info/attributes)" <<'A'
guest-dlls/*/exports.def merge=union
guest-dlls/*/exports32.def merge=union
api/status.txt merge=union
docs/status.md merge=union
docs/abi.md merge=union
api/STATUS.md merge=ours
docs/m9-api-scope.tsv merge=ours
docs/decisions/README.md merge=ours
A
git config merge.ours.driver 'true'
echo "setup done"; df -h / | tail -n 1
