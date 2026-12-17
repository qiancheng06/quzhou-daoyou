# 三小妖上岗 · Linux 一键安装（小白版）

这份说明面向第一次用命令行的同学。复制粘贴就能装，装完会告诉你成功长什么样；
万一失败，照着「失败怎么办」那一节的建议重跑即可。

脚本位置：[`install.sh`](install.sh)（仓库根目录）。它同时负责**安装、自检、查更新、升级、卸载**五件事。

---

## 1. 先说结论：五条命令

**安装**（复制整行到终端，回车，等它跑完；**永远装当前最新正式版**）：

```bash
curl -fsSL https://raw.githubusercontent.com/monikalnbo/quzhou-daoyou/main/install.sh | bash
```

版本号不是写死在脚本里的：安装时实时问 GitHub「最新正式版是哪个」，装的就是那个；
查不到（没网/限流）才回退到脚本内置的已知版本，并在屏幕上说明。

**体检**（装完随时可跑，只看现状、不改系统）：

```bash
sanguai-check
```

**查有没有新版本**（只查不装）：

```bash
curl -fsSL https://raw.githubusercontent.com/monikalnbo/quzhou-daoyou/main/install.sh | bash -s -- --check --version-only
```

输出三种结果，退出码可区分（脚本/自动化用）：

| 屏幕输出 | 退出码 | 含义 |
| --- | --- | --- |
| `已是最新：vX.Y.Z` | 0 | 不用动 |
| `有新版本：vX.Y.Z（当前 vA.B.C）` + 升级命令 | 10 | 该升级了 |
| `查不到远端最新版本` | 20 | 网络/限流问题，稍后再试 |

**升级到最新版**（数据/配置保留，升级前自动备份旧版本目录，失败自动回滚）：

```bash
curl -fsSL https://raw.githubusercontent.com/monikalnbo/quzhou-daoyou/main/install.sh | bash -s -- --update
```

- 已是最新就不会重装（想强制重装加 `--version vX.Y.Z`）；可以重复执行，结果一样。
- 升级沿用安装时的路线（预编译装的还走预编译）和路径（装回原处）。
- 聊天数据（`/var/lib/sanxiaoyao/`）、Token、端口、启动器都不会被覆盖或重置。
- 升级前旧版本会备份到 `程序目录/backup-时间戳/`（路径会打印），自动保留最近 1 份。
- 出问题时回滚：`sudo rm -rf /opt/sanxiaoyao/current && sudo mv /opt/sanxiaoyao/backup-时间戳 /opt/sanxiaoyao/current`

**卸载**（程序删干净，聊天数据默认保留）：

```bash
sudo sanguai-uninstall
# 连聊天记录 / 配置一起删（想彻底清空再加 --purge）：
sudo sanguai-uninstall --purge
```

**卸载**（程序删干净，聊天数据默认保留）：

```bash
sudo sanguai-uninstall
# 连聊天记录 / 配置一起删（想彻底清空再加 --purge）：
sudo sanguai-uninstall --purge
```

> 如果 `sanguai-uninstall` 找不到（比如装的时候没生成启动器），等价写法：
> ```bash
> curl -fsSL https://raw.githubusercontent.com/monikalnbo/quzhou-daoyou/main/install.sh | bash -s -- --uninstall
> ```

---

## 2. 能用在什么系统上

| 项目 | 要求 |
| --- | --- |
| 系统 | Ubuntu 22.04+ / Debian 12+（脚本会自动检查，太老会直接提示，没有绕法） |
| CPU | x86_64 |
| 权限 | 有 `sudo` 最好（装到 `/opt/sanxiaoyao` 和 `/usr/local/bin`）；没有也能装，见第 6 节 |
| 网络 | 能访问 github.com（没有就按第 7 节配代理 / 镜像） |
| 桌面 | 后台 `sanguai-server` **不需要**桌面；游客端 / 商家端 / 客服端需要图形桌面 |

依赖（Rust 编译工具链、图形库、openssl、librime、python3 等）脚本会自动用 `apt-get` 装，
不用你一条条敲。**用预编译包时连 Rust 都不装。**

---

## 3. 安装时先选路线和版本（v0.7.0 起支持交互菜单）

在真终端里跑安装，脚本**开头**会先弹中文菜单：

```
  欢迎安装《三小妖上岗》。先做两个选择（直接回车 = 用推荐项）：
------------------------------------------------------------------
  安装路线：
    1) 预编译安装（推荐：快，约 3 分钟，直接用 GitHub Release 的包，不装 Rust 不编译）
    2) 源码编译（慢，约 10~40 分钟 / 约 5GB 磁盘；需要 Rust 工具链，想改代码再选这条）
  选 [1-2，回车=1]：
  版本（最新在前；回车 = v0.7.0）：
    v0.7.0
    v0.6.1
    ……
  填版本号（如 v0.7.0）或回车用 v0.7.0：
```

