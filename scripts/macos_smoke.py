#!/usr/bin/env python3
"""Check real Apple Silicon collection and terminal cleanup without root or load."""
import argparse
import fcntl
import json
import os
import select
import struct
import subprocess
import termios
import time
from pathlib import Path

def run(binary):
    def snapshot(*args):
        return json.loads(subprocess.check_output([binary, "--json", *args], timeout=10))
    f = snapshot("--no-processes")
    assert f["mode"] == "live", f["mode"]
    assert f["devices"][0]["id"] == "AP:0"
    d = f["devices"][0]
    assert d["vendor"] == "apple" and d["memory_scope"] == "unified_system"
    assert d["vram_total_mib"] == f["host"]["ram_total_mib"] > 0
    assert d["util_pct"] is not None or d["vram_used_mib"] is not None
    assert f["processes"] == []
    assert 0 <= f["host"]["cpu_pct"] <= 100
    g = snapshot("--vendor", "apple")
    assert all(p.get("vram_mib") is None and all(a.get("vram_mib") is None
               for a in p["allocations"]) for p in g["processes"])
    assert len({p["pid"] for p in g["processes"]}) == len(g["processes"])
    assert 0 <= g["host"]["cpu_pct"] <= 100
    print("Live GPU:", d["name"], "cores", d.get("compute_units"), "RAM MiB",
          d["vram_total_mib"], "GPU MiB", d["vram_used_mib"], "util", d["util_pct"],
          "CPU %", f["host"]["cpu_pct"], "matched clients", len(g["processes"]))
    master, slave = os.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 130, 0, 0))
    original = termios.tcgetattr(master)
    def terminal():
        os.setsid()
        fcntl.ioctl(0, termios.TIOCSCTTY, 0)
    proc = subprocess.Popen([binary, "--lang", "en"], stdin=slave, stdout=slave,
                            stderr=slave, preexec_fn=terminal, env=dict(os.environ, TERM="xterm-256color"))
    raw = bytearray()
    def read_until(marker, timeout):
        deadline = time.monotonic() + timeout
        while marker not in raw and time.monotonic() < deadline:
            if select.select([master], [], [], 0.1)[0]:
                raw.extend(os.read(master, 65536))
        assert marker in raw, f"missing terminal marker {marker!r}"
    try:
        read_until(b"AP:0", 8)
        assert b"Apple" in raw
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
        os.write(master, b"2")
        time.sleep(0.2)
        os.write(master, b"1q")
        read_until(b"\x1b[?1049l", 5)
        assert proc.wait(3) == 0
        assert termios.tcgetattr(master) == original
        print("Live terminal enter, resize, views, quit and termios restoration OK")
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)

if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    run(str(args.binary.resolve()))
