#!/usr/bin/env python3
"""Exercise DRM, hwmon, KFD and runtime-PM guards with a fake /sys in Docker."""
import argparse
import json
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


def prepare(root):
    def put(path, value):
        f = root / "sys" / path
        f.parent.mkdir(exist_ok=True, parents=True)
        f.write_text(str(value) + "\n")
        f.chmod(0o644)

    put("class/drm/card0/device/uevent", "DRIVER=ast")
    put("module/hydcu/version", "6.3.31-V1.5.3")
    inventory = []
    for i in range(9):
        amd = i == 8
        bus = 0x15 + 8 * i
        driver = "amdgpu" if amd else "hydcu"
        bdf = f"0000:{bus:02x}:00.0"
        dev = f"class/drm/card{i + 1}/device/"
        put(dev + "uevent", f"DRIVER={driver}\nPCI_SLOT_NAME={bdf}")
        put(dev + "vendor", "0x1002" if amd else "0x1d94")
        put(dev + "product_name", "Instinct MI300X" if amd else "BW101")
        put(dev + "power/runtime_status", "active")
        put(dev + "gpu_busy_percent", 10 + 10 * i)
        put(dev + "mem_info_vram_used", (i + 1) * 2**30)
        put(dev + "mem_info_vram_total", (3 if amd else 1) * 2**36)
        hw = dev + "hwmon/hwmon1/"
        for name, value in {"temp1_label": "junction", "temp1_input": 61000, "temp2_label": "edge",
                            "temp2_input": 41000 + 1000 * i, "power1_input": 81000000 + i * 1000000,
                            "power1_cap": 350000000, "freq1_input": 1500000000}.items():
            put(hw + name, value)
        gpu = 70127 + i * 11
        node = f"class/kfd/kfd/topology/nodes/{i + 1}/"
        put(node + "gpu_id", gpu)
        put(node + "properties", f"domain 0\nlocation_id {bus << 8}\ndrm_render_minor {128 + i}")
        put(f"class/kfd/kfd/proc/1/vram_{gpu}", 2**28 if i == 0 else 2**29)
        put(f"class/kfd/kfd/proc/1/queues/{i}/gpuid", gpu)
        if not amd:
            # Deliberately reversed tool IDs, non-contiguous from the BMC.
            inventory.append(f"HCU[{7 - i}] : PCI Bus: {bdf}")
            inventory.append(f"HCU[{7 - i}] : VBIOS version: 1.2.{i}")
    tool = root / "hy-smi"
    tool.write_text("""#!/bin/sh
case "$*" in
  "--version") echo "Version 1.19.0" ;;
  "--showbus --showproductname --showdriverversion --showvbios --showfwinfo")
    printf '%s\\n' '""" + "\n".join(inventory) + """'
    ;;
  *) exit 88 ;;
esac
""")
    tool.chmod(0o755)
    for p in [root, *root.rglob("*")]:
        if p.is_dir():
            p.chmod(0o755)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("binary", type=Path)
    ap.add_argument("--platform", default="linux/amd64")
    ap.add_argument("--image", default="python:3.13-slim-bookworm")
    ap.add_argument("--samples", type=int, default=3)
    args = ap.parse_args()
    with tempfile.TemporaryDirectory(prefix="xxtop-kernel-") as tmp:
        root = Path(tmp)
        prepare(root)

        def run(*flags, count=1):
            cmd = ["docker", "run", "--rm", "--network", "none", "--read-only",
                   "--security-opt", "no-new-privileges", "--user", "65534:65534",
                   "--platform", args.platform, "--cap-drop", "ALL", "--pids-limit", "48",
                   "-v", f"{root / 'sys'}:/sys:ro", "-v", f"{args.binary.resolve()}:/xxtop:ro",
                   "-v", f"{root / 'hy-smi'}:/stub/hy-smi:ro", args.image,
                   "/xxtop", "--json", "--count", str(count), "--hy-smi-path", "/stub/hy-smi", *flags]
            start = time.monotonic()
            raw = subprocess.check_output(cmd, timeout=count * 6 + 20, text=True)
            frames = list(map(json.loads, raw.splitlines()))
            assert len(frames) == count and time.monotonic() - start >= count - 1
            return frames

        frames = run("--vendor", "hy", count=args.samples)
        for f in frames:
            assert not f["warnings"] and len(f["devices"]) == 8
            s = f["stacks"]["hygon"]
            assert (s["source"], s["id_space"], s["process_source"]) == ("sysfs", "hy-smi", "KFD")
            assert s["driver"] == "6.3.31-V1.5.3" and s["tool_version"] == "1.19.0"
            assert f["host"]["kernel"] and f["host"]["os"]
            job, = f["processes"]
            assert (job["pid"], job["uid"], job["vram_mib"]) == (1, 65534, 3840)
            assert all(row["has_queue"] for row in job["allocations"]) and "command" not in job
            per_card = {a["device"]: a["vram_mib"] for a in job["allocations"]}
            for i, d in enumerate(f["devices"]):
                assert d["id"] == f"HY:{i}" and d["vbios_version"] == f"1.2.{7 - i}"
                assert d["util_pct"] == (8 - i) * 10 and d["temp_c"] == 48 - i and d["junction_c"] == 61
                assert d["sclk_mhz"] == 1500 and d["power_w"] == 88 - i
                assert per_card[d["id"]] == (256 if i == 7 else 512)
        times = [x["sample_ms"] for x in frames]
        print(f"OK {args.platform} {len(frames)} samples, median {statistics.median(times)} ms, max {max(times)} ms")
        f, = run("--backend", "sysfs")
        assert len(f["devices"]) == 9 and f["devices"][8]["id"] == "AMD:9"
        assert f["processes"][0]["vram_mib"] == 4352 and f["stacks"]["hygon"]["tool_version"] == ""
        f, = run("--vendor", "amd", "--no-processes")
        assert len(f["devices"]) == 1 and not f["processes"]
        assert f["devices"][0]["vram_total_mib"] == 196608
        (root / "sys/class/drm/card1/device/power/runtime_status").write_text("suspended\n")
        f, = run("--vendor", "hy")
        assert f["stacks"]["hygon"]["tool_version"] == ""
        assert f["stacks"]["hygon"]["id_space"] == "drm"
        d = f["devices"][0]
        assert d["runtime_status"] == "suspended" and d["power_w"] is None and d["util_pct"] is None
        assert f["devices"][1]["util_pct"] == 20 and f["warnings"]
        print("OK PM guard, AMD, KFD and DRM mapping, non-root read-only mounts")


if __name__ == "__main__":
    main()
