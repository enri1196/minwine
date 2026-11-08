#!/usr/bin/env python3
"""Task 03 independent PE/status/no-display acceptance; optional real Wayland.

Run after guest-dlls, guest-progs and cargo build -p cli. No Wine data; ABI
contracts are D230-D232 and Microsoft x64 ABI. Keeps full MWST terminal status.
"""
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]

def run(mode, expected, video=False):
    env = os.environ.copy()
    if not video:
        for name in ("WAYLAND_DISPLAY", "DISPLAY", "SDL_VIDEO_DRIVER", "SDL_AUDIO_DRIVER"):
            env.pop(name, None)
    read_fd, write_fd = os.pipe2(os.O_NONBLOCK | os.O_CLOEXEC)
    try:
        with tempfile.TemporaryDirectory(prefix="m9-task03-") as prefix:
            command = [str(ROOT / "target/debug/minwine"), "run", "--prefix", prefix,
                       "--status-fd", str(write_fd), "--system32", str(ROOT / "target/guest/system32"),
                       str(ROOT / "target/guest-progs" / ("m9_platform_video.exe" if video else "m9_callback_abi.exe"))]
            if mode:
                command.append(mode)
            child = subprocess.Popen(command, pass_fds=(write_fd,), stdout=subprocess.PIPE,
                                     stderr=subprocess.PIPE, env=env)
            try:
                stdout, stderr = child.communicate(timeout=15)
            except subprocess.TimeoutExpired:
                child.kill()  # exact child PID only
                child.communicate()
                raise
            os.close(write_fd)
            write_fd = -1
            raw = os.read(read_fd, 32)
            assert len(raw) == 16, (mode, raw, stdout, stderr)
            assert struct.unpack("<4sHHII", raw) == (b"MWST", 1, 16, 1, expected), (mode, raw, stdout, stderr)
            assert child.returncode == expected & 255, (mode, child.returncode, stdout, stderr)
            if expected == 0:
                assert b"m9 callback ABI: pass" in stdout, stdout
                if video:
                    assert b"late Wayland init: pass" in stdout, stdout
            print(f"{mode or ('Wayland second-thread init' if video else 'no-display ABI')}: pass; MWST={expected:08x}")
    finally:
        os.close(read_fd)
        if write_fd >= 0:
            os.close(write_fd)

for case, status in (("", 0), ("--callback-process", 0xC1234500),
                     ("--callback-thread", 0xC1234501), ("--callback-unhandled", 0xE0420042)):
    run(case, status)
if "--video" in sys.argv:
    run("", 0, video=True)
