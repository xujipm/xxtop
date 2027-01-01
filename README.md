# xxtop

**一眼看清哪个进程用了哪张卡，以及每张卡还剩多少资源。** 用 Rust 编写的终端监控工具，支持 Linux 海光 DCU、华为昇腾 NPU、NVIDIA 和 AMD GPU，以及实验性的 macOS Apple Silicon GPU 后端。默认每轮采集后等待 1 秒，普通用户即可运行。

[English](README.en.md) · [直连与 GH-Proxy 下载](https://xuji.me/xxtop/#binary) · [GitHub Releases](https://github.com/xujipm/xxtop/releases/latest) · [yum / apt / pip](https://xuji.me/xxtop/#yum) · [安装指南](docs/install.md) · [兼容性与测试](docs/compatibility.md)

![海光八卡演示，同一个 PID 在不同设备上分行显示。数据为模拟值。](docs/images/hy-overview-zh.png)

上图来自 `xxtop --demo --vendor hygon --sort pid --lang zh`，空格标记了 PID 24816。这个进程在 `HY:0` 和 `HY:1` 分别用了 **48640 MiB** 和 **46080 MiB**，合计 **94720 MiB**。选中其中一行，设备区会同时指示它用到的其他卡。

## 看总览

- **先看主机和卡。** 顶部按厂商分列显示版本和采集来源。设备表中绿色是计算利用率，蓝色是显存占比。显存达到 90% 变黄，达到 98% 变红。计算满载仍显示绿色。
- **再看趋势。** 两张图默认显示可见设备的平均计算利用率和总显存占比。按 `d` 后用方向键切换[单卡曲线](docs/images/focus-zh.png)，按 `i` 只看这张卡上的进程。按 `2` 可单独查看历史。
- **按窗口大小排版。** [80×24 窄屏](docs/images/hy-narrow-zh.png)保留卡号、PID 和显存明细。扩大窗口后自动增加曲线、时钟和进程列。按 `c` 收起曲线给进程腾出空间，`a` 恢复自动布局，`f` 展开更多设备信息。

## 在服务器上运行

直接运行 `xxtop` 即可自动识别本机设备。单厂商节点只显示检测到的设备和对应版本行。也可以限定厂商，跳过其他厂商工具。

```sh
xxtop
xxtop --vendor hygon       # 海光
xxtop --vendor ascend      # 昇腾，huawei 也可用
xxtop --vendor nvidia
xxtop --vendor amd
xxtop --doctor             # 核对数据来源、版本、编号、缺失指标
```

想在无卡机器上体验，运行 `xxtop --demo --vendor hygon --lang zh`。单独指定一个厂商会模拟它的八卡节点。`xxtop --demo` 展示四种采集格式的混合演示。实机采集失败时会提示原因，不会自动切换到演示数据。

## macOS（Apple Silicon 实验版）

**[下载 macOS ARM64 实验版 v0.3.0-alpha.2](https://github.com/xujipm/xxtop/releases/tag/v0.3.0-alpha.2)**。Linux 稳定版和 yum / apt / pip 源仍使用 v0.2.0。

从实验版附件下载二进制与 SHA256SUMS 到同一个目录，验证后安装：

```sh
shasum -a 256 -c SHA256SUMS
mkdir -p ~/.local/bin
install -m 755 xxtop-macos-arm64 ~/.local/bin/xxtop
~/.local/bin/xxtop --lang zh
```

也可从源码编译原生 ARM64 版本，无需 sudo 或安装 Linux GPU 驱动：

```sh
cargo build --release --locked
mkdir -p ~/.local/bin
install -m 755 target/release/xxtop ~/.local/bin/xxtop
xxtop --vendor apple
xxtop --doctor --lang zh
xxtop --no-processes --json
```

默认在 Apple Silicon Mac 上自动使用只读 AGX IORegistry 采集器。整机 CPU 使用率、GPU 使用率、GPU 在用内存、GPU 核心数、统一物理内存及可见 AGX 客户端 PID 可读取；GPU 内存总量指整机共享 RAM，而非独立显存或最大分配额，主机 RAM 使用量包含缓存。客户端可能空闲，进程 RSS 并非 GPU 内存。逐进程 GPU 内存/利用率、设备温度/功耗暂不可用，以 `--` 表示。AGX 属性不是稳定的公共 API，系统更新后需要重新验证。详见 [macOS 兼容性说明](docs/compatibility.md#macos-apple-silicon)。

## 安装

GitHub 访问慢时，打开[项目下载页](https://xuji.me/xxtop/#binary)即可复制自动选架构和校验的安装命令。也可按 `uname -m` 选择以下 v0.2.0 文件。

| Linux 文件 | 项目直连 | 第三方转发 |
| --- | --- | --- |
| x86_64 / amd64 | [直连下载](https://xuji.me/xxtop/releases/v0.2.0/xxtop-linux-amd64) | [GH-Proxy](https://gh-proxy.com/https://github.com/xujipm/xxtop/releases/download/v0.2.0/xxtop-linux-amd64) |
| aarch64 / arm64 | [直连下载](https://xuji.me/xxtop/releases/v0.2.0/xxtop-linux-arm64) | [GH-Proxy](https://gh-proxy.com/https://github.com/xujipm/xxtop/releases/download/v0.2.0/xxtop-linux-arm64) |
| 双架构离线包 | [直连下载](https://xuji.me/xxtop/releases/v0.2.0/xxtop-v0.2.0-linux-offline.tar.gz) | [GH-Proxy](https://gh-proxy.com/https://github.com/xujipm/xxtop/releases/download/v0.2.0/xxtop-v0.2.0-linux-offline.tar.gz) |

手动下载后先[校验签名和 SHA-256](docs/install.md#离线与单文件)。yum、apt、pip 的项目源支持域名直连，使用时无需加代理前缀。

| 方式 | 适用环境 |
| --- | --- |
| [x86_64 单文件](https://github.com/xujipm/xxtop/releases/latest/download/xxtop-linux-amd64) · [ARM64 单文件](https://github.com/xujipm/xxtop/releases/latest/download/xxtop-linux-arm64) | 无需安装 Rust、Python 或额外监控服务。按 `uname -m` 选择主机 CPU 架构。 |
| [yum / dnf](https://xuji.me/xxtop/#yum) | 首次配置项目源后可直接执行 `sudo yum install xxtop`。 |
| [apt](https://xuji.me/xxtop/#apt) | 添加项目公钥和源后运行 `sudo apt update && sudo apt install xxtop`。 |
| [pip 项目源](https://xuji.me/xxtop/#pip) | 在 Python 3 虚拟环境执行 `python3 -m pip install --upgrade --index-url https://xuji.me/xxtop/simple/ xxtop`。 |

### yum 首次安装

以下命令适用于首次添加项目源，或将旧配置包 `xxtop-release-1-1` 更新为直连版 `1-2`。已是 root 可省略 `sudo`。项目源需单独添加，更新配置包无需重装驱动。

```sh
curl -fSL https://xuji.me/xxtop/yum/xxtop-release-1-2.noarch.rpm -o xxtop-release.rpm &&
echo 'e39d3635ae24f644a49932880ce83ad60ef703527dec371dfc27b6c246dc05f8  xxtop-release.rpm' | sha256sum -c - &&
sudo rpm -Uvh ./xxtop-release.rpm &&
sudo yum --disablerepo='*' --enablerepo=xxtop install -y xxtop
```

安装后执行 `xxtop --version` 和 `xxtop --doctor`。之后用 `sudo yum update xxtop` 升级。详见[完整命令、签名校验和卸载](docs/install.md)。

## 进程表怎么读

| 列 | 含义 |
| --- | --- |
| 卡号 / 型号 | `HY:0` 表示海光卡，`NP:2.1` 表示昇腾 2 号 NPU 的 1 号芯片，`NV:0` 表示 NVIDIA 设备，`AMD:4` 对应 DRM card4。主界面标明 ID 来源。 |
| 进程 MiB | 这个 PID 在这一张卡上占用的显存。一个 PID 用多张卡会分行显示。 |
| 占容量 % | 本进程在这张卡上的显存除以该卡总容量。宽屏显示。 |
| 整卡已用 / 总量 | 包含其他进程及驱动自身的显存，单位 MiB。 |
| 整卡 % | 设备的计算利用率，昇腾按芯片显示。不能当成单个进程的计算占比。 |
| 温度 / 功耗 | 当前行对应设备的温度和功耗，单位 °C、W。 |
| CPU / RSS GiB / 运行时间 | 主机进程指标。RSS 以 GiB 显示。跨卡重复显示的 CPU 和 RSS 只应计算一次，用户汇总已去重。 |

`--` 表示没有可用读数。厂商只给跨卡总显存时，单卡列保留 `--`，按 `Enter` 查看合计。仅有卡数、没有卡号时会标为 `HY:?`。主机 CPU 和进程 CPU 需要两次采样计算增量。

**空格标记**将同一 PID 的所有卡行一起高亮。按 `v` 只看已标记的进程，再按一次恢复。标记只存在于当前会话中，进程消失时会移除。在 Linux 可读到启动时间时，即使 PID 被复用也不会沿用上一个进程的标记。

[进程详情](docs/images/hy-detail-zh.png) · [历史趋势](docs/images/history-zh.png) · [进程树](docs/images/tree-zh.png) · [系统与固件](docs/images/system-zh.png)

## 常用操作

```sh
xxtop -d HY:0,HY:3         # 只显示两张卡，合计按所选卡重算
xxtop --pid 24816          # 找到一个进程用的全部卡
xxtop --user train --sort util
xxtop --backend sysfs      # 海光和 AMD，仅使用内核文件，不启动厂商程序
xxtop --no-processes -i 5s # 减少采集频率，跳过进程专用查询
xxtop --once               # 输出单次文本快照
xxtop --prometheus         # Prometheus 文本输出，不监听端口
xxtop --json --count 30 > samples.ndjson
xxtop --replay samples.ndjson
```

| 快捷键 | 操作 |
| --- | --- |
| `1` / `2` / `3` / `4` / `5` | 总览、趋势、进程树、用户、系统。`Tab` 轮换。 |
| `↑` `↓` / `j` `k` / `PgUp` `PgDn` | 移动选择或翻页。支持滚轮、点击标签、设备和表头。 |
| `d` / `i` | 在设备和进程间切换焦点，筛选或取消筛选当前卡。 |
| `Enter` / `Esc` | 查看详情、按用户筛选、返回或逐层清除筛选。 |
| `Space` / `v` | 标记或取消标记整个 PID，只看标记。 |
| `s` 或 `F3` / `Ctrl+U` | 搜索 PID、用户、设备或命令，清空输入框。 |
| `o` 再按 `n u p g s c m t` | 依次对应卡号、用户、PID、进程显存、整卡利用率、CPU、RSS、时间。大写反序。 |
| `,` `.` / `/` | 切换排序列或反序。 |
| `←` `→` / `^` | 横向滚动命令或回到开头。 |
| `a` `c` `f` | 自动、紧凑、完整布局。窄窗口优先保留卡号、PID 和显存等关键列。 |
| `p` / `+` `-` | 暂停或恢复采样，调节 1 到 60 秒的采样间隔。 |
| `r` 或 `F5` / `?` / `q` | 重绘缓存、查看帮助、退出。 |

## 只读采集与验证范围

- 主界面显示主机内核、系统、卡型号、驱动，以及可读取的 DTK、hy-smi、HYHAL、CANN、npu-smi、CUDA、nvidia-smi 或 ROCm 版本。`5` 可看 PCI、VBIOS、固件和诊断信息。
- 不设置频率、功耗或风扇，不重置卡，不向作业发信号。查询命令参数固定且不经过 shell。仅对 xxtop 自己创建的超时或取消查询做清理。
- 使用普通用户运行即可。采集会消耗少量主机资源，厂商工具本身也可能访问驱动。海光和 AMD 可指定 `--backend sysfs` 避免调用厂商工具，代价是部分版本或进程数据可能缺失。
- 默认隐藏命令参数。`--args` 可能公开令牌和密码。分享快照前仍应脱敏主机名、用户名、PID 和设备标识。
- 已用公开报告、模拟管理工具、只读 Linux 文件树和伪终端验证。尚未在上述四种真实设备上完成带负载的性能验证。详见[字段来源、限制与测试办法](docs/compatibility.md)。

## 构建与许可

```sh
cargo build --release --locked
cargo test --locked
./target/release/xxtop --demo --vendor hygon
```

使用 [Rust](https://www.rust-lang.org/) 编写。[MIT](LICENSE) · [第三方许可](THIRD_PARTY_NOTICES.txt) · [打包说明](packaging/README.md)。从 [hcutop](https://github.com/xujipm/hcutop) 迁移时，可并行安装并直接回放其 `hcutop/v1` 快照。终端交互参考了 [nvitop](https://github.com/XuehaiPan/nvitop)。
