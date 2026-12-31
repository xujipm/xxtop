#!/usr/bin/env python3
"""Check the public package tree against the locally built release on Linux."""
import argparse
import gzip
import hashlib
import io
import re
import subprocess
import tarfile
import tempfile
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PUBLIC = ROOT / "packaging/key.asc"


def run(*args, data=None):
    return subprocess.check_output(args, input=data)


def check(ok, label):
    if not ok:
        raise ValueError(f"verification failed for {label}")


def verify(site, dist, tmp):
    version = re.search(r'(?m)^version = "(\d+\.\d+\.\d+)"$',
                        (ROOT / "Cargo.toml").read_text()).group(1)
    for name in ("key.asc", "xxtop.list", "xxtop.repo", "index.html"):
        check((site / name).read_bytes() == (PUBLIC.parent / name).read_bytes(), name)
    key = tmp / "public.gpg"
    db = tmp / "rpmdb"
    run("gpg", "--batch", "--dearmor", "-o", key, PUBLIC)
    run("rpm", "--dbpath", db, "--import", PUBLIC)
    release = site / "yum/xxtop-release-1-1.noarch.rpm"
    check(hashlib.sha256(release.read_bytes()).hexdigest() in (site / "index.html").read_text(), release)
    check(re.search(rb"RSA/SHA256 Signature.*: OK", run("rpm", "--dbpath", db, "-Kv", release)), release)
    check(not run("rpm", "--dbpath", db, "-qp", "--scripts", release).strip(), release)
    check(not run("rpm", "--dbpath", db, "-qp", "--triggers", release).strip(), release)
    expected = {"/etc/yum.repos.d/xxtop.repo": PUBLIC.parent / "xxtop.repo",
                "/etc/pki/rpm-gpg/RPM-GPG-KEY-xxtop": PUBLIC,
                "/usr/share/licenses/xxtop-release/LICENSE": ROOT / "LICENSE"}
    check(set(run("rpm", "--dbpath", db, "-qpl", release).decode().splitlines()) == set(expected), release)
    data = run("rpm2cpio", release)
    for name, source in expected.items():
        check(run("cpio", "--quiet", "-i", "--to-stdout", "." + name, data=data) == source.read_bytes(), name)
    stable = site / "apt/dists/stable"
    signed = run("gpgv", "--keyring", key, "--output", "-", stable / "InRelease")
    check(signed == (stable / "Release").read_bytes(), "InRelease")
    run("gpgv", "--keyring", key, stable / "Release.gpg", stable / "Release")
    links = (site / "simple/xxtop/index.html").read_text()
    for arch, platform in (("amd64", "x86_64"), ("arm64", "aarch64")):
        ref = (dist / f"xxtop-linux-{arch}").read_bytes()
        digest = hashlib.sha256(ref).hexdigest()
        check(f"{digest}  xxtop-linux-{arch}" in (dist / "SHA256SUMS").read_text().splitlines(), arch)

        index = stable / "main" / f"binary-{arch}" / "Packages"
        for item in (index, index.with_suffix(".gz")):
            contents = item.read_bytes()
            sha = hashlib.sha256(contents).hexdigest()
            check(f"{sha} {len(contents)} {item.relative_to(stable)}" in
                  " ".join(signed.decode().split()), item)
            if b"Acquire-By-Hash: yes" in signed:
                for algo in ("SHA256", "SHA512"):
                    name = hashlib.new(algo, contents).hexdigest()
                    check((index.parent / "by-hash" / algo / name).read_bytes() == contents, name)
        check(gzip.decompress(index.with_suffix(".gz").read_bytes()) == index.read_bytes(), index)
        deb = site / "apt/pool/main/x/xxtop" / f"xxtop_{version}-1_{arch}.deb"
        check(any(f"Filename: {deb.relative_to(site / 'apt')}\n" in entry and
                  f"SHA256: {hashlib.sha256(deb.read_bytes()).hexdigest()}\n" in entry
                  for entry in index.read_text().split("\n\n")), deb)
        with tarfile.open(fileobj=io.BytesIO(run("dpkg-deb", "--fsys-tarfile", deb))) as archive:
            check(archive.extractfile("./usr/bin/xxtop").read() == ref, deb)
            check(archive.extractfile("./usr/share/doc/xxtop/copyright").read().startswith(
                (ROOT / "LICENSE").read_bytes()), deb)
            check(gzip.decompress(archive.extractfile("./usr/share/man/man1/xxtop.1.gz").read()) ==
                  (ROOT / "docs/xxtop.1").read_bytes(), deb)
        with tarfile.open(fileobj=io.BytesIO(run("dpkg-deb", "--ctrl-tarfile", deb))) as archive:
            check({Path(m.name).name for m in archive if m.isfile()} == {"control"}, deb)

        repo = site / "yum" / platform
        metadata = repo / "repodata/repomd.xml"
        run("gpgv", "--keyring", key, str(metadata) + ".asc", metadata)
        rpm = repo / f"xxtop-{version}-1.{platform}.rpm"
        primary = ET.parse(metadata).find("{*}data[@type='primary']")
        href = primary.find("{*}location").get("href")
        check(re.fullmatch(r"repodata/[a-f0-9]+-primary\.xml\.gz", href), href)
        compressed = (repo / href).read_bytes()
        check(hashlib.sha256(compressed).hexdigest() == primary.findtext("{*}checksum"), href)
        packages = ET.fromstring(gzip.decompress(compressed))
        check(any(entry.find("{*}location").get("href") == rpm.name and
                  entry.findtext("{*}checksum") == hashlib.sha256(rpm.read_bytes()).hexdigest()
                  for entry in packages.findall("{*}package")), rpm)
        report = run("rpm", "--dbpath", db, "-Kv", rpm)
        check(re.search(rb"RSA/SHA256 Signature.*: OK", report), rpm)
        check(not run("rpm", "--dbpath", db, "-qp", "--scripts", rpm).strip(), rpm)
        data = run("rpm2cpio", rpm)
        check(run("cpio", "--quiet", "-i", "--to-stdout", "./usr/bin/xxtop", data=data) == ref, rpm)
        check(run("cpio", "--quiet", "-i", "--to-stdout", "./usr/share/licenses/xxtop/LICENSE",
                  data=data) == (ROOT / "LICENSE").read_bytes(), rpm)
        check(gzip.decompress(run("cpio", "--quiet", "-i", "--to-stdout",
                                  "./usr/share/man/man1/xxtop.1.gz", data=data)) ==
              (ROOT / "docs/xxtop.1").read_bytes(), rpm)

        wheel = site / "wheels" / f"xxtop-{version}-py3-none-linux_{platform}.whl"
        check(f"{wheel.name}#sha256={hashlib.sha256(wheel.read_bytes()).hexdigest()}" in links, wheel)
        with zipfile.ZipFile(wheel) as z:
            check(z.read(f"xxtop-{version}.dist-info/licenses/LICENSE") == (ROOT / "LICENSE").read_bytes(), wheel)
            script = f"xxtop-{version}.data/scripts/xxtop"
            check(z.read(script) == ref and (z.getinfo(script).external_attr >> 16) & 0o111, wheel)
        print(f"{arch} {version} DEB, RPM and wheel match {digest}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("site", type=Path)
    parser.add_argument("--dist", type=Path, default=ROOT / "dist")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        verify(args.site.resolve(), args.dist.resolve(), Path(tmp))