- 版本列表实时从 GitHub Releases 拉（拉不到时回退到脚本内置的已知版本，并说明原因）。
- 输错会重问（连错 5 次按默认继续）；Ctrl-C 直接取消，不会装一半。
- **CI / 无终端 / `curl | bash` 管道下不会卡住等输入**，自动走默认（预编译 + 最新版）。
- 不想交互也可以用参数固定：`--route prebuilt|source`、`--version vX.Y.Z`、`--yes`。

| 方式 | 加什么参数 | 做什么 | 耗时 / 磁盘 |
| --- | --- | --- | --- |
| 预编译包（**默认**） | 不加（或 `--prebuilt` / `--route prebuilt`） | 下载 GitHub Release 的官方包，校验 SHA-256 后解压安装 | 约 3 分钟 / 下载约 180MB |
| 源码编译 | `--source`（或 `--route source`） | 装 Rust → `git clone` → 在**你这台机器**上 `cargo build --release` → 摆发布目录 | 约 10~40 分钟 / 约 5GB |

正式版 Release 都带预编译包，**默认就是预编译（最快）**；机器配置高、想自己编译才加 `--source`。想指定版本：

```bash
curl -fsSL https://raw.githubusercontent.com/monikalnbo/quzhou-daoyou/main/install.sh | bash -s -- --version v0.5.16
```

> 如果指定版本没有预编译包，脚本会自动退回源码编译，并在屏幕上告诉你。

常见参数（完整列表见 `install.sh --help`）：

```
--route prebuilt|source 固定安装路线（等价 --prebuilt / --source）
--version vX.Y.Z        指定版本（默认最新正式版；交互菜单里也可以选）
--yes                   全走默认、不弹菜单（CI/管道自动同此）
--no-ime                跳过系统中文输入法探测/安装（已自备输入法时用）
--with-rime / --no-rime 源码路线是否随包带内置 librime（默认带；游客端
                        没有系统输入法时也能打中文的兜底）
--dry-run               只打印将执行的输入法安装命令，不改系统
--prefix DIR            程序目录（默认 /opt/sanxiaoyao）
--bin-dir DIR           启动器目录（默认 /usr/local/bin）
--data-dir DIR          聊天数据/配置目录（默认 /var/lib/sanxiaoyao）
--tmp-dir DIR           临时目录（默认 /tmp，预编译解压至少 700MB）
--work-dir DIR          源码/编译缓存目录（默认 ~/.cache/sanxiaoyao，约 5GB）
--no-deps               不装系统依赖（你自己已装好时用）
--no-selftest           装完不自检（不推荐）
--check                 只体检
--check --version-only  只对比版本不跑体检（退出码 0/10/20，见第 1 节）
--update / --upgrade    升级到最新版（保数据、自动备份、失败回滚；见第 1 节）
--uninstall [--purge]   卸载（--purge 连数据一起删）
```

### 3.5 已装旧版？脚本会主动提醒

- 安装菜单（真终端）会先显示：`当前已装 v0.6.1，可升级到 v0.7.0`，并给出升级命令。
- 升级前的确认也只问一次：`继续升级到 v0.7.0？[Y/n]`（回车=继续）。
- 非交互 / CI / 管道下**绝不卡住等输入**，自动走默认。

---

## 4. 安装时屏幕上会发生什么（看到这些就说明一切正常）

脚本按顺序打印 0~9 步（含输入法的 2.5/2.6 两小步），最后打印「安装结束」。关键几行长这样：

