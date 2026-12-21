"""Mac: python3 capture_r25.py /dev/cu.usbmodem... . Ctrl-C or create stop in trial directory."""
import ctypes
import datetime
import os
from pathlib import Path
import select
import sys
import tempfile
import termios
import time
import tty


def timestamp():
    return datetime.datetime.now().isoformat(timespec="milliseconds")


def keys(state):
    ctrl = state(0, 59) or state(0, 62)
    return {"F18": state(0, 79), "Ctrl+Up": ctrl and state(0, 126),
            "Ctrl+Down": ctrl and state(0, 125)}


def capture(port, directory, state, duration=1200):
    fd = os.open(port, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
    saved = termios.tcgetattr(fd)
    try:
        tty.setraw(fd)
        with (directory / "events.log").open("x", buffering=1) as log, \
             (directory / "shortcuts.log").open("x", buffering=1) as host:
            last = keys(state)
            print(timestamp(), "start", file=host)
            print("Recording", port, directory, flush=True)
            end = time.monotonic() + duration
            line = b""
            check = 0
            while time.monotonic() < end:
                if time.monotonic() >= check:
                    if (directory / "stop").exists():
                        break
                    check = time.monotonic() + .1
                current = keys(state)
                for name, down in current.items():
                    if last[name] != down:
                        print(timestamp(), name, "pressed" if down else "released", file=host)
                last = current
                if select.select([fd], [], [], .002)[0]:
                    chunk = os.read(fd, 65536)
                    if not chunk:
                        print(timestamp(), "disconnected", file=log)
                        break
                    *lines, line = (line + chunk).split(b"\n")
                    for raw in lines:
                        print(timestamp(), raw.decode("utf8", "replace").rstrip(), file=log)
    finally:
        try:
            termios.tcsetattr(fd, termios.TCSANOW, saved)
        finally:
            os.close(fd)


if __name__ == "__main__":
    if len(sys.argv) != 2 or not sys.argv[1].startswith("/dev/cu.usbmodem"):
        sys.exit(__doc__)
    state = ctypes.CDLL("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics").CGEventSourceKeyState
    state.argtypes = [ctypes.c_int32, ctypes.c_uint16]
    state.restype = ctypes.c_bool
    try:
        capture(sys.argv[1], Path(tempfile.mkdtemp(prefix="R25-trial-", dir=".")), state)
    except KeyboardInterrupt:
        pass
