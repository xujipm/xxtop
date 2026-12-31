# 安装与升级

[xxtop](../README.md) 为 Linux 提供 x86_64 和 aarch64 两种静态程序。根据 `uname -m` 选择服务器 CPU 架构。显卡厂商不影响安装包选择。程序可与 `hcutop` 并存，项目自建的 [yum、apt、pip 源](https://xuji.me/xxtop/) 由 GitHub Pages 托管，未纳入各发行版默认源或公共 PyPI。任选一种安装方式即可。

安装到系统目录需要管理员权限。使用 root 时可省略 `sudo`，平时建议以运行作业的普通用户启动监控。程序不安装显卡驱动、运行时或后台服务。

## GitHub 访问慢时

优先使用[项目直连](https://xuji.me/xxtop/#binary)。`xuji.me` 是项目的 GitHub Pages 自定义域名，直接请求该域名可跳过 `github.io` 入口。能否稳定连接取决于服务器的出口网络。内网不允许访问外部站点时，可在其他机器下载[双架构离线包](https://xuji.me/xxtop/releases/v0.2.0/xxtop-v0.2.0-linux-offline.tar.gz)，校验后再传入。

### 单文件安装，自动切换线路

下方命令固定安装 v0.2.0。优先走项目直连，下载或校验失败时改用 [GH-Proxy](https://gh-proxy.com/) 转发同一个公开附件。两条线路都校验失败时会停止安装。使用 root 时安装到 `/usr/local/bin`，普通用户安装到 `~/.local/bin`。已经通过 yum、apt 或 pip 安装的机器请继续用相应的包管理器，以免同名命令互相覆盖。

```sh
(
  set -eu
  case "$(uname -m)" in
    x86_64)  arch=amd64; sha=6487064cdf86522d63953977965e5a17af903810e6ddf039a9f72abcb3b2ed29 ;;
    aarch64|arm64) arch=arm64; sha=4126e36c190504fb53e26b3d0c025710fd59e090a99e8647113672deccb8acc1 ;;
    *) echo '仅支持 Linux x86_64 和 ARM64' >&2; exit 1 ;;
  esac
  test "$(uname -s)" = Linux || { echo '请在 Linux 服务器上运行' >&2; exit 1; }
  tmp=$(mktemp)
  trap 'rm -f "$tmp"' EXIT
  fetch_xxtop() {
    curl -q -fSL --proto '=https' --connect-timeout 8 --max-time 120 \
      "$1/xxtop-linux-$arch" -o "$tmp" &&
    printf '%s  %s\n' "$sha" "$tmp" | sha256sum -c -
  }
  fetch_xxtop https://xuji.me/xxtop/releases/v0.2.0 ||
    fetch_xxtop https://gh-proxy.com/https://github.com/xujipm/xxtop/releases/download/v0.2.0 ||
    exit 1
  if [ "$(id -u)" = 0 ]; then bin=/usr/local/bin; else bin="$HOME/.local/bin"; fi
  install -Dm755 "$tmp" "$bin/xxtop"
  "$bin/xxtop" --version
  echo "运行 $bin/xxtop"
)
```

### 手动使用 GH-Proxy

在完整的 GitHub Release 附件 URL 前加 `https://gh-proxy.com/`，保留原来的 `https://`。用固定版本号保证附件和校验文件属于同一版。以下命令下载 x86_64 程序并比对已知 SHA-256。

```sh
curl -fSL https://gh-proxy.com/https://github.com/xujipm/xxtop/releases/download/v0.2.0/xxtop-linux-amd64 -o xxtop-linux-amd64 &&
echo '6487064cdf86522d63953977965e5a17af903810e6ddf039a9f72abcb3b2ed29  xxtop-linux-amd64' | sha256sum -c -
```

其他附件可用相同前缀，详见[下载表](../README.md#安装)。转发服务由第三方运营，请只转发公开文件，不要携带令牌、Cookie 或私有仓库凭据。可从项目域名获取[校验清单](https://xuji.me/xxtop/releases/v0.2.0/SHA256SUMS)、[签名](https://xuji.me/xxtop/releases/v0.2.0/SHA256SUMS.asc)与[公钥](https://xuji.me/xxtop/releases/v0.2.0/xxtop-key.asc)，按下方[离线校验](#离线与单文件)操作。yum、apt 和 pip 的源地址直接使用 `xuji.me`，无需套用代理前缀。

## yum 与 dnf

首次安装先配置 xxtop 源。配置包包含仓库定义和公钥，首次导入前请核对下载文件的 SHA-256。配置包可能在导入公钥前提示 `NOKEY`。项目源已启用软件包及元数据签名校验，安装时请核对下方公钥指纹。

```sh
curl -fSL https://xuji.me/xxtop/yum/xxtop-release-1-2.noarch.rpm -o xxtop-release.rpm &&
echo 'e39d3635ae24f644a49932880ce83ad60ef703527dec371dfc27b6c246dc05f8  xxtop-release.rpm' | sha256sum -c - &&
sudo rpm -Uvh ./xxtop-release.rpm &&
sudo yum --disablerepo='*' --enablerepo=xxtop install -y xxtop
```

可以将 `yum` 换成 `dnf`。上述命令也可将旧配置包 `xxtop-release-1-1` 升级为直连版 `1-2`。旧版 Release 附带的 `1-1` 仍指向 `github.io`。如果修改过配置，RPM 会保留原文件，请对照 `/etc/yum.repos.d/xxtop.repo.rpmnew` 检查 `baseurl=https://xuji.me/xxtop/yum/$basearch/`，保留签名和 TLS 校验。

后续执行 `sudo yum update xxtop`。如遇 `No match for argument: xxtop`，先确认当前机器已添加源，且能访问 `xuji.me`。

```sh
rpm -q xxtop-release
yum repolist --enabled | grep -i xxtop
sudo yum --disablerepo='*' --enablerepo=xxtop clean metadata
sudo yum --disablerepo='*' --enablerepo=xxtop makecache
yum --disablerepo='*' --enablerepo=xxtop list xxtop
```

卸载程序和源配置可执行 `sudo yum remove xxtop xxtop-release`。

## Debian 与 Ubuntu

公钥只授予 xxtop 源。下载、校验并安装后再更新索引。

```sh
curl -fSL https://xuji.me/xxtop/key.asc -o xxtop.asc &&
echo 'b7d2703f929ef5a95fe885f6ae2d740f4d417f9cbaa642c12c0b5cd49757db11  xxtop.asc' | sha256sum -c - &&
sudo install -Dm644 xxtop.asc /etc/apt/keyrings/xxtop.asc &&
echo 'deb [arch=amd64,arm64 signed-by=/etc/apt/keyrings/xxtop.asc] https://xuji.me/xxtop/apt stable main' | sudo tee /etc/apt/sources.list.d/xxtop.list &&
sudo apt update &&
sudo apt install xxtop
```

升级可执行 `sudo apt update && sudo apt install --only-upgrade xxtop`。卸载和移除源配置如下。

```sh
sudo apt purge xxtop
sudo rm -f /etc/apt/sources.list.d/xxtop.list /etc/apt/keyrings/xxtop.asc
sudo apt update
```

## pip 项目源

使用 Linux Python 3 虚拟环境。wheel 仅分发对应架构的 Rust 程序，无额外 Python 依赖。将源地址限定在本次命令，避免影响其他包。

```sh
python3 -m venv "$HOME/.venvs/xxtop"
. "$HOME/.venvs/xxtop/bin/activate"
python3 -m pip install --upgrade --index-url https://xuji.me/xxtop/simple/ xxtop
xxtop --version
```

新终端可执行 `"$HOME/.venvs/xxtop/bin/xxtop"`，也可以重新激活环境。升级时再执行上述 `pip install` 命令。卸载使用相同环境的 `python3 -m pip uninstall xxtop`。

## 离线与单文件

从[项目下载页](https://xuji.me/xxtop/#binary)或 [GitHub Releases](https://github.com/xujipm/xxtop/releases/latest) 获取以下文件，用 U 盘或可信传输方式带到服务器。

- `xxtop-linux-amd64` 对应 `x86_64`，`xxtop-linux-arm64` 对应 `aarch64`。也可选包含两者、许可证和手册的 `xxtop-v0.2.0-linux-offline.tar.gz`。
- 同一个发布版本的 `SHA256SUMS`、`SHA256SUMS.asc`、`xxtop-key.asc`。公钥指纹为 `82FD 076A C41B 702E 52C4 0AB3 F87C D334 D648 C48D`。

在下载目录中校验公钥和签名。以下命令使用 GnuPG，临时公钥环不写入个人信任库。

```sh
(
  set -eu
  echo 'b7d2703f929ef5a95fe885f6ae2d740f4d417f9cbaa642c12c0b5cd49757db11  xxtop-key.asc' | sha256sum -c -
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  gpg --batch --dearmor -o "$tmp/repo.gpg" xxtop-key.asc
  gpgv --keyring "$tmp/repo.gpg" SHA256SUMS.asc SHA256SUMS
  sha256sum --ignore-missing -c SHA256SUMS
)
```

确认所选程序或压缩包已显示 `OK`。下载离线包时先运行以下命令，下载单文件时跳过。

```sh
tar -xzf xxtop-v0.2.0-linux-offline.tar.gz &&
cd xxtop-v0.2.0-linux-offline &&
sha256sum -c SHA256SUMS
```

安装到个人目录。系统级安装可用 `sudo install -Dm755 "$bin" /usr/local/bin/xxtop`。

```sh
case "$(uname -m)" in
  x86_64) bin=xxtop-linux-amd64 ;;
  aarch64|arm64) bin=xxtop-linux-arm64 ;;
  *) echo "Unsupported CPU architecture" >&2; bin= ;;
esac
test -n "$bin" && install -Dm755 "$bin" "$HOME/.local/bin/xxtop"
export PATH="$HOME/.local/bin:$PATH"
xxtop --version
```

如果 `./xxtop` 能运行，直接输入 `xxtop` 却显示“未找到命令”，先执行 `type -a xxtop` 和 `echo "$PATH"`。将上述 `export PATH` 行一次性写入个人 Shell 启动文件（Bash 通常用 `~/.bashrc`），或直接运行 `"$HOME/.local/bin/xxtop"`。切换安装方式后可用 `hash -r` 刷新 Bash 命令缓存。手动安装的版本可直接替换或移除相应文件。

## 验证

```sh
xxtop --version
xxtop --doctor
xxtop --once
xxtop --vendor hygon --lang zh
```

- 无设备的机器可用 `xxtop --demo --vendor hygon`。`--doctor` 会做一次实际查询，请在有驱动的计算节点运行。
- 海光和 AMD 只想读内核文件时，使用 `xxtop --backend sysfs --doctor`。厂商工具未在搜索路径上时也可给出可信绝对路径，例如 `--hy-smi-path /opt/dtk/bin/hy-smi`。
- 交互模式需要标准输入和输出都连接终端。通过 SSH 运行远端命令时可以用 `ssh -t HOST xxtop`。窗口变化会触发重新绘制，按 `r` 可手动重绘，`q` 返回原终端。字体或终端不支持部分字符时尝试 `xxtop --lang en --ascii --no-mouse`。
- 如果监控数据缺项，先看 `--doctor` 的数据来源和告警。缺失项保留 `--`。详见[兼容性](compatibility.md)。
