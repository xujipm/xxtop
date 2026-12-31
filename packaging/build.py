#!/usr/bin/env python3
"""Package the checked, static release binaries without modifying their bytes."""
import argparse
import base64
import csv
import gzip
import hashlib
import io
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time
import zipfile

ROOT = Path(__file__).resolve().parents[1]
PROJECT = "https://github.com/xujipm/xxtop"
SUMMARY = "Read-only terminal monitor for GPUs, DCUs and NPUs"
CONTACT = "xxtop maintainers <3202911+xujipm@users.noreply.github.com>"
NOTICES = ROOT / "THIRD_PARTY_NOTICES.txt"
LICENSE = ROOT / "LICENSE"
MAN = ROOT / "docs/xxtop.1"
SPDX = "MIT AND Apache-2.0 AND Zlib AND Unicode-3.0"
ARCHES = {"amd64": (62, "x86_64"), "arm64": (183, "aarch64")}


def copy(src, dst, mode):
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dst)
    dst.chmod(mode)


def deb(binary, target, arch, version):
    with tempfile.TemporaryDirectory() as tmp:
        pkg = Path(tmp) / "pkg"
        copy(binary, pkg / "usr/bin/xxtop", 0o755)
        copyright_file = pkg / "usr/share/doc/xxtop/copyright"
        copyright_file.parent.mkdir(parents=True)
        copyright_file.write_bytes(LICENSE.read_bytes() + b"\n" + NOTICES.read_bytes())
        manual = pkg / "usr/share/man/man1/xxtop.1.gz"
        manual.parent.mkdir(parents=True)
        manual.write_bytes(gzip.compress(MAN.read_bytes(), mtime=0))
        size = sum((p.stat().st_size + 1023) // 1024 for p in pkg.rglob("*") if p.is_file())
        (pkg / "DEBIAN").mkdir()
        (pkg / "DEBIAN/control").write_text(f"""Package: xxtop
Version: {version}-1
Architecture: {arch}
Section: admin
Priority: optional
Maintainer: {CONTACT}
Installed-Size: {size}
Homepage: {PROJECT}
Description: {SUMMARY}
 Interactive card and process views, resource history and offline replay.
 No daemon, device management operations or bundled hardware driver.
""", encoding="utf-8")
        path = target / f"xxtop_{version}-1_{arch}.deb"
        subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "-z6",
                        "--build", pkg, path], check=True)


def rpm(binary, target, arch, version):
    with tempfile.TemporaryDirectory() as tmp:
        top = Path(tmp)
        copy(binary, top / "SOURCES/xxtop", 0o755)
        copy(NOTICES, top / "SOURCES/THIRD-PARTY-NOTICES", 0o644)
        copy(LICENSE, top / "SOURCES/LICENSE", 0o644)
        (top / "SOURCES/xxtop.1.gz").write_bytes(gzip.compress(MAN.read_bytes(), mtime=0))
        spec = top / "xxtop.spec"
        spec.write_text(f"""%global debug_package %{{nil}}
%global __os_install_post %{{nil}}
%global _build_id_links none
%global _binary_payload w6.xzdio
Name: xxtop
Version: {version}
Release: 1
Summary: {SUMMARY}
URL: {PROJECT}
License: {SPDX}
Source0: xxtop
Source1: THIRD-PARTY-NOTICES
Source2: LICENSE
Source3: xxtop.1.gz
AutoReqProv: no

%description
Interactive card and process views, resource history and offline replay.
No daemon, device management operations or bundled hardware driver.

%install
install -Dm755 %{{SOURCE0}} %{{buildroot}}/usr/bin/xxtop
install -Dm644 %{{SOURCE1}} %{{buildroot}}/usr/share/licenses/xxtop/THIRD-PARTY-NOTICES
install -Dm644 %{{SOURCE2}} %{{buildroot}}/usr/share/licenses/xxtop/LICENSE
install -Dm644 %{{SOURCE3}} %{{buildroot}}/usr/share/man/man1/xxtop.1.gz

%files
/usr/bin/xxtop
%license /usr/share/licenses/xxtop
/usr/share/man/man1/xxtop.1.gz
""", encoding="utf-8")
        subprocess.run(["rpmbuild", "-bb", "--quiet", "--target", arch,
                        "--define", f"_topdir {top}", "--define", f"_tmppath {top}",
                        "--define", "_buildhost xxtop",
                        "--define", "use_source_date_epoch_as_buildtime 1",
                        "--define", "clamp_mtime_to_source_date_epoch 1", spec], check=True)
        path, = (top / "RPMS" / arch).glob("*.rpm")
        copy(path, target / path.name, 0o644)


