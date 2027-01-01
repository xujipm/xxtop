# 兼容性与数据来源

## 单机监控

在一台计算节点上启动 `xxtop` 即可。默认只展示本机成功读到的设备。同一集群有不同厂商的节点时，可在各节点使用相同的命令。程序没有集中采集服务，也不主动连接其他主机。只想查询一家厂商时，指定 `--vendor hygon`、`--vendor ascend`、`--vendor nvidia` 或 `--vendor amd`。

`xxtop --doctor` 列出当前使用的设备编号、指标来源、版本和告警。第一次启动没有设备可读时会打印错误。工具能读到部分设备时继续展示可用数据，并报告其他采集故障。界面中的 `--` 表示无法取得读数。只有显式使用 `--demo` 才会生成示例值，`--replay` 和 `--demo` 都不会启动厂商程序。

## 设备与进程

| 设备 | 主要来源 | 进程明细 | 限制 |
| --- | --- | --- | --- |
| 海光 DCU / HCU | DRM、hwmon、`hy-smi` 的 JSON 与文本报告 | KFD 的 PID、队列和各卡 VRAM，或 `hy-smi --showpids` | 驱动版本决定能否提供进程对应的卡号、单卡显存、型号和固件。支持范围见后文的样例。 |
| 华为昇腾 NPU | `npu-smi info` 的设备、芯片和进程表 | 根据 NPU ID、Chip ID、PID 关联 | `NP:2.1` 表示 2 号 NPU 上的 1 号芯片。利用率按 AI Core 读取。优先识别 HBM，适配使用 DDR 的报告，忽略 Hugepages 列。 |
| NVIDIA GPU | `nvidia-smi --query-gpu` CSV | `--query-compute-apps` 按 GPU UUID 关联，兼容 `used_gpu_memory` 和 `used_memory` | 主要覆盖计算进程。图形进程、MIG 实例和被权限隐藏的进程可能缺失。无法对应的 UUID 会触发告警。 |
| AMD GPU | amdgpu、DRM、hwmon | KFD 节点与进程显存计数 | 依赖内核导出相应文件和权限。仅图形负载可能没有 KFD 记录。无需安装 rocm-smi。 |

海光优先通过内核采集。动态指标不齐全时，自动模式会尝试 `hy-smi`。可用时还会查询并缓存型号、版本和固件。`--backend hy-smi` 强制使用海光工具，`--backend sysfs` 只读取海光和 AMD 的内核接口与本地版本信息。管理工具请安装在可信的绝对路径，可使用 `--hy-smi-path`、`--npu-smi-path` 或 `--nvidia-smi-path` 指定。

- `HY:0` 的数字来源可能是 hy-smi 或 DRM。主界面和系统页会标出编号来源。优先按 PCI 地址匹配，无法唯一匹配时保留原编号，避免将查询顺序当作设备映射。`AMD:4` 表示 DRM card4。容器内逻辑卡号和主机物理卡号可能不同。
- 进程表按“PID + 卡”分行。该行的进程显存占比为进程在本卡的 MiB 除以本卡容量。整卡利用率、温度、功耗和显存用量包含其他任务。只有跨卡合计时，按 `Enter` 查看总量，单卡显存保留 `--`。仅给卡数时会显示类似 `HY:?` 的标识。
- `-d HY:0,HY:2` 会按已知的单卡分配重算可见合计。快照 `processes[].allocations` 保存各卡分配，`vram_mib` 表示当前范围合计。过滤后已知的原始合计保存在 `all_cards_mib`。只知道总量时不会按卡数均分。
- 用户、CPU、RSS、运行时间和进程树由 Linux `/proc` 补充。进程 CPU 使用多核时可以超过 100%。容器 PID 空间、`hidepid`、进程退出和只读权限都可能造成字段缺失。默认仅展示命令名，`--args` 会使参数出现在界面和导出中。发布日志前请脱敏。
- 时间序列在内存中最多保留 300 次采样。真实节点从启动后开始积累。演示的历史曲线为模拟数据。

## 总览统计

设备区统计当前可见的卡。`Avg` 只对有读数的卡求平均，部分缺失时附上有效卡数和总卡数。`Peak` 是已知最高温度。显存占比按总用量除以总容量计算，功耗按卡求和。有设备缺少相应数值时合计显示 `--`。单卡仅有厂商上报的百分比时，仍可绘制该卡的百分比曲线。

