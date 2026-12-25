#!/bin/bash
# Start the headless compositor once (as ci.yml does).
mkdir -p -m 700 /opt/tools/wayland; export XDG_RUNTIME_DIR=/opt/tools/wayland
[ -S $XDG_RUNTIME_DIR/wayland-1 ] && pgrep -x sway >/dev/null && exit 0
printf '%s\n' 'xwayland disable' 'output HEADLESS-1 mode 1280x800 position 0 0' > /opt/tools/sway.config
WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 setsid nohup sway -c /opt/tools/sway.config > /opt/tools/log/sway.log 2>&1 &
for _ in $(seq 75); do [ -S $XDG_RUNTIME_DIR/wayland-1 ] && exit 0; sleep .2; done; exit 1