def wheel(binary, target, arch, version):
    # pip moves .data/scripts into the environment's bin directory. Keeping
    # the ELF there avoids a Python wrapper and preserves signals and the TTY.
    tag = f"py3-none-linux_{arch}"
    dist = f"xxtop-{version}"
    info = dist + ".dist-info"
    files = {
        f"{dist}.data/scripts/xxtop": binary.read_bytes(),
        f"{info}/METADATA": (f"Metadata-Version: 2.4\nName: xxtop\nVersion: {version}\n"
            f"Summary: {SUMMARY}\nHome-page: {PROJECT}\nRequires-Python: >=3\n"
            f"License-Expression: {SPDX}\nLicense-File: LICENSE\nLicense-File: THIRD-PARTY-NOTICES\n\n"
            f"Static Linux executable for Hygon, Huawei Ascend, NVIDIA and AMD. See {PROJECT} for usage.\n").encode(),
        f"{info}/WHEEL": (f"Wheel-Version: 1.0\nGenerator: xxtop\n"
            f"Root-Is-Purelib: false\nTag: {tag}\n").encode(),
        f"{info}/licenses/LICENSE": LICENSE.read_bytes(),
        f"{info}/licenses/THIRD-PARTY-NOTICES": NOTICES.read_bytes(),
    }
    records = io.StringIO(newline="")
    writer = csv.writer(records, lineterminator="\n")
    for name, data in files.items():
        digest = base64.urlsafe_b64encode(hashlib.sha256(data).digest()).rstrip(b"=").decode()
        writer.writerow([name, "sha256=" + digest, len(data)])
    writer.writerow([f"{info}/RECORD", "", ""])
    files[f"{info}/RECORD"] = records.getvalue().encode()
    stamp = time.gmtime(int(os.environ["SOURCE_DATE_EPOCH"]))[:6]
    with zipfile.ZipFile(target / f"{dist}-{tag}.whl", "w") as z:
        for name, data in files.items():
            member = zipfile.ZipInfo(name, stamp)
            member.create_system = 3
            member.external_attr = (0o100755 if ".data/scripts/" in name else 0o100644) << 16
            z.writestr(member, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source", type=Path, help="directory containing both binaries and SHA256SUMS")
    p.add_argument("dest", type=Path, help="empty output directory")
    args = p.parse_args()
    if "SOURCE_DATE_EPOCH" not in os.environ:
        p.error("set SOURCE_DATE_EPOCH to the source revision's Unix timestamp")
    version = re.search(r'(?m)^version = "(\d+\.\d+\.\d+)"$',
                        (ROOT / "Cargo.toml").read_text()).group(1)
    if args.dest.exists() and any(args.dest.iterdir()):
        p.error("dest must be empty")
    args.dest.mkdir(exist_ok=True, parents=True)
    sums = (args.source / "SHA256SUMS").read_text().splitlines()
    for arch, (machine, platform) in ARCHES.items():
        binary = args.source / f"xxtop-linux-{arch}"
        raw = binary.read_bytes()
        if (raw[:6] != b"\x7fELF\x02\x01" or int.from_bytes(raw[18:20], "little") != machine or
                f"{hashlib.sha256(raw).hexdigest()}  {binary.name}" not in sums):
            p.error(f"ELF architecture or checksum mismatch for {binary.name}")
        deb(binary, args.dest, arch, version)
        rpm(binary, args.dest, platform, version)
        wheel(binary, args.dest, platform, version)


if __name__ == "__main__":
    main()
