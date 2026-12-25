# Source this in every shell: tools, build settings, headless display.
export PATH=/opt/tools/llvm-mingw-20261006-ucrt-ubuntu-22.04-x86_64/bin:$PATH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CODEGRAPH_TELEMETRY=0
export CARGO_BUILD_JOBS=2
export XDG_RUNTIME_DIR=/opt/tools/wayland WINEDEBUG=-all
