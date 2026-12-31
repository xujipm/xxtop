#!/usr/bin/env python3
"""Use isolated CLI stand-ins. No hardware, root access, or Internet required."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parents[1]
GPU = "--query-gpu=index,uuid,pci.bus_id,name,driver_version,utilization.gpu,memory.used,memory.total,temperature.gpu"
FULL = GPU + ",power.draw,power.limit,clocks.current.sm,clocks.current.memory,fan.speed,vbios_version"
APPS = "--query-compute-apps=gpu_uuid,pid,used_gpu_memory,process_name"
COMPAT = "--query-compute-apps=gpu_uuid,pid,used_memory,process_name"
CSV = " --format=csv,noheader,nounits"
HY = "--showuse --showmeminfo vram --showtemp --showpower --showmaxpower --showclocks --showbus --showproductname"
META = "--showbus --showproductname --showdriverversion --showvbios --showfwinfo"

# The stand-ins reject any argument outside these explicit read-only queries.
TOOL = """#!/bin/sh
set -eu
tool=$(basename "$0")
printf '%s %s\\n' "$tool" "$*" >> "$REPORT"
case "$tool $*" in
    "hy-smi @HY@ --json")
        if [ "$MODE" = "stuck" ]; then
            sleep 10 &
            echo "$!" > "$REPORT.pid"
            wait
        fi
        if [ "$MODE" = "flood" ]; then
            head -c 5000000 /dev/zero
            exit 1
        fi
        echo '{"card0":{"Card Series":"BW101","HCU use (%)":"82","PCI Bus":"0000:23:00.0","vram Total Memory (MiB)":"65520","vram Total Used Memory (MiB)":"32768"},"card3":{"Card Series":"BW101","PCI Bus":"0000:1d:00.0","HCU use (%)":"44"}}'
        ;;
    "hy-smi @META@") cat "$DATA/hygon.txt" ;;
    "hy-smi --version") echo "Version 1.19.0" ;;
    "hy-smi --showpids") cat "$DATA/hygon.txt" ;;
    "npu-smi info")
        if [ "$MODE" = "broken" ]; then echo "private stderr" >&2; exit 3; fi
        cat "$DATA/ascend.txt"
        ;;
    "nvidia-smi --version")
        echo "NVIDIA-SMI version : 570.124.06"
        echo "Driver version : 570.124.06"
        echo "CUDA Version : 12.8"
        ;;
    "nvidia-smi @FULL@@CSV@"|"nvidia-smi @GPU@@CSV@")
        if [ "$MODE $*" = "old @FULL@@CSV@" ]; then exit 4; fi
        echo '9, GPU-B, 00000000:41:00.0, "GPU, B", 570.124.06, 38, 4800, 81920, 52, [N/A], 400, 1400, 1800, 47, 1.02.03'
        echo '2,GPU-A,00000000:11:00.0,Accelerator A,570.124.06,83,65536,81920,71,232,400,1410,1800,N/A,1.02.01'
        ;;
    "nvidia-smi @APPS@@CSV@"|"nvidia-smi @COMPAT@@CSV@")
        if [ "$MODE $*" = "old @APPS@@CSV@" ]; then exit 5; fi
        echo 'GPU-A,220002,12164,/opt/run/worker'
        echo 'GPU-B,220002,2048,/opt/run/worker'
        echo 'GPU-A,240077,512,/opt/run/test'
        echo 'GPU-Z,4190000,2048,unmatched'
        ;;
    *) echo "rejected" >> "$REPORT"; exit 70;;
