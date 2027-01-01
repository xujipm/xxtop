# Building Linux packages

The [installation guide](../docs/install.md) covers end users. These instructions describe the release layout for maintainers. Source and signed package indexes live on separate branches, `main` and `gh-pages`.

## Static binaries

Use Rust 1.101.0 for the 0.2.0 build with the locked dependency graph. The repository config selects rust-lld for both musl targets. Use `scripts/build.sh` to map local source, build and Cargo registry paths to stable prefixes in the release executables.

```sh
rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
python3 scripts/notices.py --check
sh scripts/build.sh
```

This produces `dist/xxtop-linux-amd64`, `dist/xxtop-linux-arm64` and `dist/SHA256SUMS`. Run the [integration checks](../docs/compatibility.md) on both architectures. After changing dependencies, review the license selection and run `python3 scripts/notices.py` to refresh the notice file.

## Build and stage

Use a clean Linux environment with Python 3, dpkg-dev, apt-utils, rpm, rpm2cpio, cpio, createrepo-c and GnuPG. Use an empty staging directory or a clean checkout of the previous public package branch for upgrades. Only public files belong in that directory.

```sh
export SOURCE_DATE_EPOCH=$(git log -1 --format=%ct)
python3 packaging/build.py dist ../packages
python3 packaging/repository.py stage ../site --packages ../packages
```

`build.py` checks the ELF architecture and SHA-256 of each executable. It packages unchanged binary bytes for RPM, DEB and Linux-specific Python wheels. The wheels carry the executable in the scripts directory and have no Python dependencies. RPM and DEB also install the manual. Run the build twice with the same epoch and toolchain in separate empty directories and compare unsigned results.

## Trust and publication

1. Keep signing material outside the working tree and the public site. `key.asc` is the public key only. For a fork, supply your own key, repository URLs, contact information and pinned checksums.
2. `xxtop-release.spec` packages `xxtop.repo`, `key.asc` and the project `LICENSE` as a noarch RPM. Use `rpmbuild -bb` with these three files in its source directory. Sign that RPM once, put it under `yum/` and record its exact SHA-256 in the install page and documentation. Preserve the original signed bytes for future updates, or bump its release number and update the links.
3. Sign each new `yum/<arch>/*.rpm` with `rpmsign --addsign` before indexing. Then run `python3 packaging/repository.py index ../site`. This creates APT indexes including by-hash paths, yum metadata and a pip simple index with SHA-256 fragments.
4. With the dedicated signing key, produce ASCII armored SHA-256 detached signatures for each `yum/<arch>/repodata/repomd.xml` as `repomd.xml.asc`. Under `apt/dists/stable/`, clear-sign `Release` as `InRelease` and create a detached `Release.gpg`. Sign the release asset manifest `SHA256SUMS` separately.
5. Put the original public assets listed in the signed release manifest, `SHA256SUMS` and `SHA256SUMS.asc` under `../site/releases/v<VERSION>/`. Include `xxtop-key.asc` in the signed manifest. Keep the same bytes as GitHub Releases. Update the pinned version, download links and binary digests in the install page and docs. Keep the direct yum bootstrap in `yum/` separate from any older bootstrap in the immutable release.
6. Run `python3 packaging/verify.py ../site --dist dist` in a clean Linux environment. This verifies signatures and metadata against the public key, checks each mirrored asset and compares packaged executables against the original builds. Test install, upgrade and removal in disposable environments before distributing updates.
7. Publish only the verified static tree, including `.nojekyll`, at the root of `gh-pages`. Check the direct URLs at `https://xuji.me/xxtop/` and the third-party GH-Proxy URLs against the release checksums. Retain old packages and hashed metadata so in-flight clients can finish during a CDN update.

The project signing key fingerprint is `82FD 076A C41B 702E 52C4 0AB3 F87C D334 D648 C48D`. The build, indexing and verification scripts do not require a private key.

## Experimental macOS Apple Silicon artifact

On an arm64 Mac, run `scripts/build-macos.sh` from the tagged source tree. It maps build-machine paths to stable prefixes and produces `dist/macos/xxtop-macos-arm64` and `dist/macos/SHA256SUMS`. Verify with `python3 scripts/macos_smoke.py dist/macos/xxtop-macos-arm64` on physical Apple Silicon hardware; CI virtual machines need only run demo and unit tests. Publish as a prerelease; never overwrite the stable Linux / package repository artifacts.