```
== 第 0 步：检查系统 ==
[√] CPU：x86_64（支持）
[√] glibc 2.41 ≥ 2.35（Ubuntu 22.04+ / Debian 12+ 水平）
[√] 包管理器：apt-get

== 第 1 步：装系统依赖 ==          ← 会自动 apt-get，问 y/n 都没有，全自动

== 第 2.5 步：中文输入法（探测环境 → 复用或安装） ==
  发行版：debian；会话：wayland；桌面：gnome
  GNOME Wayland：选 ibus-libpinyin（……）
  [√] ibus 及中文引擎装完
  ……（详见第 3.5 节；装不上只提示、不挡四端安装）

== 第 2.6 步：输入法自检（能自动验的才打勾） ==
  [√] 输入法二进制存在：/usr/bin/ibus-daemon
  [√] 中文拼音引擎已就位（包/引擎文件探测命中）
  [√] 环境变量已写入 /etc/environment
  [√] 中文字体存在（fc-list :lang=zh 有结果）
  [需人工确认] 图形会话里实际能不能切出拼音输入，脚本验不了……

[√] github.com 可访问

== 第 3 步：下载官方预编译包（不装 Rust、不编译） ==   ← --prebuilt 才有
  安装包：SanXiaoYao-Linux-v0.5.16.tar.gz（版本 v0.5.16）
  下载地址：https://github.com/monikalnbo/quzhou-daoyou/releases/download/v0.5.16/SanXiaoYao-Linux-v0.5.16.tar.gz
  [√] SHA-256 校验通过（与 Release 记录一致）
  [√] 解压完成

== 第 7 步：装到 /opt/sanxiaoyao，并生成启动器 ==
  [√] 程序文件就位：/opt/sanxiaoyao/current
  [√] 启动器：/usr/local/bin（sanguai-visitor / merchant / support / server / sanguai / sanguai-check / sanguai-uninstall）

== 第 8 步：自检（发布包标准：start.sh --check） ==
  ...（会真起一次后台并 curl /healthz）
  PKG-CHECK OK

------------------------------------------------------------------
  安装结束。
```

判成功的唯一标准：最后看到 **`安装结束`**，并且自检那一步出现 **`PKG-CHECK OK`**。

装好后的七条命令：

```
sanguai            起后台(8642) + 控制层(8650)，Ctrl+C 一起退；没桌面自动无界面
sanguai-server     只起后台（无桌面时自动 --headless）
sanguai-visitor    游客端（要图形桌面）
sanguai-merchant   商家端（要图形桌面）
sanguai-support    客服端（要图形桌面）
sanguai-check      体检
sanguai-uninstall  卸载（加 --purge 连数据一起删）
```

看后台活着没有：`curl http://127.0.0.1:8642/healthz`。
首次登录后台：账号 `admin` / 密码 `admin123`，**登录后立刻改密码**；应用 Token 默认
`sanguai-demo`，正式用请改。

---

## 4.5 中文输入法（v0.7.0 起：环境自适应，不再默认绑死内置 rime）

游客端/商家端/客服端要打中文。v0.7.0 起脚本的策略是「**探测你的桌面环境，复用或安装
合适的系统输入法**」，而不是要求 librime：

| 你的环境 | 脚本会选 |
| --- | --- |
| 已装 fcitx5 + 拼音引擎 | 复用，不重复装 |
| 已装 ibus + ibus-libpinyin | 复用，不重复装 |
| GNOME + Wayland | **ibus-libpinyin**（GNOME 对 ibus 集成最完整） |
| KDE / Xfce / X11 会话 | **fcitx5 + fcitx5-chinese-addons** |
| 没有 GUI（SSH/容器/CI） | 跳过装输入法（四端本来就不依赖输入法） |

发行版支持：Debian/Ubuntu（apt）、Fedora（dnf）、Arch（pacman）、openSUSE（zypper）；
不认识的发行版会打印各家的安装命令让你挑。安装命令会**先打印再执行**，重复跑不报错（幂等）。

装完会配 `GTK_IM_MODULE` / `QT_IM_MODULE` / `XMODIFIERS`（root 写 `/etc/environment`，
普通用户写 `~/.xprofile`，已配置过就不动），并且明确提示：**要注销重新登录图形会话才生效**。

诚实边界——脚本自检只覆盖它能真验的（二进制存在、拼音引擎包/文件在、环境变量落盘、
`fc-list` 有中文字体）；「图形会话里按 Super+Space 能不能切出拼音」**必须人工确认**，
脚本不会谎称已生效。输入法装不上只降级为提示 + 可复制的补救命令，**绝不挡四端安装**。

想回到「包里自带 librime、什么都没装也能打中文」的老路线：源码模式默认仍带
（`--with-rime`，行为不变）；显式关掉用 `--no-rime`。Linux 预编译包（tar.gz）自带
librime 不变；**Windows 预编译包自 2026-12-16 起只提供 B 版**（不带引擎，走系统
输入法，与上面的环境自适应策略一致）。

---

## 5. 文件都装到哪了？（卸载/备份用得上）

| 内容 | 位置 |
| --- | --- |
| 程序本体（四端 + librime + 控制层 + start.sh） | `/opt/sanxiaoyao/current/` |
| 启动器（七条命令） | `/usr/local/bin/` |
| 聊天数据 / 配置（**卸载默认保留**） | `/var/lib/sanxiaoyao/` |
| 用户配置（界面端偏好） | `~/.config/sanxiaoyao/` |
| 源码 / 编译缓存（源码模式才用） | `~/.cache/sanxiaoyao/` |
| 安装记录（卸载 / 查更新 / 升级都靠它） | `/opt/sanxiaoyao/.install-state` |
| 升级前的旧版本备份（`--update` 产生） | `/opt/sanxiaoyao/backup-时间戳/`（自动保留最近 1 份） |

