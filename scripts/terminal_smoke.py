#!/usr/bin/env python3
"""Drive the actual binary in a pseudo-terminal, with rapid SSH-like resizes.

Install pyte 0.8.2 to check the final character grid in addition to control
sequences and termios. Does not run vendor tools or require a GPU.
"""
import argparse
import fcntl
import os
import select
import signal
import struct
import subprocess
import termios
import time
from pathlib import Path

try:
    import pyte
except ImportError:
    pyte = None


def size(fd, width, height):
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", height, width, 0, 0))


def run(binary, language, exit_key, exercise, hygon=False):
    width, height = (138, 38) if hygon else (144, 38)
    master, slave = os.openpty()
    size(slave, width, height)
    original = termios.tcgetattr(master)

    def controlling_terminal():
        os.setsid()
        fcntl.ioctl(0, termios.TIOCSCTTY, 0)

    args = [binary, "--demo", "--lang", language]
    if hygon:
        args.extend(["--vendor", "hygon", "--sort", "pid"])
    child = subprocess.Popen(args, stdin=slave, stdout=slave,
                             stderr=slave, preexec_fn=controlling_terminal,
                             env=dict(os.environ, TERM="xterm-256color", LANG="C.UTF-8"))
    screen = pyte.Screen(width, height) if pyte else None
    stream = pyte.ByteStream(screen) if screen else None
    raw = bytearray()

    def read(duration, until=b""):
        start = len(raw)
        deadline = time.monotonic() + duration
        while time.monotonic() < deadline:
            wait = max(0, deadline - time.monotonic())
            if not select.select([master], [], [], wait)[0]:
                break
            data = os.read(master, 65536)
            if not data:
                break
            raw.extend(data)
            if stream:
                stream.feed(data)
            if until and until in raw[start:]:
                break
        return raw[start:]

    def page():
        if not screen:
            return ""
        # pyte raises IndexError when a vacated wide cell was not erased.
        return "\n".join(screen.display)

    def check(marker):
        if screen:
            display = page()
            assert marker in display, (marker, display)
            assert display.count("xxtop") == 1, display
            footers = [n for n, line in enumerate(screen.display)
                       if line.lstrip().startswith(("q 退出", "q quit", "Esc 返回  Pg", "Esc back  Pg"))]
            assert footers == [screen.lines - 1], display

    def key(s, expected):
        os.write(master, s.encode())
        read(0.15)
        check(expected)

    try:
        read(8, b"sglang")
        read(0.12)
        assert b"sglang" in raw and b"HY:0" in raw
        assert (b"HY:7" if hygon else b"NP:0.0") in raw
        check("24816")
        first = len(raw)
        if hygon:
            key("p", "已暂停")
            key(" ", "94720 MiB")
            for marker in ("DTK", "hy-smi", "VBIOS", "Kernel", "平均利用率", "显存占用",
                           "48640", "46080", "HY:7", "整卡%"):
                check(marker)
            key("d", "HY:0 利用率")
            key("j", "HY:1 显存占用")
            key("i", "[HY:1]")
            key("i", "48640")
            key("c", "整卡%")
            if screen:
                assert "平均利用率" not in page()
            key("a", "平均利用率")
        elif exercise:
            key("p", "PAUSED" if language == "en" else "已暂停")
            key("s24816\r", "48640")
            key(" v", "46080")
            key("\r", "94720")
            key("\r", "48640")
            key("i", "HY:0")
            key("i", "HY:1")
            key("\x1b", "HY:1")
            for code, en, zh in [
                ("2", "UTIL", "利用率"), ("3", "systemd", "systemd"),
                ("4", "train", "train"), ("5", "VBIOS", "VBIOS"),
                ("?", "KEYS & METRICS", "键盘与指标"), ("?", "VBIOS", "VBIOS"),
                ("1", "CARD%", "整卡%"),
            ]:
                key(code, zh if language == "zh" else en)
            # Simulate repeated maximize, split pane and restore events. Resize
            # detection must work without a new sample (still paused).
            for w, h in [(260, 70), (80, 24), (57, 13), (132, 32), (244, 63), (90, 25)] * 2:
                if screen:
                    screen.resize(h, w)
                size(slave, w, h)
                part = read(0.4)
                assert b"\x1b[1;1H\x1b[J" in part, (w, h, part[:60])
                check("已暂停" if language == "zh" else "PAUSED")
                if h >= 24:
                    check("24816")
            key("r", "HY:0")
            assert not read(0.2), "redrew while paused"
        if isinstance(exit_key, bytes):
            os.write(master, exit_key)
        else:
            child.send_signal(exit_key)
        read(2, b"\x1b[?1049l")
        assert child.wait(2) == 0, child.returncode
        read(0.05)
        assert termios.tcgetattr(master) == original, "termios not restored"
        assert raw.count(b"\x1b[?1049h") == raw.count(b"\x1b[?1049l") == 1
        assert b"\x1b[3J" not in raw and b"\x1b[2J" not in raw
        assert b"\r" not in raw and b"\n" not in raw
        before, after = raw.split(b"\x1b[?1049l")
        for esc in [b"\x1b[?1000l", b"\x1b[?1006l", b"\x1b[?7h", b"\x1b[?25h"]:
            assert esc in before[-100:], esc
        assert after in (b"", b"\x1b[?25h")
        print(f"OK lang={language} exit={exit_key!r} first={first} bytes grid={screen is not None}", flush=True)
    finally:
        if child.poll() is None:
            child.kill()
            child.wait()
        os.close(master)
        os.close(slave)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    for lang, key, full in [("zh", b"q", True), ("en", b"\x03", True), ("en", signal.SIGINT, False),
                            ("zh", signal.SIGTERM, False), ("en", signal.SIGHUP, False)]:
        run(args.binary.resolve(), lang, key, full)
    run(args.binary.resolve(), "zh", b"q", False, hygon=True)