曲线按采样先后排列，保留最近 300 个点。窄图合并相邻读数，缺测处断开。切换设备集合会清空整机曲线，仍在的设备保留各自历史。只有 `--demo` 预填模拟数据。`d` 切换单卡和总览，`i` 只筛选进程行。用 `-d` 限制设备后，整机曲线也按相应范围计算。

## 版本信息

主界面根据已检测到的厂商展示 Linux 内核、卡型号、驱动、工具和开发套件版本。窗口较窄时可按 `5` 展开系统与固件信息或执行 `xxtop --doctor`。版本查询在会话内缓存，安装新工具或更换驱动后重新启动即可。

| 厂商 | 版本来源举例 |
| --- | --- |
| 海光 | 内核模块、`hy-smi --version`、驱动与固件查询、DTK 和 HYHAL 安装信息。支持 `DTK_HOME`、`HYHAL_HOME`。 |
| 华为 | `npu-smi info`、Ascend 驱动和固件的 `version.info`、CANN 安装信息。支持 `ASCEND_HOME_PATH` 和 `ASCEND_TOOLKIT_HOME`。 |
| NVIDIA | 内核模块、`nvidia-smi` 的驱动、工具和 CUDA 支持版本，CUDA 安装目录的 `version.json` 或 `version.txt`。驱动支持的最高 CUDA 版本与已安装的 Toolkit 分开显示。 |
| AMD | amdgpu 内核模块、ROCm 的 `.info/version`。支持 `ROCM_PATH` 和 `ROCM_HOME`。 |

## 生产环境建议

xxtop 以当前用户只读查询。没有更改风扇、频率、功耗、驱动状态、设备重置或结束作业的功能。通过固定参数直接启动厂商命令。命令输出有大小限制，所有厂商每轮共享默认 5 秒的工具查询预算。超时或取消时只清理本次查询自己的进程组。各轮不重叠，默认在本轮采集完成 1 秒后开始下一轮。多个独立厂商可在同一轮并行查询。

内核能报告设备休眠状态时，采集器会跳过相应的传感器或管理工具。容器、旧驱动或不可见的电源状态会限制这一保护。读取传感器和运行厂商程序都有可能访问驱动，也会消耗 CPU 和内存。无法对所有硬件和故障状态保证零开销或绝不唤醒设备。

首次上线可先在一个空闲节点以普通用户运行下列命令，观察版本、编号和采集耗时，核对作业吞吐量和延迟后再推广。

```sh
xxtop --vendor hygon --backend sysfs --no-processes --doctor
xxtop --vendor hygon --backend sysfs --json --count 3 -i 5s
xxtop --vendor hygon --doctor
xxtop --vendor hygon --no-processes -i 5s
```

`--no-processes` 跳过独立进程查询、KFD 进程统计和每个 PID 的主机信息。部分厂商的总览命令本身就包含进程表，此时 xxtop 忽略对应内容。按 `p` 暂停，按 `r` 只重绘缓存。只有交互终端会进入备用屏幕。SSH 场景可用 `--no-mouse` 关闭鼠标捕获，用 `--lang en --ascii` 避开部分字体的字符宽度差异。

## 验证范围

0.2.0 已完成以下离线验证。公开报告用于核对格式，测试夹具使用模拟数据。尚未在这四类实际加速卡上进行带负载测试。

- 回放海光 K100_AI、虚拟设备、BW101、概览、组合报告、数组与多卡 JSON 等 9 份公开样例，核对卡号、版本和可用读数。回放公开昇腾 910B3 报告，检查芯片、温度、功耗和 HBM。
- 模拟管理工具，核对命令白名单、UUID 匹配、旧版字段、失败隔离、超时和子进程清理。回放 `hcutop/v1` 八卡快照，验证筛选与合计。
- Linux x86_64 和 aarch64 只读挂载，非特权用户运行。两种架构各完成 60 轮模拟八卡采样，另测 AMD、KFD、休眠保护和编号逆序。模拟环境耗时不能推算真实节点开销。
- 在 Linux 伪终端切换中英文页面、暂停、反复缩放并重绘，检查 `q`、Ctrl+C、SIGINT、SIGTERM、SIGHUP 退出后的终端恢复。无法捕获 SIGKILL 或强制断电。
- 总览回归覆盖 264 种终端尺寸，检查主界面的用卡关联、跨卡标记、缺失读数、单卡趋势、无色及 ASCII 显示。截图从 Linux 发布版的终端输出生成，均为演示模式。
- 使用系统调用跟踪检查模拟海光八卡的自动与 sysfs 路径。每种模式采集 5 轮，未观察到打开加速卡设备文件、写入文件或建立网络连接。模拟工具未连接真实驱动。