安装记录里写了：版本、路线（prebuilt / source）、对应源码提交号、安装时间、脚本自身
SHA-256。`--check --version-only` 和 `--update` 都读它。老版本安装（v0.6.x 及更早）
没有这份记录，脚本会自动兜底识别（按程序目录探测），不会崩；只是「本机版本」会显示
`unknown(旧安装无记录)`，升级照样能做。

备份：拷 `/var/lib/sanxiaoyao/` 和 `~/.config/sanxiaoyao/` 就够（程序重装即可）。
卸载会删程序、启动器、编译缓存；**数据只有加 `--purge` 才删**。

普通用户安装（无 sudo）时，以上路径自动变成：
`~/.sanxiaoyao/`、`~/.local/bin/`、`~/.local/share/sanxiaoyao/`。
若 `~/.local/bin` 不在 PATH 里，脚本会提示你把 `export PATH="$HOME/.local/bin:$PATH"` 写进 `~/.bashrc`。

---

## 6. 没有 root / 不想动系统目录

不用 sudo，装到自己家目录（数据也放家目录，不需要任何特权）：

```bash
curl -fsSL https://raw.githubusercontent.com/monikalnbo/quzhou-daoyou/main/install.sh | bash -s -- \
  --prefix "$HOME/.sanxiaoyao" --bin-dir "$HOME/.local/bin"
```

卸载同样带这两个参数（或者直接用生成的 `sanguai-uninstall`）：

```bash
curl -fsSL https://raw.githubusercontent.com/monikalnbo/quzhou-daoyou/main/install.sh | bash -s -- \
  --uninstall --prefix "$HOME/.sanxiaoyao" --bin-dir "$HOME/.local/bin"
```

---

## 7. 失败怎么办（照着报错对号入座）

脚本出错时会打印「怎么办：」并给具体建议。下面是常见几种，**改完后整条命令原样重跑**即可，
已下载的包/已装的依赖不会白费。

| 屏幕提示 | 原因 | 怎么办 |
| --- | --- | --- |
| `要 root 或 sudo` | 系统目录需要特权 | 找管理员开 sudo；或按第 6 节装到家目录 |
| `github.com 可访问` 失败 / 网络 | 连不上 GitHub | 换网络；或配代理：`export https_proxy=http://代理地址:端口` 后重跑；或镜像方式 `curl -fsSL https://ghproxy.com/https://raw.githubusercontent.com/...` |
| `下载失败（curl 退出码 N）` | 下载中断 / 被墙 | `curl -I https://github.com` 确认；重跑（会自动重下）；或浏览器手动下 Release 包 |
| `SHA-256 对不上` | 包下坏了 | 删掉重跑（脚本会重下）；换网络；**不要强行安装** |
| `临时目录空间不够` | `/tmp` 太小 | `--tmp-dir /data/tmp`（`df -h /data` 确认 ≥1GB） |
| `建不了临时目录` | `--tmp-dir` 路径不存在/不可写 | 先 `mkdir -p` 那个目录再重跑 |
| `glibc ... 不够` | 系统太老 | 换 Ubuntu 22.04+ / Debian 12+ |
| `编译超时`（退出码 124） | 源码编译超过时间上限 | 改用预编译包 `--prebuilt`；或加 `--no-deps` 后在有网的机器上手动编 |
| `start.sh --check 报失败` | 运行时缺系统库 / 端口占用 | 按上面明细装上缺的库后 `sanguai-check`；端口占用见下 |
| `端口被占`（自检退出 3） | 8642 / 8650 已被别的程序占了 | 换端口：`SANGUAI_PORT=8643 sanguai-server`，控制层用 `SANGUAI_CONTROL_PORT` |
| 界面端没反应 / 提示需要图形桌面 | 当前是 SSH 无桌面会话 | 在本机图形桌面（或远程桌面）里运行界面端；纯服务器只跑 `sanguai-server` |
| 界面中文变方块 | 没装中文字体 | `sudo apt-get install -y fonts-noto-cjk` 后重开 |

兜底：`sanguai-check` 输出最后 20 行贴出来即可定位（安装记录、启动器、`start.sh --check`、
中文引擎探针都在里面）。卸载重装也不丢数据，可以放心试。

---

## 8. 这个脚本为什么只在用户机器 / Actions 上编译？

仓库内的 CI（`.github/workflows/`）负责打包和发布；本机开发环境从不执行 `cargo build --release`，
避免 release target 把磁盘吃满。本脚本的源码模式只在你自己的机器上编译，预编译模式则完全不编译。