esac
"""
for key in ("GPU", "FULL", "APPS", "COMPAT", "CSV", "HY", "META"):
    TOOL = TOOL.replace("@" + key + "@", globals()[key])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    exe = args.binary.resolve()
    with tempfile.TemporaryDirectory(prefix="xxtop-test-") as tmp:
        path = Path(tmp)
        log = path / "log"
        for name in ("hy-smi", "nvidia-smi", "npu-smi"):
            (path / name).write_text(TOOL)
            (path / name).chmod(0o755)
        versions = {".dtk_version": "DTK-25.04.2", ".hyhal_version": "HYHAL-2.3.4",
                    "version.json": '{"cuda":{"version":"12.6.2"}}', "ascend_toolkit_install.info": "version=8.2.RC1"}
        for name, body in versions.items():
            (path / name).write_text(body)
        env = dict(os.environ, REPORT=str(log), DATA=str(HERE / "tests/fixtures"),
                   PATH=f"{path}:/usr/bin:/bin", DTK_HOME=tmp, HYHAL_HOME=tmp,
                   ASCEND_HOME_PATH=tmp, CUDA_HOME=tmp, DTK_VERSION="")

        def run(*flags, mode="ok", success=True):
            log.write_text("")
            result = subprocess.run([exe, "--json", *flags], stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                    env=dict(env, MODE=mode), text=True, timeout=7)
            assert (result.returncode == 0) == success, (flags, result.stderr, result.stdout[:500])
            assert "rejected" not in log.read_text()
            assert "private stderr" not in result.stdout + result.stderr
            return [json.loads(s) for s in result.stdout.splitlines()], log.read_text().splitlines()

        start = time.monotonic()
        frames, calls = run("--vendor", "hy,nv,huawei", "--count", "2")
        assert time.monotonic() - start >= 1
        assert len(frames) == 2 and calls.count("hy-smi --version") == 1
        assert calls.count("hy-smi " + META) == 1 and calls.count("nvidia-smi --version") == 1
        assert calls.count("npu-smi info") == 2 and calls.count("hy-smi --showpids") == 2
        f = frames[-1]
        d = {x["id"]: x for x in f["devices"]}
        assert len(d) == 7 and d["NV:9"]["util_pct"] == 38 and d["NV:9"]["power_w"] is None
        assert d["NV:9"]["name"] == "GPU, B"
        assert d["HY:3"]["firmware"]["SMC"] == "00.04.06.00"
        assert f["stacks"]["hygon"]["toolkit"] == "25.04.2"
        assert f["stacks"]["hygon"]["hyhal"] == "2.3.4"
        assert f["stacks"]["nvidia"]["toolkit"] == "12.6.2"
        assert f["stacks"]["nvidia"]["cuda_max"] == "12.8"
        assert f["stacks"]["ascend"]["toolkit"] == "8.2.RC1"
        jobs = {p["pid"]: p for p in f["processes"]}
        per_card = {x["device"]: x["vram_mib"] for x in jobs[220002]["allocations"]}
        assert per_card == {"NV:2": 12164, "NV:9": 2048}
        assert jobs[240077]["vram_mib"] == 2048 + 512
        assert 4190000 not in jobs and any("UUID" in w for w in f["warnings"])
        print("OK mixed vendors, UUID join, version cache, shared PID, default interval")

        f, calls = run("--vendor", "nv", "--no-processes", "--count", "2", mode="old")
        assert all(s.startswith("nvidia-smi ") and "compute-apps" not in s for s in calls)
        assert calls.count("nvidia-smi " + FULL + CSV) == 1 and calls.count("nvidia-smi " + GPU + CSV) == 2
        assert not f[0]["processes"]
        f, calls = run("--vendor", "nv", "--count", "2", mode="old")
        assert calls.count("nvidia-smi " + APPS + CSV) == 1 and calls.count("nvidia-smi " + COMPAT + CSV) == 2
        assert f[1]["processes"][0]["vram_mib"] == 14212
        f, calls = run("--backend", "hy-smi", "--no-processes")
        assert not f[0]["processes"] and all(s.startswith("hy-smi ") and "showpids" not in s for s in calls)
        f, calls = run("--backend", "npu-smi", "--no-processes")
        assert not f[0]["processes"] and calls == ["npu-smi info"]
        f, calls = run("--demo")
        assert not calls
        f, calls = run("--replay", str(HERE / "tests/fixtures/nvidia.txt"))
        assert not calls
        print("OK backend isolation, old driver fallback, process suppression, offline modes")

        f, calls = run("--vendor", "nv,huawei", mode="broken")
        assert all(d["vendor"] == "nvidia" for d in f[0]["devices"])
        assert any("npu-smi" in message or "Ascend" in message for message in f[0]["warnings"])
        start = time.monotonic()
        f, calls = run("--vendor", "hy,nv", "--timeout", "600ms", mode="stuck")
        assert time.monotonic() - start < 2.5
        assert set(f[0]["stacks"]) == {"nvidia"}
        assert any("timed out" in w for w in f[0]["warnings"])
        descendant = int((path / "log.pid").read_text())
        proc = Path(f"/proc/{descendant}/stat")
        if proc.exists():
            assert proc.read_text().split(") ")[1].startswith("Z")
        run("--backend", "hy-smi", "--timeout", "500ms", mode="flood", success=False)
        print("OK failure isolation, bounded output, timeout with descendant")


if __name__ == "__main__":
    main()
