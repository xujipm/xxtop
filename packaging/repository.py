#!/usr/bin/env python3
"""Stage a public package tree, then index signed RPMs, DEBs and Linux wheels."""
import argparse
import gzip
import hashlib
import re
import shutil
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
ARCHES = {"amd64": "x86_64", "arm64": "aarch64"}


def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


def stage(root, packages):
    # Start from a fresh checkout of the previous public tree to retain older versions.
    for path in ("xxtop.list", "xxtop.repo", "key.asc", "index.html"):
        shutil.copyfile(HERE / path, root / path)
    shutil.copyfile(HERE.parent / "docs/images/hy-overview-zh.png", root / "overview.png")
    (root / ".nojekyll").touch()
    for file in packages.iterdir():
        if not file.is_file():
            continue
        match = re.fullmatch(r"xxtop-[0-9.]+-\d+\.(x86_64|aarch64)\.rpm", file.name)
        if match:
            folder = root / "yum" / match[1]
        elif re.fullmatch(r"xxtop_[0-9.]+-\d+_(amd64|arm64)\.deb", file.name):
            folder = root / "apt/pool/main/x/xxtop"
        elif re.fullmatch(r"xxtop-[0-9.]+-py3-none-linux_(x86_64|aarch64)\.whl", file.name):
            folder = root / "wheels"
        else:
            continue
        folder.mkdir(parents=True, exist_ok=True)
        dst = folder / file.name
        if dst.exists():
            raise FileExistsError(f"refusing to overwrite a published version: {dst}")
        shutil.copyfile(file, dst)


def apt(root):
    base = root / "apt"
    stable = base / "dists/stable"
    # Scan from the root of this archive: Filename entries must be relative.
    for arch in ARCHES:
        folder = stable / "main" / f"binary-{arch}"
        folder.mkdir(parents=True, exist_ok=True)
        raw = subprocess.check_output(["dpkg-scanpackages", "--multiversion", "--arch",
                                       arch, "pool", "/dev/null"], cwd=base)
        if not raw or any(a != arch for a in re.findall("^Architecture: (.+)$",
                                                        raw.decode(), re.M)):
            raise ValueError(f"bad APT package list for {arch}")
        (folder / "Packages").write_bytes(raw)
        (folder / "Packages.gz").write_bytes(gzip.compress(raw, mtime=0))
    for file in ("InRelease", "Release", "Release.gpg"):
        (stable / file).unlink(missing_ok=True)
    cmd = ["apt-ftparchive"]
    fields = dict(Origin="xxtop", Label="xxtop", Suite="stable", Codename="stable",
                  Architectures="amd64 arm64", Components="main",
                  Description="xxtop Linux packages")
    for k, v in fields.items():
        cmd.extend(["-o", f"APT::FTPArchive::Release::{k}={v}"])
    release = subprocess.check_output(cmd + ["release", "."], cwd=stable)
    # A client and the CDN can switch to a new Release at different times.
    # Preserve content-addressed indexes for both versions across deployments.
    for index in stable.glob("main/binary-*/Packages*"):
        data = index.read_bytes()
        for algo in ("SHA256", "SHA512"):
            dst = index.parent / "by-hash" / algo / hashlib.new(algo, data).hexdigest()
            dst.parent.mkdir(parents=True, exist_ok=True)
            dst.write_bytes(data)
    (stable / "Release").write_bytes(b"Acquire-By-Hash: yes\n" + release)


def rpm(root):
    for arch in ARCHES.values():
        folder = root / "yum" / arch
        if not list(folder.glob("*.rpm")):
            raise ValueError(f"no RPMs for {arch}")
        # Keep content-addressed files referenced by cached repomd.xml files.
        # Checkout timestamps cannot reliably order the previous generations.
        subprocess.run(["createrepo_c", "--no-database", "--checksum", "sha256",
                        "--retain-old-md", "1",
                        "--compress-type", "gz", "."], check=True, cwd=folder)
        (folder / "repodata/repomd.xml.asc").unlink(missing_ok=True)


def simple(root):
    project = root / "simple/xxtop"
    project.mkdir(exist_ok=True, parents=True)
    header = '<!doctype html><html lang="en"><head><meta charset="utf-8"><title>xxtop packages</title></head><body>\n'
    footer = "</body></html>\n"
    (root / "simple/index.html").write_text(
        header + '<a href="xxtop/">xxtop</a>\n' + footer, encoding="utf-8")
    links = []
    for p in sorted((root / "wheels").glob("*.whl")):
        if not re.fullmatch(r"xxtop-[0-9.]+-py3-none-linux_(x86_64|aarch64)\.whl", p.name):
            raise ValueError(p.name)
        links.append(f'<a href="../../wheels/{p.name}#sha256={digest(p)}">{p.name}</a><br>\n')
    if not links:
        raise ValueError("wheel directory is empty")
    (project / "index.html").write_text(header + "".join(links) + footer, encoding="utf-8")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=("stage", "index"))
    p.add_argument("root", type=Path, help="public tree only, never a keyring")
    p.add_argument("--packages", type=Path)
    args = p.parse_args()
    args.root.mkdir(parents=True, exist_ok=True)
    if args.action == "stage":
        if not args.packages:
            p.error("stage requires --packages")
        stage(args.root, args.packages)
    else:
        apt(args.root)
        rpm(args.root)
        simple(args.root)


if __name__ == "__main__":
    main()
