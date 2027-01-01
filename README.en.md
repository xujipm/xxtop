# xxtop

Find out which process uses each accelerator and how much memory is left on that card. A Rust terminal monitor for Hygon DCUs, Huawei Ascend NPUs, NVIDIA and AMD GPUs on Linux, with an experimental native Apple Silicon macOS backend.

[中文](README.md) · [Releases](https://github.com/xujipm/xxtop/releases/latest) · [Project package repositories](https://xuji.me/xxtop/) · [Manual](docs/xxtop.1) · [Compatibility](docs/compatibility.md)

![An eight-card Hygon demo, with a single PID selected on two cards.](docs/images/hy-overview-en.png)

The screenshot uses synthetic data from `xxtop --demo --vendor hygon --sort pid --lang en`. PID 24816 holds 48,640 MiB on `HY:0` and 46,080 MiB on `HY:1`. Select either row to highlight both cards. Press `Enter` to see the 94,720 MiB total and the allocation on each card.

### Reading the overview

Compute stays green at high utilization. VRAM turns amber at 90% and red at 98%. The two plots show mean utilization and total VRAM used as a fraction of total capacity. Press `d` and select a card to follow just that device, then `i` to isolate its processes. The process table reports host RSS in GiB.

On a small console the table takes priority over history. Enlarge the window for more columns and charts, press `c` for a compact list or `a` to restore automatic layout. Press `2` for detailed trends.

## Install

Choose one method. The Linux executables are statically linked. Select the download matching the host CPU, regardless of accelerator model. The project hosts its own package indexes on GitHub Pages.

If GitHub is slow, use the [direct downloads and third-party GH-Proxy links](https://xuji.me/xxtop/#binary) for v0.2.0. The standalone command tries the project domain first. It checks a pinned SHA-256 on both routes before installing. The yum, apt and pip project repositories use `xuji.me` directly. To switch a previous yum installation, upgrade the `xxtop-release` configuration package from 1-1 to [1-2](https://xuji.me/xxtop/#yum).

- **Standalone** — download [x86_64](https://github.com/xujipm/xxtop/releases/latest/download/xxtop-linux-amd64) or [aarch64](https://github.com/xujipm/xxtop/releases/latest/download/xxtop-linux-arm64), [checksums](https://github.com/xujipm/xxtop/releases/latest/download/SHA256SUMS), [signature](https://github.com/xujipm/xxtop/releases/latest/download/SHA256SUMS.asc) and [public key](https://github.com/xujipm/xxtop/releases/latest/download/xxtop-key.asc) from the same release. Verify as shown in the [installation guide](docs/install.md), then run `sudo install -Dm755 xxtop-linux-amd64 /usr/local/bin/xxtop` on x86_64. Use `xxtop-linux-arm64` on aarch64. For a personal install, use `$HOME/.local/bin/xxtop` and include that directory in `PATH`.
- **yum / dnf** — [add the signed repository](https://xuji.me/xxtop/#yum) once, then `sudo yum install xxtop`.
- **apt** — [install the scoped key and source list](https://xuji.me/xxtop/#apt), then `sudo apt update && sudo apt install xxtop`.
- **pip** — in a Linux Python 3 virtual environment, run `python3 -m pip install --upgrade --index-url https://xuji.me/xxtop/simple/ xxtop`.

Repository key fingerprint `82FD 076A C41B 702E 52C4 0AB3 F87C D334 D648 C48D`.

## Start

```sh
xxtop                           # interactive, auto-detect local devices
xxtop --doctor                  # inspect sources, versions, IDs and warnings
xxtop --vendor hygon            # restrict queries to a single vendor
xxtop --vendor ascend           # huawei is also accepted
xxtop --vendor nvidia
xxtop --vendor amd
xxtop --demo --vendor hygon     # offline eight-card demo
xxtop --demo                    # synthetic mixed-vendor example
xxtop -d HY:0,HY:3              # filter by device
xxtop --pid 24816 --sort util
xxtop --no-processes -i 5s
xxtop --once                    # plain text, also the default in a pipe
xxtop --prometheus              # one scrape, no HTTP server
xxtop --json --count 30 > frames.ndjson
xxtop --replay frames.ndjson
```

Each process row describes a PID **on one card**. `PID MiB` is the process allocation, `SHARE%` its fraction of card capacity, and `CARD%` the utilization of the entire card or chip. The card totals include other jobs and driver allocations. A missing value appears as `--`. When the source supplies only an aggregate, open the process details for its total. The user view counts host CPU and RSS once per PID.

| Key | Action |
| --- | --- |
| `1` to `5`, `Tab` | Overview, history, process tree, users, system |
| Arrows, `j` / `k`, `PgUp` / `PgDn` | Navigate cards and processes |
| `d`, `i` | Switch focus, toggle a device filter |
| `Enter`, `Esc` | Inspect the selection, return or clear a filter |
| `Space`, `v` | Mark all rows for a PID, show marked processes only |
| `s`, `Ctrl+U` | Search, clear the input |
| `o`, `,` / `.`, `/` | Pick a sort key, cycle fields, reverse order |
| `p`, `+` / `-` | Pause sampling, adjust the interval |
| `a`, `c`, `f` | Automatic, compact, full layout |
| `r`, `?`, `q` | Redraw, help, quit |

## Data sources and limits

- Hygon uses DRM / hwmon / KFD and read-only `hy-smi` queries. AMD uses the kernel interfaces. Use `--backend sysfs` to disable vendor tool execution for these devices. ID namespaces can differ. Check the system view before using a card number elsewhere.
- Ascend uses `npu-smi info` and identifies each NPU and chip separately. NVIDIA uses `nvidia-smi` queries and joins compute processes by GPU UUID. Unsupported MIG identifiers and inaccessible processes may be missing.
- Version fields depend on files and commands available to the current user. The kernel, model, driver and available toolkit and management tool versions appear in the main view. Use `5` for firmware, bus IDs and diagnostic details.
- Sampling is serial across frames with a one-second delay by default. No device configuration, resets, workload signals or background service. Vendor tools can interact with drivers. Sampling consumes some host resources. Use `--no-processes` and a longer interval to reduce work.
- Command arguments are hidden unless `--args` is set. Review exports for sensitive identifiers before sharing. Live failures never enable synthetic data.
- Tested with public reports, synthetic vendor commands, read-only Linux fixtures and pseudo-terminals. Live hardware validation under load is pending.

## Source

```sh
cargo build --release --locked
cargo test --locked
./target/release/xxtop --demo --vendor hygon
```

[MIT](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.txt) · [Packaging](packaging/README.md). Keyboard interactions draw inspiration from [nvitop](https://github.com/XuehaiPan/nvitop). The replay reader accepts [hcutop](https://github.com/xujipm/hcutop) snapshots.

### Apple Silicon (experimental)

Download the [macOS arm64 prerelease](https://github.com/xujipm/xxtop/releases/tag/v0.3.0-alpha.2), verify its SHA256SUMS, and install the binary to a directory on PATH. Alternatively build from source with `cargo build --release --locked`, then run `xxtop --vendor apple`. Linux stable packages remain at v0.2.0. See [macOS collection and limitations](docs/compatibility.md#macos-apple-silicon).