### 本地复现

```sh
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo build --release --locked
python3 scripts/probe_smoke.py target/release/xxtop
python3 scripts/terminal_smoke.py target/release/xxtop
```

最后一项可选安装 `pyte==0.8.2` 检查终端字符网格。模拟内核文件的测试需要 Docker 和对应的 Linux 二进制，构建方法见[打包说明](../packaging/README.md)。

```sh
python3 scripts/kernel_smoke.py dist/xxtop-linux-amd64 --platform linux/amd64 --samples 60
python3 scripts/kernel_smoke.py dist/xxtop-linux-arm64 --platform linux/arm64 --samples 60
```

### 公开资料与样例

- 海光 [开发者社区](https://developer.sourcefind.cn/document/74da671f-1b65-11f1-a4a0-0242ac150003?id=360c3472-1b67-11f1-a4a0-0242ac150003&version=74da671f-1b65-11f1-a4a0-0242ac150003)、[HYGON-AI/hcu-exporter](https://github.com/HYGON-AI/hcu-exporter)、[BW101 公开测试记录](https://github.com/Gun-GitHub/Markdown/blob/bb971dd9c405890aef9b94e4ff6e1d346b64ee1a/加速卡/海光/BW101-测试.md)、[gpuworks 夹具](https://github.com/flitai-io/gpuworks/tree/master/internal/agent/gpu/testdata)、[hy-smi-exporter 夹具](https://github.com/di-matrix-ai/hy-smi-exporter/tree/main/internal/hysmi/testdata)。
- 华为 [npu-smi 说明](https://www.hiascend.com/doc_center/source/zh/Atlas%20300I%20Duo%20Inference%20Card/Atlas%20300I%20Duo%20Inference%20Card/apn_016.html)、[昇腾 910B3 输出样例](https://github.com/vllm-project/vllm-ascend/issues/12113)。
- NVIDIA [System Management Interface](https://docs.nvidia.com/deploy/nvidia-smi/)，Linux [AMDGPU 传感器](https://kernel.org/doc/html/latest/gpu/amdgpu/thermal.html)和[驱动属性](https://docs.kernel.org/next/gpu/amdgpu/driver-misc.html)。
- 交互和同类项目参考 [nvitop](https://github.com/XuehaiPan/nvitop)、[hy-smi](https://github.com/rookie-J/hy-smi) 和 [hysmi-top](https://github.com/mcocdaa/hysmi-top)。

## macOS Apple Silicon

实验性原生 ARM64 后端，已在 macOS 27.3 / Apple M6 验证。无 sudo、无后台服务，无需访问 Linux 设备节点。只读取固定路径的系统命令。

- `ioreg -r -c IOAccelerator -l -w0 -d 1`：从单一 Apple AGX 设备读取型号、gpu-core-count、PerformanceStatistics 的 Device Utilization % 和 In use system memory（字节）。不把 Alloc system memory 或 driver 字段冒充在用值；缺失保持未知。
- `sysctl hw.memsize`：共享物理 RAM 总量。JSON 保留兼容字段 `vram_used_mib`、`vram_total_mib`，新增 `memory_scope: unified_system`。占比为 GPU 在用内存除以整机物理内存，非独立显存、可用量或 Metal 推荐工作集上限。CPU 与 GPU RAM 不能相加。
- `vm_stat` 以物理内存减 free/speculative 页估算主机占用（含可回收缓存，不等同于活动监视器的内存使用）；交换区与负载来自 sysctl。CPU 使用率由 sysinfo 的 Darwin 原生 CPU 计数器计算两次采样差值；采样间隔至少 200 ms，首次不显示虚假零值，后续复用前一次计数；不依赖进程统计。
- 默认另查 AGXDeviceUserClient creator PID，并用固定参数 ps 仅查询这些 PID。多连接按 PID 合并，名字不符不归因。客户端不一定正在执行 GPU 工作；RSS 和 CPU 是主机进程指标。GPU 逐 PID 内存和利用率未知，不从 RSS 推算。--no-processes 不查询客户端或进程。--args 目前不采集 Apple 进程完整命令行。
- 温度、功耗、时钟、驱动独立版本与 ANE 数据尚未接入，保持未知；未自动启用 powermetrics 或提升权限。
- Apple IORegistry 统计字段不是公开稳定 API；如系统版本变化导致读取失败，不回退到模拟数据。默认仅支持单个 AGX 设备，Intel Mac 不支持。
