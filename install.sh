#!/usr/bin/env bash
# =============================================================================
# 《三小妖上岗》Linux 一键安装脚本
#
# 在**你自己的机器**上执行一条命令，它会：
#   0. 有真终端时先弹中文菜单：选安装路线（预编译 / 源码）和版本（GitHub Releases
#      列表 + latest 默认 = 永远装当前最新正式版；网络不可用回退内置已知版本并明说）；
#      已装旧版会提示「当前 vX，可升级到 vY」；非交互/CI 自动走默认；
#   1. 检查系统（x86_64 + glibc ≥ 2.35，即 Ubuntu 22.04+ / Debian 12+）；
#   2. 装系统依赖（编译/运行要的库、中文字体；需要 root 或 sudo）；
#   2.5 中文输入法（2026-12-16 v0.7.0 起环境自适应）：探测桌面会话和已有输入法，
#      复用 fcitx5 / ibus；没有就按发行版装合适的（GNOME Wayland 优先 ibus-libpinyin，
#      KDE/Xfce/X11 优先 fcitx5），配好 GTK/QT 环境变量。装不上只降级提示，
#      不挡四端安装——四端本身不依赖输入法。
#   3. 拿到程序，二选一（可在开头的菜单里选，也可用参数固定）：
#        默认：直接下 GitHub Release 的官方预编译包（约 180MB，约 3 分钟，不装 Rust 不编译）
#        --source：装 Rust → 浅克隆仓库该版本 → 本机 cargo build --release → 摆发布目录
#        （约 10~40 分钟、约 5GB 磁盘；指定版本没有预编译包时也会自动退回这条路）
#        注：源码路线默认仍带内置 librime（游客端行为不变）；Linux 预编译包同理。
#        Windows 预编译包 2026-12-16 起只提供 B 版（不带引擎，走系统输入法）。
#        不想要内置 rime、走系统输入法，加 --no-rime（只影响源码路线的摆目录）。
#        反过来想显式保留内置 rime：--with-rime（= 默认行为，写着防误会）。
#   4. 四个程序（visitor / merchant / support / server）装进 /opt/sanxiaoyao/current，
#      启动器装进 /usr/local/bin（没有 sudo 的普通用户装 ~/.local/bin），另带 sanguai-check 自检、
#      sanguai-uninstall 卸载、sanguai 一键起后台+控制层；
#   5. 写安装记录（manifest：版本 / 路线 / 提交 / 时间 / 脚本自身 sha256），
#      卸载、--check、--update 都靠它找回路径和版本；老安装没有记录会自动兜底识别；
#   6. 按发布包标准真跑自检 start.sh --check（共享库、控制层、真起后台打 /healthz）。
#
# 复制粘贴就能用：
#   安装（默认官方预编译包，约 180MB，约 3 分钟，不装 Rust 不编译）：
#     curl -fsSL https://raw.githubusercontent.com/monikalnbo/quzhou-daoyou/main/install.sh | bash
#   安装（本机源码编译，要装 Rust，约 10~40 分钟 / 约 5GB 磁盘）：
#     curl -fsSL https://raw.githubusercontent.com/monikalnbo/quzhou-daoyou/main/install.sh | bash -s -- --source
#   只体检不改系统：
#     curl -fsSL https://raw.githubusercontent.com/monikalnbo/quzhou-daoyou/main/install.sh | bash -s -- --check
#   看有没有新版本（只查不装；退出码 0=最新 10=有新版 20=查不到远端）：
#     curl -fsSL https://raw.githubusercontent.com/monikalnbo/quzhou-daoyou/main/install.sh | bash -s -- --check --version-only
#   升级到最新版（数据/配置保留，升级前自动备份旧版本目录）：
#     curl -fsSL https://raw.githubusercontent.com/monikalnbo/quzhou-daoyou/main/install.sh | bash -s -- --update
#   卸载（程序全删；聊天数据默认保留）：
#     curl -fsSL https://raw.githubusercontent.com/monikalnbo/quzhou-daoyou/main/install.sh | bash -s -- --uninstall
#   卸载并连数据一起删：
#     curl -fsSL https://raw.githubusercontent.com/monikalnbo/quzhou-daoyou/main/install.sh | bash -s -- --uninstall --purge
#
# 参数：
#   --route prebuilt|source   固定安装路线（不想用交互菜单时）
#   --version vX.Y.Z   指定版本（默认最新正式版 Release）
#   --check            体检（本机现状 + 远端有无新版）
#   --check --version-only    只对比版本不跑体检（退出码 0/10/20，适合脚本轮询）
#   --update / --upgrade      升级：拉最新正式版重装，数据/配置保留，
#                      升级前备份旧版本目录（路径会打印），失败自动回滚；可重复执行
#   --yes               全部走默认：预编译 + 最新版 + 不交互（CI/无终端同此）
#   --no-ime            跳过系统中文输入法探测/安装（已自备输入法时用）
#   --with-rime / --no-rime   源码路线是否随包带内置 librime（默认带，行为不变）
#   --dry-run           只打印将执行的命令，不改系统
#   --prefix DIR       程序目录（默认 /opt/sanxiaoyao；纯普通用户默认 ~/.sanxiaoyao）
#   --bin-dir DIR      启动器目录（默认 /usr/local/bin；纯普通用户默认 ~/.local/bin）
#   --tmp-dir DIR      临时目录（默认 /tmp；预编译模式解压至少需要 700MB）
#   --work-dir DIR     源码/编译缓存目录（默认 ~/.cache/sanxiaoyao；源码编译约 5GB）
#   --data-dir DIR     聊天数据/配置目录（默认 /var/lib/sanxiaoyao；普通用户默认
#                      ~/.local/share/sanxiaoyao；一般不用改）
#   --no-deps          跳过系统依赖安装（自己已装好依赖时用）
#   --no-selftest      装完不跑自检（不推荐）
#   --purge            卸载时连聊天数据/配置一起删
#   -h, --help         看这份说明
#
# 约定：
#   * 编译只发生在**你这台机器**（--source 时本脚本）或 GitHub Actions；官方包里已
#     编好，默认走预编译，不装任何编译工具。
#   * 程序文件放系统目录，聊天数据/配置放用户可写目录，升级、重装不丢数据。
#   * 卸载只删脚本自己装的东西；数据默认保留，--purge 才删。
#
# 退出码：0 成功（--check/--update 时 0=已是最新）；1 失败；2 系统不支持；
#        64 参数错误；124 编译超时；10 = --check/--update 发现有新版本；20 = 查不到远端版本。
# =============================================================================

set -uo pipefail

# Debian/Ubuntu 的 root（含 ssh 直登、sudo -s、cron）PATH 常不含 /sbin:/usr/sbin，
# ldconfig/ip/dpkg-reconfigure 会「未找到命令」， librime 探测随之误报缺库。
# 一开始就补上，后面所有探测（含 start.sh 自检子进程）都受益。
case ":$PATH:" in
  *":/sbin:"*)   : ;;
  *) PATH="$PATH:/sbin" ;;
esac
case ":$PATH:" in
  *":/usr/sbin:"*) : ;;
  *) PATH="$PATH:/usr/sbin" ;;
esac
export PATH

REPO_SLUG="monikalnbo/quzhou-daoyou"
REPO_URL="https://github.com/${REPO_SLUG}.git"
RAW_BASE="https://raw.githubusercontent.com/${REPO_SLUG}"
API_BASE="https://api.github.com/repos/${REPO_SLUG}"
DL_BASE="https://github.com/${REPO_SLUG}/releases/download"
PROG_NAME="三小妖上岗"
# 版本列表拉取失败（无网/限流）时交互菜单回退到的内置已知版本。
# 每次发版记得同步这一行（CHANGELOG 模板里也有提醒）。
KNOWN_FALLBACK_VERSION="v0.7.0"

# 编译期 + 运行期系统依赖（与 packaging/linux/install-build.sh 同源，逐条写原因）。
BUILD_PKGS=(
  build-essential      # Rust 链接：gcc / ld
  pkg-config           # build.rs 找 x11 / wayland 的 .pc
  git                  # 浅克隆源码
  ca-certificates      # https 证书（git / curl）
  libx11-dev           # X11 窗口后端
  libxcb1-dev          # XCB 协议基础
  libxcb-render0-dev   # XCB Render（画字/图）
  libxcb-shape0-dev    # 无边框窗口
  libxcb-xfixes0-dev   # 指针修复扩展
  libxcursor-dev       # 鼠标光标
  libxrandr-dev        # 多显示器
  libxi-dev            # 触摸 / 输入设备
  libxkbcommon-dev     # 键盘布局
  libwayland-dev       # Wayland 后端
  libgl1-mesa-dev      # OpenGL
  libssl-dev           # 网络栈 SSL 头
  # 2026-12-16 v0.7.0：默认路线不再把 librime 当系统硬依赖——中文输入走
  # 「系统输入法环境自适应」（见 IME 段）。只有源码路线 + --with-rime（默认）
  # 才需要 librime；届时按需补装（Debian 12=librime1，trixie/24.04=librime1t64）。
  libxkbcommon-x11-0   # 键盘布局运行库（X11 输入；缺它会 panic：xkbcommon-x11 起不来）
  patchelf             # 改写随包 .so 的 RUNPATH
  python3              # 控制层（纯标准库）+ 自检探活
  curl                 # 下载 / 探活
  fontconfig           # 字体查找
  fonts-noto-cjk       # 中文字体（不装界面是方块）
)

# ---------- 输出 -------------------------------------------------------------
if [ -t 1 ]; then
  C_RED=$'\033[1;31m'; C_GRN=$'\033[1;32m'; C_YEL=$'\033[1;33m'
  C_CYA=$'\033[1;36m'; C_END=$'\033[0m'
else
  C_RED=""; C_GRN=""; C_YEL=""; C_CYA=""; C_END=""
fi

say()  { printf '%s\n' "$*"; }
hr()   { say "------------------------------------------------------------------"; }
step() { say ""; say "${C_CYA}== $* ==${C_END}"; }
ok()   { say "${C_GRN}[√]${C_END} $*"; }
warn() { say "${C_YEL}[!]${C_END} $*"; }
die() {
  say ""
  say "${C_RED}[X] $1${C_END}"
  if [ "${2:-}" != "" ]; then
    say ""
    say "怎么办："
    printf '%s\n' "$2" | sed 's/^/  /'
  fi
  say ""
  exit "${3:-1}"
}

usage() {
  awk 'NR > 1 { if ($0 ~ /^#/) { sub(/^# ?/,""); print } else { exit } }' \
    "${BASH_SOURCE[0]:-$0}" 2>/dev/null || say "用法：见仓库根目录 install.sh 文件头。"
}

# ---------- 权限 -------------------------------------------------------------
EUID_NOW="$(id -u)"
SUDO=""
if [ "$EUID_NOW" -ne 0 ] && command -v sudo >/dev/null 2>&1; then
  SUDO="sudo"
fi
as_root() { if [ -n "$SUDO" ]; then "$SUDO" "$@"; else "$@"; fi; }
have_root() { [ "$EUID_NOW" -eq 0 ] || [ -n "$SUDO" ]; }

need_root_or_sudo() {
  have_root && return 0
  die "这个操作要 root 或 sudo，但当前用户两者都没有。" \
"二选一：
  1) 找管理员开 sudo 后重跑同一条命令；
  2) 不动系统目录，装到自己家目录（不需要任何特权）：
     curl -fsSL $RAW_BASE/main/install.sh | bash -s -- --prefix \$HOME/.sanxiaoyao --bin-dir \$HOME/.local/bin"
}

# ---------- 参数 -------------------------------------------------------------
MODE="install"
# 版本比较结果退出码（--check / --update 用，文档同步写明）：
#   0 = 已是最新；10 = 有新版本；20 = 查不到远端版本。
EXIT_UP_TO_DATE=0
EXIT_HAS_UPDATE=10
EXIT_QUERY_FAIL=20
# 默认走官方预编译包（2026-12-16 起改）：评委/演示机器上装 Rust + 本机编译
# 又重又慢（10~40 分钟、约 5GB），rustup 慢网络下还会长时间静默。预编译包
# 约 180MB、约 3 分钟。要本机编译请显式加 --source（兼容旧写法 --prebuilt）。
USE_PREBUILT=1
EXPLICIT_PREBUILT=0
PURGE=0
WANT_DEPS=1
WANT_SELFTEST=1
WANT_IME=1
WITH_RIME=1
ASSUME_YES=0
DRY_RUN=0
VERSION_ONLY=0
VERSION_ARG=""
PREFIX_ARG=""
BIN_ARG=""
TMP_ARG=""
WORK_ARG=""
DATA_ARG=""

if have_root; then
  DEFAULT_PREFIX="/opt/sanxiaoyao"
  DEFAULT_BIN="/usr/local/bin"
  DEFAULT_DATA="/var/lib/sanxiaoyao"
else
  DEFAULT_PREFIX="$HOME/.sanxiaoyao"
  DEFAULT_BIN="$HOME/.local/bin"
  DEFAULT_DATA="${XDG_DATA_HOME:-$HOME/.local/share}/sanxiaoyao"
fi

# 逐个取「带值参数」；不认识的参数直接报错，避免拼错后静默跑错模式。
i=1
while [ "$i" -le "$#" ]; do
  arg="${!i}"
  case "$arg" in
    -h|--help)      MODE="help" ;;
    --check)        MODE="check" ;;
    --version-only) VERSION_ONLY=1 ;;
    --uninstall)    MODE="uninstall" ;;
    --update|--upgrade) MODE="update" ;;
    --purge)        PURGE=1 ;;
    # 新语义：默认已是预编译；--prebuilt 保留为显式同义写法（老命令兼容），
    # --source 才显式切到本机编译。EXPLICIT_PREBUILT 只用于「显式 --prebuilt
    # 却没有包」时的报错口径，默认模式下没有包仍然自动退回源码编译。
    --prebuilt)     USE_PREBUILT=1; EXPLICIT_PREBUILT=1 ;;
    --source)       USE_PREBUILT=0; EXPLICIT_PREBUILT=1 ;;
    # 路线也可以用 --route=prebuilt|source（老参数保留，二者等价）。
    --route=*)      case "${arg#*=}" in
                      prebuilt) USE_PREBUILT=1; EXPLICIT_PREBUILT=1 ;;
                      source)   USE_PREBUILT=0; EXPLICIT_PREBUILT=1 ;;
                      *) die "--route 只认 prebuilt 或 source，收到的是 '${arg#*=}'。" "看 --help。" 64 ;;
                    esac ;;
    --route)        i=$((i + 1))
                    [ "$i" -le "$#" ] || die "--route 后面要跟 prebuilt 或 source。" "看 --help。" 64
                    case "${!i}" in
                      prebuilt) USE_PREBUILT=1; EXPLICIT_PREBUILT=1 ;;
                      source)   USE_PREBUILT=0; EXPLICIT_PREBUILT=1 ;;
                      *) die "--route 只认 prebuilt 或 source，收到的是 '${!i}'。" "看 --help。" 64 ;;
                    esac ;;
    -y|--yes)       ASSUME_YES=1 ;;
    --no-ime)       WANT_IME=0 ;;
    --with-rime)    WITH_RIME=1 ;;
    --no-rime)      WITH_RIME=0 ;;
    --dry-run)      DRY_RUN=1; ASSUME_YES=1 ;;
    --no-deps)      WANT_DEPS=0 ;;
    --no-selftest)  WANT_SELFTEST=0 ;;
    --version=*)    VERSION_ARG="${arg#*=}" ;;
    --prefix=*)     PREFIX_ARG="${arg#*=}" ;;
    --bin-dir=*)    BIN_ARG="${arg#*=}" ;;
    --tmp-dir=*)    TMP_ARG="${arg#*=}" ;;
    --work-dir=*)   WORK_ARG="${arg#*=}" ;;
    --data-dir=*)   DATA_ARG="${arg#*=}" ;;
    --version|--prefix|--bin-dir|--tmp-dir|--work-dir|--data-dir)
      i=$((i + 1))
      [ "$i" -le "$#" ] || die "$arg 后面要跟一个值，例如 $arg v0.5.14。" "看 --help 的用法。" 64
      case "$arg" in
        --version)  VERSION_ARG="${!i}" ;;
        --prefix)   PREFIX_ARG="${!i}" ;;
        --bin-dir)  BIN_ARG="${!i}" ;;
        --tmp-dir)  TMP_ARG="${!i}" ;;
        --work-dir) WORK_ARG="${!i}" ;;
        --data-dir) DATA_ARG="${!i}" ;;
      esac ;;
    "") ;;
    *) die "不认识的参数：$arg" "可用参数见 --help。" 64 ;;
  esac
  i=$((i + 1))
done

PREFIX="${PREFIX_ARG:-$DEFAULT_PREFIX}"
BIN_DIR="${BIN_ARG:-$DEFAULT_BIN}"
DATA_ROOT="${DATA_ARG:-$DEFAULT_DATA}"
WORK_DIR="${WORK_ARG:-${XDG_CACHE_HOME:-$HOME/.cache}/sanxiaoyao}"
STATE_FILE="$PREFIX/.install-state"

# 这些值会进 rm -rf / 写进启动器，先挡掉危险路径。
validate_dir() {
  local p="$1" name="$2"
  case "$p" in
    ""|"/"|"/home"|"/usr"|"/usr/local"|"/opt"|"/etc"|"/root"|"/var"|"/var/lib"|"/tmp"|"."|"..")
      die "$name 路径不安全：'$p'" "换一个具体目录，例如 /opt/sanxiaoyao 或 ~/.sanxiaoyao。" 64 ;;
  esac
  case "$p" in /*) ;; *) die "$name 必须是绝对路径：'$p'" "例如 --prefix /opt/sanxiaoyao。" 64 ;; esac
  [ "${#p}" -ge 8 ] || die "$name 路径太短：'$p'" "换一个更具体的路径。" 64
}
validate_dir "$PREFIX" "--prefix"
validate_dir "$BIN_DIR" "--bin-dir"
validate_dir "$DATA_ROOT" "数据目录"
validate_dir "$WORK_DIR" "--work-dir"

case "$MODE" in help) usage; exit 0 ;; esac

# ---------- 系统检查 ---------------------------------------------------------
glibc_version() { ldd --version 2>/dev/null | sed -n '1p' | grep -oE '[0-9]+\.[0-9]+' | tail -n1; }

check_system() {
  step "第 0 步：检查系统"
  local arch; arch="$(uname -m)"
  case "$arch" in
    x86_64|amd64) ok "CPU：$arch（支持）" ;;
    *) die "CPU 是 $arch，目前只提供 x86_64（Intel/AMD 64 位）Linux 包。" \
"ARM（如苹果 M 系列虚拟机、ARM 服务器）没有现成验收过的包。
可以换 x86_64 机器运行；源码方式理论上可编 ARM，但不在支持范围。" 2 ;;
  esac

  if [ -r /etc/os-release ]; then . /etc/os-release; say "  系统：${PRETTY_NAME:-未知}"; fi

  local gv; gv="$(glibc_version)"
  if [ -z "$gv" ]; then
    warn "读不出 glibc 版本，跳过这项检查。"
  elif printf '2.35\n%s\n' "$gv" | sort -V -C; then
    ok "glibc $gv ≥ 2.35（Ubuntu 22.04+ / Debian 12+ 水平）"
  else
    die "glibc 只有 $gv，低于 2.35，程序会报 GLIBC_2.xx not found。" \
"这不是脚本能补的，得换系统：
  1) 换 Ubuntu 22.04+ / Debian 12+ 的机器（推荐）；
  2) 或升级当前系统（Ubuntu 20.04→22.04、Debian 11→12），升级前先备份。" 2
  fi

  command -v apt-get >/dev/null 2>&1 || die "没有 apt-get，本脚本只支持 Ubuntu/Debian 系。" \
"Fedora / CentOS / Arch 请手动编译或换 Ubuntu 22.04+/Debian 12+ 机器。" 2
  ok "包管理器：apt-get"
  command -v curl >/dev/null 2>&1 && ok "curl 已存在" || warn "curl 未安装（依赖安装会补上）"
  command -v python3 >/dev/null 2>&1 && ok "python3 已存在" || warn "python3 未安装（依赖安装会补上）"
}

# 包是否「装了」：dpkg 已安装状态。
pkg_installed() { dpkg-query -W -f='${db:Status-Abbrev}' "$1" 2>/dev/null | grep -q 'i[i]'; }

# 包是否「这个发行版提供」：已安装，或 apt 仓库里有**非虚拟**同名真实包。
# 用来处理改名包（Debian 13 / Ubuntu 24.04 的 librime1t64）和缺包误报：
# 不能只 dpkg -s 硬编码包名，否则 trixie 永远报缺 librime1（其实系统里是 librime1t64）。
# 2026-12-16 修：apt-cache show 对「虚拟包」也退出 0（空输出），必须看有没有实际内容，
# 否则 trixie 上 librime1（虚拟包）会被当成「发行版提供」，resolve_pkg 永远选中它。
pkg_available() {
  pkg_installed "$1" && return 0
  apt-cache show "$1" 2>/dev/null | grep -q '^Package:' && return 0
  return 1
}

# 等价包组：本发行版提供的那个才要；都不提供时退回第一项让 apt 报真错误。
# 输出：要装/要查的包名之一。
resolve_pkg() {
  local name
  for name in "$@"; do pkg_available "$name" && { printf '%s\n' "$name"; return 0; }; done
  printf '%s\n' "$1"
}

missing_pkgs() {
  local pkg real group
  for pkg in "${BUILD_PKGS[@]}"; do
    # 等价包组写成 "a|b|c"（# 后面是注释，数组里已去掉）。
    case "$pkg" in
      *'|'*) group="${pkg//|/ }" ;;
      *)     group="$pkg" ;;
    esac
    # shellcheck disable=SC2086
    real="$(resolve_pkg $group)"
    # 组里任何一个已装就算不缺（virtual/别名兜底：例如 trixie 装了 librime1t64，
    # 而 resolve_pkg 在某些源组合下可能仍选中 librime1）。
    local anyok=0 alt
    # shellcheck disable=SC2086
    for alt in $group; do pkg_installed "$alt" && { anyok=1; break; }; done
    [ "$anyok" -eq 1 ] && continue
    pkg_installed "$real" || printf '%s\n' "$real"
  done
}

install_deps() {
  step "第 1 步：装系统依赖"
  if [ "$WANT_DEPS" -eq 0 ]; then
    warn "按 --no-deps 跳过依赖安装；缺库会在编译或自检里暴露。"
    return 0
  fi

  local missing=() p
  while IFS= read -r p; do missing+=("$p"); done < <(missing_pkgs)
  if [ "${#missing[@]}" -eq 0 ]; then
    ok "系统依赖已齐全，跳过 apt"
    return 0
  fi

  say "  还缺 ${#missing[@]} 个包："; printf '    %s\n' "${missing[@]}"
  if ! have_root; then
    warn "当前用户没有 root/sudo，不能自动装依赖。请管理员执行："
    say "    sudo apt-get update && sudo apt-get install -y ${missing[*]}"
    warn "装好后重跑本脚本（已装的会跳过）。"
    return 0
  fi

  say "  执行 apt-get update && apt-get install（几分钟属正常）……"
  if ! as_root env DEBIAN_FRONTEND=noninteractive apt-get update; then
    die "apt-get update 失败（网络或软件源问题）。" \
"1) 先确认能上网：curl -I https://deb.debian.org 或对应 Ubuntu 源；
2) 需要代理：export https_proxy=http://代理:端口，再重跑；
3) 国内可换清华/阿里镜像源后重跑（/etc/apt/sources.list）；
4) 已装好运行库的话可加 --no-deps 跳过。"
  fi
  if ! as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y "${missing[@]}"; then
    die "装依赖失败（上面有 apt 原始报错）。" \
"1) 某个包找不到：先 apt-get update；
2) 'No space left on device'：df -h 腾空间（源码编译约需 5GB）；
3) 手动装：sudo apt-get install -y ${missing[*]}；
4) 装好后重跑同一条命令。"
  fi
  ok "系统依赖装完了"
}

# ---------- 网络 / 版本 ------------------------------------------------------
net_probe() {
  step "第 2 步：检查 GitHub 能不能连"
  if curl -fsS --max-time 15 -o /dev/null https://github.com 2>/dev/null; then
    ok "github.com 可访问"
    return 0
  fi
  warn "第一次连 github.com 失败，再试一次……"
  curl -fsS --max-time 30 -o /dev/null https://github.com 2>/dev/null && { ok "连接恢复"; return 0; }
  die "连不上 GitHub，拉不了源码/预编译包。" \
"1) 换网络或手机热点重试；
2) 需要代理时先设置再重跑：
     export https_proxy=http://127.0.0.1:7890
     export http_proxy=http://127.0.0.1:7890
3) 国内可临时用镜像：
     curl -fsSL https://ghproxy.com/$RAW_BASE/main/install.sh | bash
   （第三方镜像稳定性无保证，能连官方时优先官方。）"
}

# ---------- 输入法（v0.7.0：环境自适应，不再默认内置 rime）---------------------
# 目标：先探测、再决定，绝不无脑 apt；结果只影响「怎么打中文」，不影响四端安装。
# 设计约束：
#   * 已有可用输入法（fcitx5/ibus + 中文引擎）→ 复用，不重复装；
#   * 都没有 → 按发行版给候选包并打印命令；失败只降级为提示 + 补救命令，不 die；
#   * 会话差异：GNOME(Wayland) 优先 ibus-libpinyin（GNOME 对 ibus 集成最完整，
#     fcitx5 在 GNOME Wayland 下要用 kimpanel 扩展才不打架）；KDE/Xfce/X11
#     优先 fcitx5（KDE 对 fcitx5 有一等支持，Xfce/X11 下两者都稳但 fcitx5 生态更活）；
#   * 无桌面 / 容器（CI、SSH 无 DISPLAY）→ 跳过装，只提示装了桌面再来；
#   * 诚实边界：包、二进制、引擎文件、中文字体是脚本能真验的；
#     「图形会话里能切出拼音」必须人在桌面里按 Super+Space 试，脚本只提示，不谎称已生效。

# 会话/发行版探测。输出若干全局（调用方读取）：
#   IME_DISTRO=debian|ubuntu|fedora|arch|opensuse|unknown
#   IME_SESSION=x11|wayland|none（按 XDG_SESSION_TYPE，其次 DISPLAY/WAYLAND_DISPLAY）
#   IME_DESKTOP=gnome|kde|xfce|other（按 XDG_CURRENT_DESKTOP，大小写不敏感）
detect_ime_env() {
  IME_DISTRO=unknown
  if [ -r /etc/os-release ]; then
    . /etc/os-release
    case "${ID:-}:${ID_LIKE:-}" in
      debian*|*:debian*) IME_DISTRO=debian ;;
      ubuntu*)            IME_DISTRO=ubuntu ;;
      fedora*|*:fedora*)  IME_DISTRO=fedora ;;
      arch*|*:arch*)      IME_DISTRO=arch ;;
      opensuse*|suse*)    IME_DISTRO=opensuse ;;
    esac
    # Debian 变体（如 Deepin/UOS）ID 不同于 debian，但 ID_LIKE 里有 debian。
  fi
  IME_SESSION=none
  if [ -n "${XDG_SESSION_TYPE:-}" ]; then
    case "$XDG_SESSION_TYPE" in
      x11)    IME_SESSION=x11 ;;
      wayland) IME_SESSION=wayland ;;
    esac
  elif [ -n "${WAYLAND_DISPLAY:-}" ]; then
    IME_SESSION=wayland
  elif [ -n "${DISPLAY:-}" ]; then
    IME_SESSION=x11
  fi
  IME_DESKTOP=other
  case "${XDG_CURRENT_DESKTOP:-}" in
    *[Gg][Nn][Oo][Mm][Ee]*) IME_DESKTOP=gnome ;;
    *[Kk][Dd][Ee]*|*[Pp][Ll][Aa][Ss][Mm][Aa]*) IME_DESKTOP=kde ;;
    *[Xx][Ff][Cc][Ee]*) IME_DESKTOP=xfce ;;
  esac
}

# 已装探测：返回 0 = 已有可用的中文输入法栈（有引擎才算）。
# 已探测到的栈名放 IME_EXISTING（fcitx5 / fcitx4 / ibus / ""）。
detect_existing_ime() {
  IME_EXISTING=""
  local has_engine=0
  if command -v fcitx5 >/dev/null 2>&1; then
    IME_EXISTING=fcitx5
    # fcitx5 拼音引擎：插件目录里有 pinyin 相关 .so，或包已装。
    if ls /usr/lib/*/fcitx5/pinyin*.so >/dev/null 2>&1 \
       || ls /usr/lib/fcitx5/pinyin*.so >/dev/null 2>&1 \
       || pkg_installed fcitx5-chinese-addons 2>/dev/null; then
      has_engine=1
    fi
  elif command -v fcitx >/dev/null 2>&1; then
    IME_EXISTING=fcitx4
    pkg_installed fcitx-pinyin 2>/dev/null && has_engine=1
    pkg_installed fcitx-sunpinyin 2>/dev/null && has_engine=1
  elif command -v ibus-daemon >/dev/null 2>&1; then
    IME_EXISTING=ibus
    pkg_installed ibus-libpinyin 2>/dev/null && has_engine=1
    pkg_installed ibus-pinyin 2>/dev/null && has_engine=1
    [ -d /usr/share/ibus-libpinyin ] && has_engine=1
  fi
  [ "$has_engine" -eq 1 ]
}

# 按发行版 + 会话给出候选包列表（bash 数组名不好传，直接输出空格分隔的字符串）。
ime_candidate_pkgs() {
  # $1 = 目标栈（fcitx5 | ibus）
  local target="$1"
  case "$IME_DISTRO:$target" in
    debian:fcitx5|ubuntu:fcitx5)
      echo "fcitx5 fcitx5-chinese-addons fcitx5-frontend-gtk3 fcitx5-frontend-gtk4 fcitx5-frontend-qt5 im-config" ;;
    debian:ibus|ubuntu:ibus)
      echo "ibus ibus-libpinyin ibus-gtk ibus-gtk3 ibus-gtk4 ibus-qt5 im-config" ;;
    fedora:fcitx5)
      echo "fcitx5 fcitx5-chinese-addons fcitx5-gtk fcitx5-qt" ;;
    fedora:ibus)
      echo "ibus ibus-libpinyin ibus-gtk ibus-gtk4 ibus-qt" ;;
    arch:fcitx5)
      echo "fcitx5-im fcitx5-chinese-addons" ;;
    arch:ibus)
      echo "ibus ibus-libpinyin" ;;
    opensuse:fcitx5)
      echo "fcitx5 fcitx5-chinese-addons fcitx5-gtk fcitx5-qt5" ;;
    opensuse:ibus)
      echo "ibus ibus-libpinyin" ;;
    *)
      echo "" ;;
  esac
}

# 包管理器无关的安装封装：打印命令 + 真装（或 dry-run 只打印）。
ime_install_pkgs() {
  # $@ = 包名列表
  [ "$#" -gt 0 ] || return 0
  case "$IME_DISTRO" in
    debian|ubuntu) IME_CMD="sudo apt-get install -y $*" ;;
    fedora)        IME_CMD="sudo dnf install -y $*" ;;
    arch)          IME_CMD="sudo pacman -S --needed --noconfirm $*" ;;
    opensuse)      IME_CMD="sudo zypper install -y $*" ;;
    *)             IME_CMD="" ;;
  esac
  [ -n "$IME_CMD" ] || return 1
  say "    将执行：${IME_CMD}"
  if [ "$DRY_RUN" -eq 1 ]; then
    say "    （--dry-run：只打印，不执行）"
    return 0
  fi
  # 幂等：已装的包管理器自己会跳过；apt 前先 update（其他发行版按需自带刷新）。
  case "$IME_DISTRO" in
    debian|ubuntu) as_root env DEBIAN_FRONTEND=noninteractive apt-get update 2>&1 | tail -n1 >/dev/null || true ;;
  esac
  # shellcheck disable=SC2086
  case "$IME_DISTRO" in
    debian|ubuntu) as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y $* ;;
    fedora)        as_root dnf install -y $* ;;
    arch)          as_root pacman -S --needed --noconfirm $* ;;
    opensuse)      as_root zypper install -y $* ;;
  esac
}

# 输入法环境变量落到合适位置（按会话/用户身份选），并提示重登录生效。
# 2026-12-16 口径：~/.pam_environment 很多发行版已默认禁用（pam_env 读
# /etc/environment + ~/.pam_environment），选保守组合：
#   root / 多用户共享 → /etc/environment（系统级，重登录生效）；
#   普通用户 → ~/.xprofile（X11 会话 Source），Wayland 下由发行版登录管理器
#   的 XSession 兼容层读取；GNOME Wayland 原生不读 xprofile 的场景在提示里
#   让用户手动 export。写之前查重，幂等。
ime_write_env() {
  local im="$1" target written=0
  local kv_gtk kv_qt kv_xmod kv_im
  case "$im" in
    fcitx5) kv_gtk="fcitx";  kv_xmod="@im=fcitx" ;;
    fcitx4) kv_gtk="fcitx";  kv_xmod="@im=fcitx" ;;
    ibus)   kv_gtk="ibus";   kv_xmod="@im=ibus" ;;
    *) return 0 ;;
  esac
  local block
  block=$(printf '# 三小妖上岗 install.sh v0.7.0：输入法环境（%s）\nGTK_IM_MODULE=%s\nQT_IM_MODULE=%s\nXMODIFIERS=%s\n' \
    "$im" "$kv_gtk" "$kv_gtk" "$kv_xmod")
  [ "$IME_SESSION" = "wayland" ] && block="$block
# Wayland 原生输入协议已启用，仍写模块变量以兼容未迁移的 GTK/QT 应用。
"
  if [ "$EUID_NOW" -eq 0 ]; then
    if [ -f /etc/environment ] && grep -q '^GTK_IM_MODULE=' /etc/environment; then
      say "    /etc/environment 已有 GTK_IM_MODULE，不动它（人工确认为准）。"
    else
      printf '%s\n' "$block" >> /etc/environment
      say "    写入 /etc/environment（系统级，重新登录图形会话后生效）"
    fi
  else
    if [ -f "$HOME/.xprofile" ] && grep -q '^GTK_IM_MODULE=' "$HOME/.xprofile"; then
      say "    ~/.xprofile 已有 GTK_IM_MODULE，不动它（人工确认为准）。"
    else
      printf '%s\n' "$block" >> "$HOME/.xprofile"
      say "    写入 ~/.xprofile（重新登录图形会话后生效）"
    fi
  fi
}

# IME 主体：探测 → 复用或安装 → 配环境变量 → 真实自检 + 人工确认提示。
# 失败只降级（warn + 补救命令），永不 die——四端不依赖输入法。
setup_ime() {
  IME_RESULT="skipped"
  IME_SUMMARY="跳过（--no-ime）"
  if [ "$WANT_IME" -eq 0 ]; then
    say ""
    warn "按 --no-ime 跳过系统中文输入法配置（四端不受影响）。"
    return 0
  fi
  step "第 2.5 步：中文输入法（探测环境 → 复用或安装）"
  detect_ime_env
  say "  发行版：$IME_DISTRO；会话：${IME_SESSION}；桌面：${IME_DESKTOP}"

  if [ "$IME_SESSION" = "none" ]; then
    warn "当前没有图形会话（SSH/容器/CI）：装输入法没有意义，跳过安装。"
    say "  有桌面后重跑安装（幂等），或按需手动装（见下面任一发行版的命令）。"
    IME_RESULT="no-session"
    IME_SUMMARY="跳过（当前无图形会话，不影响四端）"
    return 0
  fi

  if detect_existing_ime; then
    ok "已有可用输入法栈：$IME_EXISTING（含中文拼音引擎）——复用，不重复安装"
    ime_write_env "$IME_EXISTING"
    IME_RESULT="reuse:$IME_EXISTING"
    IME_SUMMARY="复用系统 $IME_EXISTING"
  else
    if [ -n "$IME_EXISTING" ]; then
      warn "检测到 $IME_EXISTING 但没找到中文拼音引擎，补装引擎。"
    fi
    # 选目标栈：GNOME(Wayland) 优先 ibus；其余（KDE/Xfce/X11/未知桌面）优先 fcitx5。
    local target
    if [ "$IME_DESKTOP" = "gnome" ] && [ "$IME_SESSION" = "wayland" ]; then
      target=ibus
      say "  GNOME Wayland：选 ibus-libpinyin（GNOME 对 ibus 集成最完整；"
      say "  fcitx5 在 GNOME Wayland 需要 kimpanel 扩展配合，否则状态栏/候选窗不稳。）"
    else
      target=fcitx5
      say "  ${IME_DESKTOP}/${IME_SESSION}：选 fcitx5 + chinese-addons（KDE 一等支持，Xfce/X11 下也最稳）。"
      [ "$IME_SESSION" = "wayland" ] && [ "$IME_DESKTOP" != "kde" ] \
        && warn "非 GNOME/KDE 的 Wayland 会话：fcitx5 可用，个别应用要走 Wayland 输入协议，异常时换 ibus。"
    fi
    # 已装了另一个栈但没引擎：直接给那个栈补引擎，比新装一整套更省。
    if [ -n "$IME_EXISTING" ] && [ "$IME_EXISTING" != "$target" ] \
       && { [ "$IME_EXISTING" = "ibus" ] || [ "$IME_EXISTING" = "fcitx5" ]; }; then
      target="$IME_EXISTING"
      say "  本机已有 $target 基础组件，改给它补中文引擎（不另装一套）。"
    fi

    local pkgs
    pkgs="$(ime_candidate_pkgs "$target")"
    if [ -z "$pkgs" ]; then
      warn "不认识的发行版（$IME_DISTRO），不自动装输入法。"
      say "  补救命令（按你的发行版挑）："
      say "    Debian/Ubuntu:  sudo apt-get install -y fcitx5 fcitx5-chinese-addons im-config"
      say "    Fedora:         sudo dnf install -y fcitx5 fcitx5-chinese-addons"
      say "    Arch:           sudo pacman -S fcitx5-im fcitx5-chinese-addons"
      say "    openSUSE:       sudo zypper install -y fcitx5 fcitx5-chinese-addons"
      IME_RESULT="unknown-distro"
      IME_SUMMARY="未配置（发行版未识别，见补救命令）"
      return 0
    fi
    if ! have_root; then
      warn "没有 root/sudo，不能自动装输入法。管理员执行（可复制）："
      say "    $(ime_install_pkgs_dry "$pkgs")"
      say "  装好后重跑本脚本（会走复用分支）。"
      IME_RESULT="need-admin"
      IME_SUMMARY="未配置（需管理员先装，见补救命令）"
      return 0
    fi
    say "  待装：$pkgs"
    if ime_install_pkgs $pkgs; then
      ok "$target 及中文引擎装完"
      ime_write_env "$target"
      IME_RESULT="installed:$target"
      IME_SUMMARY="系统 $target（已装中文引擎）"
    else
      warn "$target 安装失败（上面有包管理器报错）。四端安装继续不受影响。"
      say "  补救（管理员执行，可复制）："
      say "    $(ime_install_pkgs_dry "$pkgs")"
      IME_RESULT="install-failed"
      IME_SUMMARY="未配置（安装失败，见补救命令）"
      return 0
    fi
  fi

  # ---- 真实自检（能自动验的才打勾；图形会话切换属人工） ----
  step "第 2.6 步：输入法自检（能自动验的才打勾）"
  local im_bin=""
  case "${IME_RESULT#*:}" in
    fcitx5)  command -v fcitx5 >/dev/null 2>&1 && im_bin=fcitx5 ;;
    ibus)    command -v ibus-daemon >/dev/null 2>&1 && im_bin=ibus-daemon ;;
  esac
  [ "${IME_RESULT%%:*}" = "reuse" ] && { command -v fcitx5 >/dev/null 2>&1 && im_bin=fcitx5; command -v ibus-daemon >/dev/null 2>&1 && im_bin=ibus-daemon; }
  if [ -n "$im_bin" ]; then
    ok "输入法二进制存在：$(command -v "$im_bin")"
  else
    warn "输入法二进制没找到（结果：$IME_RESULT）——不挡四端，按上面补救命令处理。"
  fi
  # 拼音引擎文件
  local engine_ok=0
  case "${IME_RESULT#*:}" in
    fcitx5|fcitx4)
      ls /usr/lib/*/fcitx5/pinyin*.so >/dev/null 2>&1 && engine_ok=1
      ls /usr/lib/fcitx5/pinyin*.so >/dev/null 2>&1 && engine_ok=1
      pkg_installed fcitx5-chinese-addons 2>/dev/null && engine_ok=1 ;;
    ibus)
      pkg_installed ibus-libpinyin 2>/dev/null && engine_ok=1
      [ -d /usr/share/ibus-libpinyin ] && engine_ok=1 ;;
  esac
  if [ "$engine_ok" -eq 1 ]; then
    ok "中文拼音引擎已就位（包/引擎文件探测命中）"
  else
    warn "没探到拼音引擎文件——输入法框架在了，打中文可能还不行，按补救命令装引擎。"
  fi
  # 环境变量
  if [ "$EUID_NOW" -eq 0 ]; then
    grep -q '^GTK_IM_MODULE=' /etc/environment 2>/dev/null \
      && ok "环境变量已写入 /etc/environment" \
      || warn "环境变量没落盘（看上面的写入结果）"
  else
    grep -q '^GTK_IM_MODULE=' "$HOME/.xprofile" 2>/dev/null \
      && ok "环境变量已写入 ~/.xprofile" \
      || warn "环境变量没落盘（看上面的写入结果）"
  fi
  # 中文字体
  if command -v fc-list >/dev/null 2>&1; then
    if fc-list :lang=zh 2>/dev/null | grep -q .; then
      ok "中文字体存在（fc-list :lang=zh 有结果）"
    else
      warn "fc-list 没查到中文字体——界面可能显示方块。"
      say "    补救：sudo apt-get install -y fonts-noto-cjk（第 1 步依赖里已带，没装上时手动补）"
    fi
  else
    warn "没有 fc-list，跳过字体检查。"
  fi
  say ""
  say "  ${C_YEL}[需人工确认]${C_END} 图形会话里实际能不能切出拼音输入，脚本验不了："
  say "    重新登录图形会话（注销再登录，让环境变量生效）→ 按 Super+Space / Ctrl+Space 切输入法 → 打一句中文。"
  say "    切不出来时：跑 im-config 选 $([ "${IME_RESULT#*:}" = "ibus" ] && echo ibus || echo fcitx5) 为默认，再注销重登。"
  return 0
}

# 只拼命令字符串（提示/补救用，不执行）。
ime_install_pkgs_dry() {
  case "$IME_DISTRO" in
    debian|ubuntu) echo "sudo apt-get install -y $*" ;;
    fedora)        echo "sudo dnf install -y $*" ;;
    arch)          echo "sudo pacman -S --needed $*" ;;
    opensuse)      echo "sudo zypper install -y $*" ;;
    *)             echo "sudo apt-get install -y $*（发行版未识别，按你的包管理器改写）" ;;
  esac
}

json_get() {
  # $1=json $2=顶层字段名
  printf '%s' "$1" | python3 -c 'import json,sys
try:
    v=json.load(sys.stdin).get(sys.argv[1],"")
    print("" if v is None else v)
except Exception:
    print("")' "$2" 2>/dev/null
}

# 版本判定唯一真相源：预发布后缀识别 + 语义化版本数值比较。
# 约定：正式版标签形如 vX.Y.Z（允许补丁段缺失）或用元数据（v0.5.14+build）；
# 带 rc/alpha/beta/pre/dev/SNAPSHOT 后缀、或 `X.Y.Z-任意字` 的一律算预发布，
# 只有明确标 latest_release=1 才当正式版（GitHub 的 /releases/latest 口径）。
# 版本号逐段按数字比（0.10.0 > 0.9.0，不是字符串序）。
SEMVER_PY='
import re, sys
RC = re.compile(r"(?:^|[.~_+-])(rc|alpha|beta|pre|dev|snapshot)(?=[.~_+-]?[0-9]|$)", re.I)
VER = re.compile(r"^[vV]?(\d+)(?:\.(\d+))?(?:\.(\d+))?(?:\.(\d+))?$")
def norm(t):
    t = (t or "").strip()
    if not t or "-" in t: return None
    core = t.split("+", 1)[0]
    m = VER.match(core)
    if not m: return None
    g = [int(x) if x else 0 for x in m.groups()]
    while len(g) > 3 and g[-1] == 0: g.pop()
    return tuple(g)
def verdict(line):
    # 输入：<tag>\t<latest_release 标记 0/1>；输出：stable / prerelease / invalid
    parts = line.rstrip("\n").split("\t")
    tag = parts[0]; latest = len(parts) > 1 and parts[1].strip() == "1"
    if not tag or "-" in tag or RC.search(tag.split("+", 1)[0]):
        return "prerelease"
    return "stable" if (latest or norm(tag)) else "invalid"
mode = sys.argv[1]
if mode == "classify":
    for line in sys.stdin: print(verdict(line))
elif mode == "sortkey":
    for line in sys.stdin:
        parts = line.rstrip("\n").split("\t")
        k = norm(parts[0])
        if k is None: continue
        # 每段高位补零再拼成同宽度字符串，保证 0.10.0 > 0.9.0 且排序稳定。
        print(".".join("%06d" % x for x in k) + "\t" + parts[0])
'

# 从“标签<tab>标记”清单里挑出最新的正式版标签。
# 标准输入：每行 <tag> 或 <tag><TAB>latest_release(0/1)
# 标准输出：挑中的最新正式版标签；没有则无输出、返回 1。
select_latest_tag() {
  local tmp
  tmp="$(mktemp 2>/dev/null)" || return 1
  # 先规范化输入（去 refs/tags/、补 v、去首尾空白），再判定与排序。
  while IFS= read -r line; do
    local t="${line%%$'\t'*}" f=""
    case "$line" in *$'\t'*) f="${line#*$'\t'}" ;; esac
    t="$(normalize_tag "$t")"
    if [ -n "$f" ]; then printf '%s\t%s\n' "$t" "$f"; else printf '%s\n' "$t"; fi
  done > "$tmp"
  local ok_tags
  ok_tags="$(python3 -c "$SEMVER_PY" classify < "$tmp" | paste -d'\t' "$tmp" - \
    | awk -F'\t' '$NF=="stable"{print $1}')"
  rm -f "$tmp" 2>/dev/null || true
  [ -n "$ok_tags" ] || return 1
  printf '%s\n' "$ok_tags" \
    | python3 -c "$SEMVER_PY" sortkey 2>/dev/null \
    | sort -V | tail -n1 | cut -f2-
}

# API 请求统一入口：配了 token 就带上，匿名配额 60 次/小时，带 token 5000 次/小时。
# 公开仓库用只读 token 即可；没有 token 也照常工作（失败走 git 标签兜底）。
api_get() {
  local tok="${GITHUB_TOKEN:-${GH_TOKEN:-}}" url="$1" tmo="${2:-20}"
  if [ -n "$tok" ]; then
    curl -fsSL --max-time "$tmo" -H 'Accept: application/vnd.github+json' \
      -H "Authorization: Bearer $tok" "$url" 2>/dev/null
  else
    curl -fsSL --max-time "$tmo" -H 'Accept: application/vnd.github+json' "$url" 2>/dev/null
  fi
}

latest_release_json() { api_get "$API_BASE/releases/latest" 20; }

# 标签规范化：接受 0.5.14 / V0.5.14 / refs/tags/... / v0.5.14 等写法。
# 纯版本号补 v 前缀；分支名（如 main）原样返回，交给源码路径使用。
normalize_tag() {
  local t="$1"
  t="${t#refs/tags/}"
  t="$(printf '%s' "$t" | sed 's/^[[:space:]]*//;s/[[:space:]]*$//')"
  case "$t" in
    V[0-9]*) printf 'v%s\n' "${t#V}" ;;
    v*) printf '%s\n' "$t" ;;
    [0-9]*) printf 'v%s\n' "$t" ;;
    *) printf '%s\n' "$t" ;;
  esac
}

# 给显式 --version 补全版本号：GitHub Release 的标签一律带 v。
explicit_tag() { normalize_tag "$VERSION_ARG"; }

resolve_version() {
  # 显式指定：原样使用（不查 API，见 download_prebuilt）。
  if [ -n "$VERSION_ARG" ]; then explicit_tag; return 0; fi

  # 正式版发现：API 优先（能拿到 latest 标记），失败再退 git 标签。
  local json tag
  json="$(latest_release_json)"
  if [ -n "$json" ]; then
    tag="$(json_get "$json" tag_name)"
    # /releases/latest 只会返回正式版，但仍过一遍预发布判定防平台数据异常。
    if [ -n "${tag:-}" ]; then
      if printf '%s\t1\n' "$tag" | python3 -c "$SEMVER_PY" classify 2>/dev/null \
          | grep -qx stable; then
        printf '%s\n' "$tag"; return 0
      fi
      warn "Release API 返回的 ${tag} 是预发布/非正式版号，改从 git 标签挑。" >&2
    fi
  else
    warn "Release API 限流或不可用（GitHub 匿名请求每小时 60 次，多人共用出口很快用完）。" >&2
  fi

  warn "改从 git 标签挑最新正式版（自动排除 rc/alpha/beta 等预发布）。" >&2
  local tags
  tags="$(GIT_TERMINAL_PROMPT=0 git ls-remote --tags --refs "$REPO_URL" 2>/dev/null \
    | sed 's#.*refs/tags/##')"
  if [ -z "$tags" ]; then
    warn "git 标签也拉不到（网络或仓库问题）。" >&2
    return 1
  fi
  tag="$(printf '%s\n' "$tags" | select_latest_tag)" || {
    warn "git 标签里没有任何正式版（只有预发布或格式不认识）。" >&2
    return 1
  }
  printf '%s\n' "$tag"
}

wrkdir() { mkdir -p "$1" 2>/dev/null || die "建不了目录 $1。" "换 --work-dir / --tmp-dir 指定可写目录。"; }

# ---------- 源码方式 ---------------------------------------------------------
ensure_git() {
  command -v git >/dev/null 2>&1 && return 0
  say "  机器上没有 git，先装……"
  need_root_or_sudo
  as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y git \
    || die "装 git 失败。" "手动 sudo apt-get install -y git 后重跑。" 1
  command -v git >/dev/null 2>&1 || die "装完仍找不到 git。" "默认预编译模式不需要 git；源码方式请手动 sudo apt-get install -y git。" 1
}

ensure_rust() {
  if command -v cargo >/dev/null 2>&1 && command -v rustc >/dev/null 2>&1; then
    ok "Rust 已就绪：$(cargo --version 2>/dev/null) / $(rustc --version 2>/dev/null)"
    return 0
  fi
  step "第 3 步：安装 Rust（只装在本机，用 rustup 官方脚本）"
  if [ "$EUID_NOW" -eq 0 ]; then
    export RUSTUP_HOME="${RUSTUP_HOME:-/usr/local/rustup}"
    export CARGO_HOME="${CARGO_HOME:-/usr/local/cargo}"
  else
    export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
    export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
  fi
  say "  Rust 装到：$CARGO_HOME（约 1~2 分钟）"
  mkdir -p "$CARGO_HOME" "$RUSTUP_HOME" 2>/dev/null || true

  # 真机实测：sh.rustup.rs 的执行过程会往 stdout 打十几行
  # `cargo:rerun-if-env-changed=...` / `CFLAGS... = None`，乍看像本脚本编译出问题。
  # 更糟的是 `curl | sh` 的退出码取的是 sh，curl 下载失败会被当成安装成功。
  # 改成先独立下载校验，再执行，且把安装过程输出收进日志，屏幕上只留结论。
  # 2026-12-16：下载加 --connect-timeout/--max-time，安装加心跳 + 总超时——
  # 慢网络下这一步原来会长时间零输出，看着像死机（真机实测 13:09 那次卡死）。
  local n=1 rc=0
  wrkdir "$WORK_DIR"
  local rlog="$WORK_DIR/rustup.log"
  while [ "$n" -le 3 ]; do
    if curl --proto '=https' --tlsv1.2 -fsSL \
              --connect-timeout 20 --max-time 120 \
              https://sh.rustup.rs -o "$WORK_DIR/rustup-init.sh"; then
      : >"$rlog"
      # 心跳：后台每 30 秒报一次已等待时间和日志尾部，绝不再静默；总超时 15 分钟。
      local heart_pid
      ( local t=0 hb=0
        while kill -0 "$$" 2>/dev/null; do
          sleep 5; t=$((t + 5))
          if [ $((t % 30)) -eq 0 ]; then
            hb=$((hb + 1))
            printf '  [rustup] 已等待 %s 秒（日志尾部：%s）\n' \
              "$t" "$(tail -1 "$rlog" 2>/dev/null | cut -c1-60)" >&2
          fi
          [ "$t" -ge 900 ] && exit 0
        done ) &
      heart_pid=$!
      # rustup-init 本身也要总超时（15 分钟），否则网络半死时它永远挂着。
      timeout 900 sh "$WORK_DIR/rustup-init.sh" -y --profile minimal --default-toolchain stable \
          --no-modify-path >"$rlog" 2>&1
      rc=$?
      kill "$heart_pid" 2>/dev/null || true
      wait "$heart_pid" 2>/dev/null || true
      if [ "$rc" -eq 0 ]; then
        break
      fi
      if [ "$rc" -eq 124 ]; then
        say "  rustup 安装超过 15 分钟被停止，日志：$rlog"
      else
        say "  rustup 安装失败（rc=$rc），日志：$rlog"
      fi
    else
      rc=$?
      say "  下载 rustup 安装脚本失败（rc=$rc）。"
    fi
    warn "rustup 安装第 $n 次失败，2 秒后重试……"
    sleep 2
    n=$((n + 1))
  done
  if [ "$rc" -ne 0 ]; then
    say "  rustup 日志最后 20 行："
    tail -20 "$rlog" 2>/dev/null | sed 's/^/    /'
  fi
  export PATH="$CARGO_HOME/bin:$PATH"
  command -v cargo >/dev/null 2>&1 || die "rustup 跑完仍找不到 cargo（PATH=$PATH）。" \
"1) 检查网络：curl -I https://sh.rustup.rs；
2) 国内可换镜像后重跑：
     export RUSTUP_DIST_SERVER=https://rsproxy.cn
     export RUSTUP_UPDATE_ROOT=https://rsproxy.cn/rustup
3) 最省事：直接改用官方预编译包（不装 Rust、不编译，约 3 分钟）：
     curl -fsSL $RAW_BASE/main/install.sh | bash
4) 装好后重新运行本脚本。"
  ok "Rust 装好了：$(cargo --version 2>/dev/null)"
}

clone_source() {
  local ref="$1" src="$WORK_DIR/src"
  step "第 4 步：浅克隆源码（版本 $ref）"
  wrkdir "$WORK_DIR"
  if [ -d "$src/.git" ]; then
    say "  已有源码目录，只更新到 $ref……"
    if ! GIT_TERMINAL_PROMPT=0 git -C "$src" fetch --depth 1 origin "refs/tags/$ref" 2>/dev/null \
       && ! GIT_TERMINAL_PROMPT=0 git -C "$src" fetch --depth 1 origin "$ref" 2>/dev/null; then
      warn "增量更新失败，删掉重克隆（聊天数据不受影响）。"
      rm -rf "$src"
    fi
  fi
  if [ ! -d "$src/.git" ]; then
    say "  git clone --depth 1 --branch $ref（几十 MB，1~2 分钟）……"
    if ! GIT_TERMINAL_PROMPT=0 git clone --quiet --depth 1 --branch "$ref" "$REPO_URL" "$src"; then
      die "git clone 失败（上面有 git 原始报错）。" \
"1) 网络：curl -I https://github.com 看看；代理见前面网络一步；
2) 版本不存在：发布页 https://github.com/$REPO_SLUG/releases 核对，或用 --version 指定；
3) 磁盘满：df -h，源码+编译约 5GB，可用 --work-dir 换到大盘；
4) git 卡住不动：Ctrl+C 后重跑。"
    fi
  fi
  ( cd "$src" && GIT_TERMINAL_PROMPT=0 git checkout --force "$ref" >/dev/null 2>&1 ) || true
  INSTALL_COMMIT="$(git -C "$src" rev-parse HEAD 2>/dev/null || echo unknown)"
  ok "源码就位：$src（$ref）"
}

# 四端产物清单（第 5/6 步共用）。都存在于 target/release 才算编出东西。
BUILD_BINS=(sanguai-visitor sanguai-merchant sanguai-server sanguai-support)

# 编译真伪与新鲜度三查（修「Finished in 0.16s 却打 [√] 编译成功」）：
#   1) 工程完整性：源码根下有 Cargo.toml 且 workspace 至少一个 member，
#      防止在空目录/错目录里跑 cargo（那会 0 个 crate 秒退）。
#   2) 产物存在：四个二进制必须都在 target/release。
#   3) 产物新鲜：每个二进制的 mtime 必须 ≥ 编译前抓的「源码+锁文件最新 mtime」，
#      且严格大于「编译开始前它自己的旧 mtime（如有）」，二者取严——
#      cargo 打 Finished in 0.16s 只是「我认为都最新」，不证明产物属于当前源码。
#      任何一条不过 → 报失败并给出可执行的处理办法，绝不打绿勾。
verify_fresh_build() {
  local src="$1" target="$2" newest_src="$3" t0="$4"
  local rel="$target/release" b bad=() stale=()
  # (1) 工程完整性
  if [ ! -f "$src/Cargo.toml" ]; then
    die "编译目录不对：$src 下没有 Cargo.toml（cargo 在空/错目录里跑，0 个 crate）。" \
"1) 删掉缓存重拉：rm -rf $src 后重跑；
2) 检查 --work-dir 是否指到了别的工程；
3) 或干脆改用预编译包：... | bash（约 3 分钟）。"
  fi
  if ! grep -qE '^\[workspace\]|^members' "$src/Cargo.toml" \
     && [ ! -f "$src/Cargo.lock" ]; then
    warn "$src/Cargo.toml 不像 workspace 根（没有 [workspace] 也没有 Cargo.lock）。"
  fi
  # (2) 产物存在
  for b in "${BUILD_BINS[@]}"; do
    [ -x "$rel/$b" ] || bad+=("$b")
  done
  if [ "${#bad[@]}" -gt 0 ]; then
    die "编译没产出：target/release 缺 ${bad[*]}（cargo 退出码 0 也不认）。" \
"1) 重跑一次（缓存半途损坏时 cargo 会自己重建）；
2) 仍缺：看 $WORK_DIR/build.log 里的 warning/error；
3) 磁盘满会静默丢产物：df -h，换 --work-dir 到大盘；
4) 或改用预编译包：... | bash。"
  fi
  # (3) 产物新鲜：mtime 早于源码最新 mtime = 旧产物冒充新产物
  local bm fmt
  for b in "${BUILD_BINS[@]}"; do
    bm="$(stat -c %Y "$rel/$b" 2>/dev/null || echo 0)"
    if [ "$bm" -lt "$newest_src" ]; then
      stale+=("$b")
    fi
  done
  if [ "${#stale[@]}" -gt 0 ]; then
    die "编译产物是旧的：${stale[*]} 的 mtime 早于源码最新改动（旧 target 冒充新编译）。" \
"强制真编译（产物已存在，只重摆目录不会重编）：
  rm -rf $target && curl -fsSL $RAW_BASE/main/install.sh | bash -s -- --source
或换机器/预编译包：... | bash"
  fi
  # 通过了才打勾，并给出可核对的证据
  local b0; b0="${BUILD_BINS[0]}"
  fmt="$(date -d "@$(stat -c %Y "$rel/$b0")" '+%Y-%m-%d %H:%M:%S' 2>/dev/null)"
  say "  产物时间：$fmt（sanguai-visitor，> 编译开始时刻 $t0）"
  say "  产物清单：$(for b in "${BUILD_BINS[@]}"; do stat -c '%s %n' "$rel/$b"; done | awk '{printf "%s(%.0fMB) ", $2, $1/1048576}' | sed 's/ $//')"
  ok "编译成功（已核对：四端产物都在，且比源码/锁文件新）"
}

build_from_source() {
  step "第 5 步：本机编译 release（最慢，约 10~40 分钟）"
  local src="$WORK_DIR/src" target="$WORK_DIR/target"
  wrkdir "$target"

  local free_kb
  free_kb="$(df -k "$target" 2>/dev/null | awk 'NR==2{print $4}')"
  if [ -n "$free_kb" ] && [ "$free_kb" -lt 3000000 ]; then
    warn "编译目录可用空间只有 $((free_kb / 1024)) MB（建议 ≥ 3GB）。"
    say "  可换大盘：--work-dir /data/sanguai-work"
  fi

  # 编译前取证：源码+锁文件最新 mtime、四端旧产物 mtime（若有）、开始时刻。
  # 结束后 verify_fresh_build 拿这三样对账， Finished in 0.16s 之类假成功过不了关。
  local newest_src=0 t0
  t0="$(date +%s)"
  if [ -d "$src" ]; then
    newest_src="$(find "$src" -path "$src/.git" -prune -o -type f \
      \( -name '*.rs' -o -name 'Cargo.toml' -o -name 'Cargo.lock' -o -name '*.yml' -o -name '*.txt' \) \
      -printf '%T@\n' 2>/dev/null | sort -rn | head -1 | cut -d. -f1)"
    [ -n "$newest_src" ] || newest_src=0
  fi
  local oldb oldmax=0
  for oldb in "${BUILD_BINS[@]}"; do
    local om
    om="$(stat -c %Y "$target/release/$oldb" 2>/dev/null || echo 0)"
    [ "$om" -gt "$oldmax" ] && oldmax="$om"
  done
  # 最严口径：产物必须新于 max(源码最新 mtime, 旧产物 mtime, 开始前 1 秒)。
  # 「新于旧产物」专治增量缓存放错/陈旧导致的 0 重编假成功；
  # 「新于开始前」专治 cargo 什么都没干（0.16s）却返回 0。
  local floor=$((newest_src > oldmax ? newest_src : oldmax))
  [ "$floor" -ge $((t0 - 1)) ] || floor=$((t0 - 1))

  say "  命令：cargo build --release --workspace（首次要下几百个 crate）"
  say "  屏幕会滚很多 Compiling ...，属正常；产物在 $target/release"
  say "  另开一个终端 top / df -h 可看进度。"

  local rc=0
  local log="$WORK_DIR/build.log"
  wrkdir "$WORK_DIR"
  ( cd "$src" && CARGO_TARGET_DIR="$target" cargo build --release --workspace ) \
    2>&1 | tee "$log"
  rc=${PIPESTATUS[0]}
  # 成功时只留一行结论和警告数，完整输出回看日志即可（build.rs 的检查日志在真机上会刷几十行）。
  say "  完整编译日志：$log"
  # cargo 说成功不算数：还要四端产物都在、且新于上面取证的时间戳，
  # 才允许打 [√]（防「Finished in 0.16s」式 0 重编假成功）。
  if [ "$rc" -eq 0 ]; then
    if [ "$newest_src" -gt 0 ] || [ "$oldmax" -gt 0 ]; then
      verify_fresh_build "$src" "$target" "$floor" "$(date -d "@$((t0 - 1))" '+%H:%M:%S' 2>/dev/null || echo "$t0")"
    else
      # 首次全新编译（没有旧产物、源码刚克隆）：只需要产物存在性检查。
      verify_fresh_build "$src" "$target" "$((t0 - 1))" "$(date -d "@$((t0 - 1))" '+%H:%M:%S' 2>/dev/null || echo "$t0")"
    fi
    return 0
  fi

  if [ "$rc" -eq 124 ]; then
    die "编译超时被停止。" \
"1) 优先改用官方预编译包（不编译）：
     curl -fsSL $RAW_BASE/main/install.sh | bash
2) 继续源码编译：换配置更高的机器，或先 --no-selftest 装上再单独跑 sanguai-check。" 124
  fi
  die "编译失败（cargo 退出码 $rc，上面有原始报错）。" \
"1) 缺系统库（Could not find ... .pc）：按报错装对应 -dev 包，确认第 1 步依赖都装了；
2) 下载 crate 超时：换 cargo 镜像，在 ~/.cargo/config.toml 写：
     [source.crates-io]
     replace-with = \"rsproxy\"
     [source.rsproxy]
     registry = \"https://rsproxy.cn/crates.io-index\"
   或直接用官方预编译包：... | bash（默认就是预编译，不用 --source）
3) 磁盘满（No space left on device）：df -h，换 --work-dir 到大盘；
4) 内存不足被 kill（signal: 9）：关掉别的程序或换机器；
5) 环境修好后重跑，已下载的依赖不会重下。"
}

stage_source_package() {
  step "第 6 步：摆发布目录（四端 + librime + 控制层 + 启动脚本）"
  local src="$WORK_DIR/src" target="$WORK_DIR/target"
  local stage_root="$WORK_DIR/stage" pkg="$WORK_DIR/stage/SanXiaoYao-Linux"
  rm -rf "$stage_root"
  mkdir -p "$pkg/visitor" "$pkg/merchant" "$pkg/server" "$pkg/support" \
    "$pkg/control_layer" "$pkg/third-party"

  local rel="$target/release" d
  cp "$rel/sanguai-visitor"  "$pkg/visitor/"  || die "找不到 $rel/sanguai-visitor。" "看编译输出，确认四端都编出来了。"
  cp "$rel/sanguai-merchant" "$pkg/merchant/" || die "找不到 $rel/sanguai-merchant。" "同上。"
  cp "$rel/sanguai-server"   "$pkg/server/"   || die "找不到 $rel/sanguai-server。" "同上。"
  cp "$rel/sanguai-support"  "$pkg/support/"  || die "找不到 $rel/sanguai-support。" "同上。"
  if [ "$WITH_RIME" -eq 1 ]; then
    if [ -f "$rel/rime_probe" ]; then
      cp "$rel/rime_probe" "$pkg/visitor/"
    else
      warn "没有 rime_probe（中文引擎探针），自检会跳过这一项。"
    fi
  else
    say "  --no-rime：不带内置 librime（游客端打中文走系统输入法，见第 2.5 步）。"
  fi

  # prefer-dynamic：libstd 和 workspace 的 .so 跟着走，靠 $ORIGIN rpath 找。
  local libdir std_so
  libdir="$(rustc --print target-libdir 2>/dev/null)"
  std_so="$(ls "$libdir"/libstd-*.so 2>/dev/null | sed -n 1p)"
  if [ -z "$std_so" ]; then
    die "找不到 libstd-*.so（rustc --print target-libdir 输出为空）。" "确认 rustc 正常：rustc --print target-libdir。"
  fi
  for d in visitor merchant server support; do
    local so
    for so in "$rel"/*.so; do
      [ -f "$so" ] || continue
      cp "$so" "$pkg/$d/"
    done 2>/dev/null || true
    cp "$std_so" "$pkg/$d/"
  done

  # v0.7.0：--no-rime 时整段跳过（默认仍带，行为不变）。
  if [ "$WITH_RIME" -eq 1 ]; then
    # 中文引擎：librime.so.1 + 依赖闭包放 visitor/lib，patchelf 成 $ORIGIN。
    # 2026-12-16 探测顺序重做（修「找不到 librime.so.1」误报）：
    #   a) ldconfig 全路径（/sbin/ldconfig 或 PATH 里的，PATH 已在脚本头补了 /sbin），
    #      .so.1 和 .so 两个名字都认（自编译/部分发行版只有 .so）；
    #   b) dpkg -L（包名经 resolve_pkg 认 librime1 / librime1t64 / librime）；
    #   c) 常见目录直扫（glob，不依赖任何外部命令）；
    #   d) find 兜底全盘搜。
    #   都没有 → 有 root 就自动补装（apt 装完重探一遍），没 root 才 die，给出实测过的包名。
    local librime rime_pkg
    rime_pkg="$(resolve_pkg librime1 librime1t64 librime)"
    find_librime() {
      local p
      # a) ldcache（两种名字）
      for p in /sbin/ldconfig /usr/sbin/ldconfig ldconfig; do
        if command -v "$p" >/dev/null 2>&1; then
          librime="$("$p" -p 2>/dev/null | awk '$1=="librime.so.1"||$1=="librime.so"{print $NF; exit}')"
          [ -n "$librime" ] && [ -f "$librime" ] && return 0
        fi
      done
      # b) dpkg 文件清单（三种包名）
      for p in librime1 librime1t64 librime; do
        librime="$(dpkg -L "$p" 2>/dev/null | awk '/\/librime\.so(\.1)?$/{print; exit}')"
        [ -n "$librime" ] && [ -f "$librime" ] && return 0
      done
      # c) 常见目录直扫
      for p in /usr/lib/x86_64-linux-gnu/librime.so.1 /usr/lib/x86_64-linux-gnu/librime.so \
               /usr/lib/aarch64-linux-gnu/librime.so.1 \
               /usr/lib/librime.so.1 /usr/lib/librime.so \
               /usr/local/lib/librime.so.1 /usr/local/lib/librime.so \
               /lib/x86_64-linux-gnu/librime.so.1 /lib/librime.so.1; do
        [ -f "$p" ] && { librime="$p"; return 0; }
      done
      # d) 全盘兜底（限时 10 秒，只在 / 下找，跳过 /proc /sys）
      librime="$(timeout 10 find / -xdev -type f -name 'librime.so*' \
                  -not -path '/proc/*' -not -path '/sys/*' 2>/dev/null | sort | head -1)"
      [ -n "$librime" ] && return 0
      return 1
    }
    find_librime || librime=""
    if [ -z "$librime" ] || [ ! -f "$librime" ]; then
      # 自动补装（有 root 时），装完重探。实测（Debian 12/13）：
      #   Debian 12 = librime1（1.8.5），Debian 13/trixie、Ubuntu 24.04 = librime1t64；
      #   自编译场景只有 /usr/local/lib/librime.so，上面 c) 已能认。
      if have_root; then
        warn "本机没探到 librime，自动补装（${rime_pkg} patchelf）……"
        as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y "$rime_pkg" patchelf \
          || warn "apt 装 ${rime_pkg} 失败（输出在上面），下面按手动处理。"
        find_librime || librime=""
      fi
    fi
    if [ -z "$librime" ] || [ ! -f "$librime" ]; then
      if ! have_root; then
        die "找不到 librime.so.1/.so（没有 root 不能自动补装）。" \
  "管理员执行（按发行版选一个，均为实测可用的包名）：
    sudo apt-get install -y librime1 patchelf      # Debian 12 / Ubuntu 22.04
    sudo apt-get install -y librime1t64 patchelf   # Debian 13 / Ubuntu 24.04+
  装好后再跑一遍安装命令（预编译是默认，重跑只重摆目录）。"
      fi
      die "找不到 librime.so.1/.so（自动补装也失败）。" \
  "1) 看上面 apt 的报错（多半是源或网络）：apt-cache policy ${rime_pkg} 检查；
  2) apt 没有运行时包时，从 librime 源码构建：
     git clone --depth 1 https://github.com/rime/librime && cd librime
     bash install-plugins.sh && make && sudo cp -L build/lib/Release/librime.so* /usr/local/lib/
     （之后脚本会在 /usr/local/lib/ 探到 .so）
  3) 或直接用官方预编译包：包内自带 librime，不依赖系统库：
     curl -fsSL $RAW_BASE/main/install.sh | bash"
    fi
    say "  librime：$librime（探测命中）"
    mkdir -p "$pkg/visitor/lib"
    # 包内一律规范名 librime.so.1（游客端 dylib.rs 的候选表两种名字都会试）。
    cp -L "$librime" "$pkg/visitor/lib/librime.so.1"
    # ldd 也要 PATH 里的 ld.so 能找到 librime；对直接路径调用没问题。
    local dep
    while IFS= read -r dep; do
      [ -f "$dep" ] || continue
      case "$(basename "$dep")" in
        libc.so*|libm.so*|libstdc++.so*|libgcc_s.so*|libpthread.so*|libdl.so*|librt.so*|ld-linux*) continue ;;
      esac
      cp -L "$dep" "$pkg/visitor/lib/"
    done < <(ldd "$librime" 2>/dev/null | awk '/=> \//{print $3}')
    # patchelf 就绪检查前置：缺了就明确报，别等到改写一半才挂。
    command -v patchelf >/dev/null 2>&1 \
      || die "patchelf 没装，没法改写包内 .so 的 rpath。" \
  "补装：sudo apt-get install -y patchelf（有 root 时第 1 步已装，这里再确认一遍），然后重跑。"
    local so
    for so in "$pkg/visitor/lib/"*.so*; do
      [ -f "$so" ] || continue
      patchelf --remove-rpath "$so" 2>/dev/null || true
      patchelf --set-rpath '$ORIGIN' "$so" 2>/dev/null \
        || die "patchelf 改写 $so 失败。" "确认已装 patchelf，然后重跑（只会重摆目录）。"
    done
    # ldd 冒烟：包内 librime.so.1 自己的依赖此时必须能解析（解析不到说明闭包没拷全）。
    if ldd "$pkg/visitor/lib/librime.so.1" 2>&1 | grep -q 'not found'; then
      say "  ${C_YEL}[!]${C_END} 包内 librime 缺依赖（上面 ldd 列出 not found 的），运行期会回落系统库。"
    fi
    patchelf --add-rpath '$ORIGIN/lib' "$pkg/visitor/sanguai-visitor" 2>/dev/null || true
    if [ -f "$pkg/visitor/rime_probe" ]; then
      patchelf --add-rpath '$ORIGIN/lib' "$pkg/visitor/rime_probe" 2>/dev/null || true
    fi
  fi


  # 控制层、启动脚本、许可与第三方声明。
  cp "$src/control_layer/main.py" "$src/control_layer/README.md" "$pkg/control_layer/" 2>/dev/null \
    || die "源码里找不到 control_layer/main.py。" "确认版本正确，或删掉 $WORK_DIR/src 重拉。"
  cp "$src/scripts/linux-package/start.sh" "$src/scripts/linux-package/README.txt" "$pkg/" 2>/dev/null \
    || die "源码里找不到 scripts/linux-package/start.sh。" "确认版本正确，或删掉 $WORK_DIR/src 重拉。"
  cp "$src/LICENSE" "$pkg/" 2>/dev/null || true
  cp "$src"/visitor/licenses/* "$pkg/third-party/" 2>/dev/null || true
  chmod +x "$pkg/start.sh" "$pkg/visitor/rime_probe" "$pkg/visitor/sanguai-visitor" \
    "$pkg/merchant/sanguai-merchant" "$pkg/server/sanguai-server" "$pkg/support/sanguai-support" 2>/dev/null || true

  # 先对四个可执行文件跑 ldd，缺库就别装。
  local elf missing=0
  for d in visitor merchant server support; do
    case "$d" in
      visitor)  elf="sanguai-visitor" ;;
      merchant) elf="sanguai-merchant" ;;
      server)   elf="sanguai-server" ;;
      support)  elf="sanguai-support" ;;
    esac
    if ldd "$pkg/$d/$elf" 2>&1 | grep -q 'not found'; then
      missing=1
      say "  ${C_RED}[X]${C_END} $d/$elf 缺共享库："
      ldd "$pkg/$d/$elf" 2>&1 | grep 'not found' | sed 's/^/      /'
    fi
  done
  [ "$missing" -eq 0 ] || die "有可执行文件找不到共享库。" "补装第 1 步依赖后重跑（编译结果还在）。"
  ok "发布目录摆好：$pkg"
  STAGED_PKG="$pkg"
}

# ---------- 预编译方式 -------------------------------------------------------
# 预编译包候选：命名由 .github/workflows/build-linux.yml 固定。
# 下载地址是可以直接拼出来的（releases/download/<tag>/<asset>），不需要 API。
prebuilt_candidates() {
  printf '%s\n' \
    "SanXiaoYao-Linux-$1.tar.gz" \
    "SanXiaoYao-Linux-$1.tgz"
}

prebuilt_url() { printf '%s/%s/%s\n' "$DL_BASE" "$1" "$2"; }

# 资产是否存在：GitHub 对已发布资产 302 到 S3，HEAD 比 GET 便宜。
asset_exists() {
  local code
  code="$(curl -fsS -I -L -o /dev/null -w '%{http_code}' --max-time 20 "$1" 2>/dev/null)" || return 1
  case "$code" in 200|206|302|303|307|308) return 0 ;; *) return 1 ;; esac
}

# 可选：拿 Release 里的 SHA-256。只有 API 正常时才有；失败不影响安装（显式版本
# 模式本来就不依赖 API）。空输出 = 没有记录。
release_digest_for() {
  api_get "$API_BASE/releases/tags/$1" 8 \
    | python3 -c 'import json,sys
try: d=json.load(sys.stdin)
except Exception: sys.exit(0)
for a in d.get("assets") or []:
    if a.get("name")==sys.argv[1]:
        print(a.get("digest") or ""); break' "$2" 2>/dev/null
}

download_prebuilt() {
  step "第 3 步：下载官方预编译包（不装 Rust、不编译）"
  local tag="${1:-${RESOLVED_REF:-}}"
  [ -n "$tag" ] || die "内部错误：预编译模式没拿到版本号。" "带 --version vX.Y.Z 重跑。"

  # 找包：直接按固定命名拼 URL，HEAD 探测。显式 --version 不查 API，
  # 避免 GitHub 匿名 API 限流（每小时 60 次，共用出口很快就 403）。
  local name url cand found=0
  while IFS= read -r cand; do
    url="$(prebuilt_url "$tag" "$cand")"
    if asset_exists "$url"; then name="$cand"; found=1; break; fi
  done < <(prebuilt_candidates "$tag")

  if [ "$found" -eq 0 ]; then
    if [ "$EXPLICIT_PREBUILT" -eq 1 ]; then
      die "版本 ${tag} 的 Release 里没有官方 Linux 预编译包（试过：$(prebuilt_candidates "$tag" | paste -sd' / ' -)）。" \
"1) 发布页确认这个版本有没有 Linux 包：https://github.com/$REPO_SLUG/releases/tag/${tag}
2) 换最新版：去掉 --version 重跑；
3) 或改用源码编译：加 --source。"
    fi
    warn "版本 ${tag} 没有预编译包，自动改为源码编译。"
    USE_PREBUILT=0
    return 1
  fi
  say "  安装包：$name（版本 $tag）"
  say "  下载地址：$url"

  local digest=""
  digest="$(release_digest_for "$tag" "$name")" || true

  local tmp tmp_root="${TMP_ARG:-${TMPDIR:-/tmp}}"
  # --tmp-dir 指向的新目录可能还不存在，先建父目录再 mktemp。
  if [ ! -d "$tmp_root" ]; then
    mkdir -p "$tmp_root" 2>/dev/null || true
  fi
  tmp="$(mktemp -d "$tmp_root/sanguai-install.XXXXXX" 2>/dev/null)" \
    || die "建不了临时目录（$tmp_root 不存在或不可写）。" \
"1) 用 --tmp-dir 指定可写且有空间的目录，例如 --tmp-dir /data/tmp；
2) df -h 确认该目录至少 1GB。"
  mkdir -p "$tmp" 2>/dev/null || die "临时目录建好了但不可写：$tmp" "换 --tmp-dir。"
  local free_kb
  free_kb="$(df -k "$tmp" 2>/dev/null | awk 'NR==2{print $4}')"
  if [ -n "$free_kb" ] && [ "$free_kb" -lt 700000 ]; then
    die "临时目录 $tmp 空间不够（$((free_kb / 1024)) MB，解压至少 700MB）。" \
"换大盘：... | bash -s -- --tmp-dir /data/tmp（df -h /data 确认 ≥1GB；预编译已是默认）。"
  fi

  say "  下载中（约 180MB，网速慢要等一会儿）……"
  local rc=0
  curl -fL --retry 3 --retry-delay 3 --connect-timeout 20 -o "$tmp/$name" "$url" || rc=$?
  if [ "$rc" -ne 0 ] || [ ! -s "$tmp/$name" ]; then
    die "下载失败（curl 退出码 $rc）。" \
"1) 网络：curl -I https://github.com；代理/镜像见前文；
2) 空间：df -h 确认临时目录 ≥400MB；
3) 也可浏览器手动下载：https://github.com/$REPO_SLUG/releases
4) 下载后重跑（脚本会自动重下）。"
  fi
  say "  下载完成：$(du -h "$tmp/$name" | awk '{print $1}')"

  local sha_ok=0
  if [ -n "$digest" ]; then
    local want got
    want="${digest#sha256:}"
    got="$(sha256sum "$tmp/$name" | awk '{print $1}')"
    if [ "$want" != "$got" ]; then
      die "安装包 SHA-256 对不上（可能下载损坏）。" \
"1) 删掉重跑（脚本会重下）；
2) 换网络再试；
3) 校验不过不要强行安装，安全第一。"
    fi
    sha_ok=1
    ok "SHA-256 校验通过（与 Release 记录一致）"
  else
    warn "没查到该 Release 的 SHA-256（API 限流或该版本未记录），跳过校验。"
  fi

  say "  解压中……"
  local unpack="$tmp/unpack"
  mkdir -p "$unpack"
  local log="$tmp/extract.err" unrc=0
  case "$name" in
    *.tar.gz|*.tgz)
      # --no-same-owner：容器 / 受限 root 里没有 CAP_CHOWN 时，tar 默认要把
      # 文件属主改成打包时的 uid（例如 1001），于是报
      #   tar: Cannot change ownership to uid 1001, gid 1001: Operation not permitted
      # 这不是包坏了，也不需要保留属主；跳过 chown 就能正常解压。
      tar --no-same-owner -xzf "$tmp/$name" -C "$unpack" 2>"$log" || unrc=$?
      ;;
    *.zip)
      python3 - "$tmp/$name" "$unpack" 2>"$log" <<'PY' || unrc=$?
import sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as z: z.extractall(sys.argv[2])
PY
      ;;
    *) die "不认识的安装包格式：$name" "改为源码方式（加 --source）。" ;;
  esac

  if [ "$unrc" -ne 0 ]; then
    say ""
    say "  解压工具的原始报错（原样保留）："
    if [ -s "$log" ]; then sed 's/^/    /' "$log"; else say "    （解压工具没有输出，退出码 $unrc）"; fi
    say ""
    if grep -qiE 'ownership|not permitted|chown|Operation not permitted' "$log" 2>/dev/null; then
      die "解压时改文件属主失败（tar 退出码 $unrc），不是安装包损坏。" \
"原因：当前环境不允许 chown（容器/受限 root 常见）。包本身是好的，重跑即可：
  1) 直接重跑同一条命令（本版本已自动加 tar --no-same-owner）；
  2) 仍不行就手动解压：tar --no-same-owner -xzf \"$tmp/$name\" -C 目标目录；
  3) 注意：脚本退出会把这处临时目录清掉，需要的话先 cp \"$tmp/$name\" 出来。${sha_ok:+（提示：SHA-256 已校验通过）}"
    elif grep -qiE 'no space|Cannot write|write error|disk full|ENOSPC' "$log" 2>/dev/null; then
      die "解压写盘失败（tar 退出码 $unrc）：磁盘空间不足或目录不可写。" \
"1) df -h 看空间（解压至少还要 700MB）；
2) 用 --tmp-dir 换到大盘目录后重跑；
3) 检查目标目录权限。"
    elif grep -qiE 'unexpected EOF|truncated|gzip: .*invalid|not in gzip format|Damaged' "$log" 2>/dev/null; then
      if [ "$sha_ok" -eq 1 ]; then
        die "解压失败（tar 退出码 $unrc），但 SHA-256 已校验通过——不是下载损坏。" \
"1) 换一个支持该压缩格式的解压工具后手动解压；
2) 把上面的原始报错发出来排查；
3) 也可改用源码方式（加 --source）。"
      else
        die "解压失败（tar 退出码 $unrc，像是包不完整/损坏）。" \
"1) 删掉临时目录重跑（脚本会重下并校验 SHA-256）；
2) 换网络再试；
3) 手动检查包：tar -tzf <安装包> | head"
      fi
    else
      die "解压失败（tar 退出码 $unrc，原因见上面的原始报错）。" \
"1) 按上面的原始报错对症处理（常见：空间不足、权限、压缩格式不支持）；
2) 也可改用源码方式（加 --source）。"
    fi
  fi

  STAGED_PKG="$unpack/SanXiaoYao-Linux"
  if [ ! -d "$STAGED_PKG" ]; then
    STAGED_PKG="$(find "$unpack" -mindepth 1 -maxdepth 1 -type d 2>/dev/null | head -n1)"
  fi
  if [ -z "${STAGED_PKG:-}" ] || [ ! -d "$STAGED_PKG" ]; then
    die "解压后找不到程序目录。" "把解压出来的目录结构发出来排查。"
  fi
  ok "解压完成：$STAGED_PKG"
  PKG_TMP_DIR="$tmp"
  return 0
}

# ---------- 安装到最终位置 --------------------------------------------------
install_tree() {
  step "第 7 步：装到 $PREFIX，并生成启动器"
  need_root_or_sudo
  local new="$PREFIX/current.new" old="$PREFIX/current.old"
  as_root mkdir -p "$PREFIX" || die "建不了 $PREFIX。" "检查权限，或换 --prefix 到可写目录。"
  as_root mkdir -p "$BIN_DIR" || die "建不了启动器目录 $BIN_DIR。" "检查权限，或换 --bin-dir 到可写目录。"
  as_root rm -rf "$new" "$old" 2>/dev/null || true
  as_root cp -a "$STAGED_PKG" "$new" || die "复制到 $new 失败。" "检查 $PREFIX 权限和磁盘空间。"
  if [ -d "$PREFIX/current" ]; then
    as_root mv "$PREFIX/current" "$old" || die "替换旧版本失败。" "手动删 $PREFIX/current 后重跑。"
  fi
  as_root mv "$new" "$PREFIX/current" || die "启用新版本失败。" "检查 $PREFIX 权限。"
  as_root rm -rf "$old" "$new" 2>/dev/null || true
  ok "程序文件就位：$PREFIX/current"

  # 数据目录单独放，系统目录只读也能跑。
  if as_root mkdir -p "$DATA_ROOT" 2>/dev/null; then
    if [ -n "$SUDO" ] && [ -n "${SUDO_USER:-}" ]; then
      as_root chown -R "$(id -u "$SUDO_USER"):$(id -g "$SUDO_USER")" "$DATA_ROOT" 2>/dev/null || true
    fi
    say "  数据目录：$DATA_ROOT（卸载默认保留）"
  else
    warn "数据目录 $DATA_ROOT 建不了，运行时改用用户目录 $HOME/.local/share/sanxiaoyao。"
  fi

  # 四个启动器：各自独立的数据子目录 + 配置目录；无图形环境时 server 自动无界面。
  local tmpbin
  tmpbin="$(mktemp -d 2>/dev/null)" || die "建不了临时目录。" "用 --tmp-dir 指定可用目录。"
  local n d exe label data hl
  while IFS='|' read -r n d exe label; do
    data="$DATA_ROOT/$n"
    if [ "$d" = "server" ]; then
      hl='if [ -z "${DISPLAY:-}" ] && [ -z "${WAYLAND_DISPLAY:-}" ]; then
  set -- --headless "$@"
fi'
    else
      hl="if [ -z \"\${DISPLAY:-}\" ] && [ -z \"\${WAYLAND_DISPLAY:-}\" ]; then
  echo \"提示：${label}需要图形桌面（DISPLAY / WAYLAND_DISPLAY 都没设置），窗口打不开。\" >&2
fi"
    fi
    cat > "$tmpbin/$n" <<SH
#!/usr/bin/env bash
# 《三小妖上岗》${label}启动器 —— 由 install.sh 生成，卸载时一并删除。
export SANXIAOYAO_DATA_DIR="$data"
export SANXIAOYAO_RIME_USER_DIR="$data/rime"
export SANXIAOYAO_CONFIG_DIR="\${XDG_CONFIG_HOME:-\$HOME/.config}/sanxiaoyao"
$hl
exec "$PREFIX/current/$d/$exe" "\$@"
SH
    as_root install -m 0755 "$tmpbin/$n" "$BIN_DIR/$n" \
      || die "写启动器 $BIN_DIR/$n 失败。" "检查 $BIN_DIR 权限，或换 --bin-dir。"
  done <<'TABLE'
sanguai-visitor|visitor|sanguai-visitor|游客端
sanguai-merchant|merchant|sanguai-merchant|商家端
sanguai-support|support|sanguai-support|客服端
sanguai-server|server|sanguai-server|后台服务
TABLE

  # 「一键起后台 + 控制层」入口（和 deb 包的 sanguai 一致）。
  cat > "$tmpbin/sanguai" <<SH
#!/usr/bin/env bash
# 《三小妖上岗》：起后台 + 控制层，Ctrl+C 一起退。
set -u
export SANXIAOYAO_DATA_DIR="$DATA_ROOT/server"
CTRL_CFG="$DATA_ROOT/control-layer-config.json"
"$PREFIX/current/server/sanguai-server" --headless &
srv=\$!
ctl=""
if [ -x "$PREFIX/current/control_layer/sanguai-control" ]; then
  "$PREFIX/current/control_layer/sanguai-control" --config "\$CTRL_CFG" &
  ctl=\$!
elif command -v python3 >/dev/null 2>&1; then
  python3 "$PREFIX/current/control_layer/main.py" --config "\$CTRL_CFG" &
  ctl=\$!
fi
trap 'kill "\$srv" \$ctl 2>/dev/null; wait "\$srv" "\$ctl" 2>/dev/null' INT TERM EXIT
echo "后台：http://127.0.0.1:\${SANGUAI_PORT:-8642}/healthz ；控制层：http://127.0.0.1:\${SANGUAI_CONTROL_PORT:-8650}/healthz"
echo "按 Ctrl+C 退出。"
wait "\$srv"
SH
  as_root install -m 0755 "$tmpbin/sanguai" "$BIN_DIR/sanguai" 2>/dev/null || true

  # 保存脚本副本，生成 sanguai-check / sanguai-uninstall。
  local self_src="${BASH_SOURCE[0]:-$0}" fetched=0
  case "$self_src" in
    /dev/fd/*|/proc/self/fd/*|"") ;;
    *) if [ -f "$self_src" ] && [ -r "$self_src" ] \
         && as_root install -m 0644 "$self_src" "$PREFIX/install.sh" 2>/dev/null; then fetched=1; fi ;;
  esac
  if [ "$fetched" -eq 0 ]; then
    if curl -fsSL --max-time 30 -o "$tmpbin/self.sh" "$RAW_BASE/${RESOLVED_REF}/install.sh" 2>/dev/null \
       && as_root install -m 0644 "$tmpbin/self.sh" "$PREFIX/install.sh" 2>/dev/null; then
      fetched=1
    fi
  fi
  # 2026-12-16 修（真机实装复现）：`curl | bash` 时 BASH_SOURCE 是 /dev/fd/*，
  # 脚本副本只能靠回源 curl 拿；网络一抖 fetched=0，sanguai-check / sanguai-uninstall
  # 就根本没生成，可横幅照样把它们列出来——用户敲 sanguai-uninstall 直接「未找到命令」。
  # 修法：副本没存成也要生成入口（运行时在线拉官方脚本），且后面统一做存在性自检。
  local chk_args="--prefix %q --bin-dir %q --data-dir %q"
  if [ "$fetched" -eq 1 ]; then
    # 启动器把安装路径原样传过去：启动器自身不读 .install-state，
    # 靠 install.sh 里按记录找回路径也行，但显式传参最稳（例如 root 装、普通用户跑）。
    printf '#!/usr/bin/env bash\nexec bash %q --check --prefix %q --bin-dir %q --data-dir %q\n' \
      "$PREFIX/install.sh" "$PREFIX" "$BIN_DIR" "$DATA_ROOT" > "$tmpbin/sanguai-check"
    printf '#!/usr/bin/env bash\nexec bash %q --uninstall --prefix %q --bin-dir %q --data-dir %q "$@"\n' \
      "$PREFIX/install.sh" "$PREFIX" "$BIN_DIR" "$DATA_ROOT" > "$tmpbin/sanguai-uninstall"
  else
    warn "脚本副本没保存成（curl|bash + 回源失败）；sanguai-check / sanguai-uninstall 改为运行时在线拉官方脚本。"
    printf '#!/usr/bin/env bash\n# 副本缺失，运行时拉官方脚本（需联网）。\nexec bash -c %q\n' \
      "curl -fsSL --connect-timeout 20 --max-time 60 $RAW_BASE/main/install.sh | bash -s -- --check --prefix '$PREFIX' --bin-dir '$BIN_DIR' --data-dir '$DATA_ROOT'" \
      > "$tmpbin/sanguai-check"
    printf '#!/usr/bin/env bash\n# 副本缺失，运行时拉官方脚本（需联网）。数据默认保留。\nexec bash -c %q\n' \
      "curl -fsSL --connect-timeout 20 --max-time 60 $RAW_BASE/main/install.sh | bash -s -- --uninstall --prefix '$PREFIX' --bin-dir '$BIN_DIR' --data-dir '$DATA_ROOT' \"\$@\"" \
      > "$tmpbin/sanguai-uninstall"
  fi
  as_root install -m 0755 "$tmpbin/sanguai-check" "$BIN_DIR/sanguai-check" \
    || warn "装 sanguai-check 失败（后面第 9 步会报）。"
  as_root install -m 0755 "$tmpbin/sanguai-uninstall" "$BIN_DIR/sanguai-uninstall" \
    || warn "装 sanguai-uninstall 失败（后面第 9 步会报）。"
  rm -rf "$tmpbin" 2>/dev/null || true

  # 安装记录：卸载据此找回所有路径。
  local state_tmp
  state_tmp="$(mktemp 2>/dev/null)" || state_tmp="$PREFIX/.install-state.tmp"
  cat > "$state_tmp" <<STATE
MODE=$MODE
INSTALL_ROOT=$PREFIX
BIN_DIR=$BIN_DIR
DATA_ROOT=$DATA_ROOT
WORK_DIR=$WORK_DIR
VERSION=$RESOLVED_REF
INSTALL_ROUTE=$( [ "$INSTALL_SOURCE" = "prebuilt" ] && echo prebuilt || echo source )
SOURCE=$INSTALL_SOURCE
COMMIT=${INSTALL_COMMIT:-unknown}
SCRIPT_SHA256=${SCRIPT_SELF_SHA256:-unknown}
INSTALLED_AT=$(date '+%Y-%m-%d %H:%M:%S')
INSTALLED_AT_EPOCH=$(date '+%s')
BINARIES=sanguai-visitor sanguai-merchant sanguai-support sanguai-server sanguai sanguai-check sanguai-uninstall
STATE
  as_root install -m 0644 "$state_tmp" "$STATE_FILE" || die "写安装记录失败。" "检查 $PREFIX 权限。"
  rm -f "$state_tmp"

  # 2026-12-16 修：BIN_DIR 不在 PATH 时提示（root 自定义 --bin-dir 也会踩）。
  # 只提示、不静默改任何 rc 文件。
  case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *) warn "$BIN_DIR 不在当前 PATH；新开终端前先执行（或写进 ~/.bashrc）："
       say "    export PATH=\"$BIN_DIR:\$PATH\""
       say "  （撤销方法：删掉 ~/.bashrc 里对应那行 export 即可。）" ;;
  esac
  ok "启动器：$BIN_DIR（sanguai-visitor / merchant / support / server / sanguai / sanguai-check / sanguai-uninstall）"
}

# ---------- 自检（复用发布包标准 start.sh --check） --------------------------
selftest_pkg() {
  local pkg="$1" rc=0
  [ -d "$pkg" ] || die "找不到程序目录 $pkg。" "先安装再自检。"
  step "第 8 步：自检（发布包标准：start.sh --check）"
  [ -x "$pkg/start.sh" ] || die "包里缺 start.sh，无法按标准自检。" \
"删掉 $WORK_DIR/src 重拉源码，或用预编译包重装（默认模式）。"

  # 2026-12-16 修：socks5h 代理环境下探活失败（urllib/curl 不认 socks5h）。
  # 对 localhost 探活一律绕开代理：设置 no_proxy（兼容大小写两种变量）。
  local probe_env=(env)
  probe_env+=("no_proxy=${NO_PROXY:-127.0.0.1,localhost}")
  probe_env+=("NO_PROXY=${NO_PROXY:-127.0.0.1,localhost}")
  if [ -n "${http_proxy:-}${https_proxy:-}${all_proxy:-}${HTTP_PROXY:-}${HTTPS_PROXY:-}${ALL_PROXY:-}" ]; then
    warn "检测到代理环境变量，自检对 127.0.0.1 已加 no_proxy 绕行。"
  fi
  "${probe_env[@]}" bash "$pkg/start.sh" --check || rc=$?
  if [ "$rc" -ne 0 ]; then
    warn "start.sh --check 报失败（上面有明细）。程序已装好，修好环境后重跑：sanguai-check"
  fi

  # 追加一项：中文引擎探针（start.sh --check 不含）。有 rime_probe 才跑。
  if [ -x "$pkg/visitor/rime_probe" ]; then
    step "附加：中文引擎探针（包内 librime）"
    local probe_work logdir out err probe_rc=0
    probe_work="$(mktemp -d 2>/dev/null)"
    logdir="$(mktemp -d 2>/dev/null)"
    out="$logdir/probe.out"
    err="$logdir/probe.err"
    # 不接管道：管道会让 $? 变成 sed 的退出码，探针真失败了也看不出来。
    # 2026-12-16 修：装有系统 librime 插件（librime-plugin-*）的机器上，
    # 系统 rime-plugins 与包内 librime 符号冲突 → 隔离：清掉 RIME_* 环境变量、
    # 指定用户目录（插件按 user_dir 相对解析），并加 no_proxy 探活同款代理绕行。
    ( cd "$pkg/visitor" \
      && env -u SANXIAOYAO_RIME_LIB -u LD_LIBRARY_PATH \
         -u RIME_PLUGINS -u RIME_PLUGIN_DIR -u RIME_USER_DIR -u RIME_SHARED_DATA_DIR \
         -u XDG_DATA_HOME -u XDG_CONFIG_HOME \
         no_proxy="${NO_PROXY:-127.0.0.1,localhost}" \
         NO_PROXY="${NO_PROXY:-127.0.0.1,localhost}" \
         SANXIAOYAO_RIME_USER_DIR="$probe_work/user" \
         ./rime_probe "$probe_work" ) \
      >"$out" 2>"$err" || probe_rc=$?
    if [ -s "$out" ]; then sed 's/^/    /' "$out"; fi
    rm -rf "$probe_work" 2>/dev/null || true
    if [ "$probe_rc" -eq 0 ]; then
      # 探针 stderr 里会有 librime 自己的试加载日志（例如先试系统 rime 失败、
      # 再回落到包内 librime.so.1）。退出码 0 说明最终用的是包内引擎，
      # 这些日志只是过程记录，不能当错误吓用户。
      if [ -s "$err" ]; then
        say "    ${C_YEL}[i]${C_END} 以下为探针内部日志（可忽略：已回落到包内 librime，不影响结果）"
        sed 's/^/      /' "$err"
      fi
      ok "中文引擎探针通过（词库 + librime 都从包内加载）"
    else
      say "  ${C_RED}[X]${C_END} 中文引擎探针失败（退出码 $probe_rc）"
      if [ -s "$err" ]; then
        say "    探针 stderr（原样保留）："
        sed 's/^/      /' "$err"
      fi
      say "  怎么办（按顺序试，多半是第 1 条）："
      say "    1) 系统装了 librime-plugin-*（rime-plugins）会与包内 librime 符号冲突："
      say "       sudo apt-get remove -y 'librime-plugin-*' 后重跑 sanguai-check；"
      say "       不想卸载系统插件时，程序运行不受影响（探针失败≠引擎不可用）。"
      say "    2) 仍失败：跑 sanguai-check 看四项结论；"
      say "    3) 还不行：把上面输出发出来。"
      rc=1
    fi
    rm -rf "$logdir" 2>/dev/null || true
  else
    warn "包里没有 rime_probe，跳过中文引擎探针。"
  fi
  return "$rc"
}

# ---------- 模式：check ------------------------------------------------------
do_check() {
  step "体检（--check）：只看现状，不改系统"
  # 体检一般由启动器调用（不带 --prefix/--bin-dir），所以先按安装记录还原路径。
  local saved_prefix="$PREFIX" saved_bin="$BIN_DIR" saved_data="$DATA_ROOT"
  local record="$PREFIX/.install-state"
  if [ ! -f "$record" ]; then
    local search
    for search in "$HOME/.sanxiaoyao" "/opt/sanxiaoyao" "${XDG_DATA_HOME:-$HOME/.local/share}/sanxiaoyao" "/var/lib/sanxiaoyao"; do
      if [ -f "$search/.install-state" ]; then record="$search/.install-state"; break; fi
    done
  fi
  if [ -f "$record" ]; then
    local v
    v="$(awk -F= '$1=="INSTALL_ROOT"{sub($1"=","");print}' "$record")"; [ -n "$v" ] && PREFIX="$v"
    v="$(awk -F= '$1=="BIN_DIR"{sub($1"=","");print}' "$record")";      [ -n "$v" ] && BIN_DIR="$v"
    v="$(awk -F= '$1=="DATA_ROOT"{sub($1"=","");print}' "$record")";   [ -n "$v" ] && DATA_ROOT="$v"
    STATE_FILE="$record"
  fi
  say "  程序目录：$PREFIX"
  say "  启动器：  $BIN_DIR"

  if [ -f "$STATE_FILE" ]; then
    say ""
    say "  安装记录："
    sed 's/^/    /' "$STATE_FILE"
    local ver src
    ver="$(awk -F= '$1=="VERSION"{sub($1"=","");print}' "$STATE_FILE")"
    src="$(awk -F= '$1=="SOURCE"{sub($1"=","");print}' "$STATE_FILE")"
    [ -n "$ver" ] && ok "已安装：$ver（方式：${src:-未知}）"
  else
    warn "没找到安装记录（$STATE_FILE）。若装用别的 --prefix，请带上同一个再 --check。"
  fi

  [ -d "$PREFIX/current" ] || die "还没装（$PREFIX/current 不存在）。" \
"先安装：
  curl -fsSL $RAW_BASE/main/install.sh | bash
装好后自检：
  sanguai-check"

  step "启动器检查"
  local n
  for n in sanguai-visitor sanguai-merchant sanguai-support sanguai-server sanguai sanguai-check sanguai-uninstall; do
    if [ -x "$BIN_DIR/$n" ]; then ok "$BIN_DIR/$n"; else say "  ${C_RED}[X]${C_END} 缺 $BIN_DIR/$n"; fi
  done

  local rc=0
  selftest_pkg "$PREFIX/current" || rc=$?
  PREFIX="$saved_prefix"; BIN_DIR="$saved_bin"; DATA_ROOT="$saved_data"
  return "$rc"
}

# ---------- 模式：uninstall ------------------------------------------------
do_uninstall() {
  step "卸载（--uninstall）"
  # 不带参数卸载时（sanguai-uninstall 就是这样），先在常见位置找安装记录，
  # 否则会按默认路径找到空的程序目录、删不掉真正装的启动器。
  if [ ! -f "$STATE_FILE" ]; then
    local search
    for search in "$HOME/.sanxiaoyao" "/opt/sanxiaoyao" "${XDG_DATA_HOME:-$HOME/.local/share}/sanxiaoyao" "/var/lib/sanxiaoyao"; do
      if [ -f "$search/.install-state" ]; then STATE_FILE="$search/.install-state"; break; fi
    done
  fi
  if [ -f "$STATE_FILE" ]; then
    local v
    v="$(awk -F= '$1=="INSTALL_ROOT"{sub($1"=","");print}' "$STATE_FILE")"; [ -n "$v" ] && PREFIX="$v"
    v="$(awk -F= '$1=="BIN_DIR"{sub($1"=","");print}' "$STATE_FILE")";      [ -n "$v" ] && BIN_DIR="$v"
    v="$(awk -F= '$1=="DATA_ROOT"{sub($1"=","");print}' "$STATE_FILE")";   [ -n "$v" ] && DATA_ROOT="$v"
    v="$(awk -F= '$1=="WORK_DIR"{sub($1"=","");print}' "$STATE_FILE")";    [ -n "$v" ] && WORK_DIR="$v"
    say "  安装记录：$STATE_FILE"
  else
    warn "没有安装记录，按默认路径处理（可用 --prefix / --bin-dir 指定）。"
  fi

  step "1/5 停止正在运行的三小妖程序"
  local pid
  for pid in $(pgrep -f "$PREFIX/current" 2>/dev/null || true); do
    [ "$pid" = "$$" ] && continue
    as_root kill "$pid" 2>/dev/null || true
  done
  ok "已停止（没在运行也没关系）"

  step "2/5 删除启动器"
  local names=()
  if [ -f "$STATE_FILE" ]; then
    read -r -a names < <(awk -F= '$1=="BINARIES"{sub($1"=","");print}' "$STATE_FILE")
  fi
  [ "${#names[@]}" -gt 0 ] || names=(sanguai-visitor sanguai-merchant sanguai-support sanguai-server sanguai sanguai-check sanguai-uninstall)
  local n
  for n in "${names[@]}"; do
    case "$n" in
      sanguai-visitor|sanguai-merchant|sanguai-support|sanguai-server|sanguai|sanguai-check|sanguai-uninstall)
        if [ -e "$BIN_DIR/$n" ]; then
          as_root rm -f "$BIN_DIR/$n"
          say "  删了 $BIN_DIR/$n"
        fi ;;
    esac
  done

  step "3/5 删除程序目录（四端 + librime + 控制层）"
  case "$PREFIX" in
    ""|"/"|"/home"|"/usr"|"/usr/local"|"/opt"|"/etc"|"/root"|"/var"|"/var/lib")
      die "程序目录 $PREFIX 不安全，拒绝删除。" "检查 $STATE_FILE。" ;;
  esac
  if [ -d "$PREFIX" ]; then
    as_root rm -rf "$PREFIX" || die "删除 $PREFIX 失败。" "手动 sudo rm -rf $PREFIX"
    ok "删了 $PREFIX"
  else
    say "  $PREFIX 本来就不存在"
  fi

  step "4/5 删除源码与编译缓存（源码编制约 5GB）"
  case "$WORK_DIR" in
    ""|"/"|"/home"|"/usr"|"/opt"|"/etc"|"/root"|"/var"|"/tmp"|"$HOME"|"${XDG_CACHE_HOME:-$HOME/.cache}")
      warn "缓存路径看着不安全（$WORK_DIR），跳过；确认后手动 rm -rf。" ;;
    *)
      if [ -d "$WORK_DIR" ]; then
        rm -rf "$WORK_DIR" 2>/dev/null || as_root rm -rf "$WORK_DIR" 2>/dev/null || true
        ok "删了 $WORK_DIR"
      else
        say "  $WORK_DIR 不存在"
      fi ;;
  esac

  step "5/5 数据与配置"
  if [ "$PURGE" -eq 1 ]; then
    local dirs=("$DATA_ROOT")
    [ "$EUID_NOW" -ne 0 ] && dirs+=("${XDG_DATA_HOME:-$HOME/.local/share}/sanxiaoyao" "${XDG_CONFIG_HOME:-$HOME/.config}/sanxiaoyao")
    if [ -n "${SUDO_USER:-}" ]; then
      local uh
      uh="$(getent passwd "$SUDO_USER" | cut -d: -f6)"
      [ -n "$uh" ] && dirs+=("$uh/.local/share/sanxiaoyao" "$uh/.config/sanxiaoyao")
    fi
    for n in "${dirs[@]}"; do
      [ -e "$n" ] || continue
      case "$n" in ""|"/") continue ;; esac
      as_root rm -rf "$n" 2>/dev/null || true
      say "  删了 $n"
    done
    ok "聊天数据/配置已删除"
  else
    ok "程序已删干净；聊天数据/配置**保留**在："
    say "    $DATA_ROOT"
    say "    ~/.config/sanxiaoyao"
    say "  要连店铺、知识库、聊天记录一起删："
    say "    curl -fsSL $RAW_BASE/main/install.sh | bash -s -- --uninstall --purge"
  fi

  say ""
  say "卸载完成。若之前配过 systemd 开机自启，还要手动清："
  say "  sudo systemctl disable --now sanxiaoyao 2>/dev/null"
  say "  sudo rm -f /etc/systemd/system/sanxiaoyao.service"
  exit 0
}

# ---------- 交互选路线/版本（v0.7.0：脚本开头选，不是末尾）---------------------
# 原则：CI/无 tty/管道（curl|bash 且没给 -s --）绝不能卡住等输入——检测不到
# 可读 stdin + 可写 stderr 的交互环境就直接走默认（--yes 同效）。
# Ctrl-C 退出码 130；非法输入重问（最多 5 次，防脚本被挂着刷）。

interactive_choose() {
  # 显式参数都给全了（--route + --version），或 --yes，或没有交互终端 → 跳过菜单。
  if [ "$ASSUME_YES" -eq 1 ]; then
    say ""
    say "（--yes / 非交互环境：路线与版本走默认，不弹菜单。）"
    return 0
  fi
  if [ -n "$VERSION_ARG" ] && [ "$EXPLICIT_PREBUILT" -eq 1 ]; then
    say ""
    say "（路线与版本都已用参数指定，不弹菜单。）"
    return 0
  fi
  if ! { [ -t 0 ] && [ -t 2 ]; }; then
    say ""
    warn "没有交互终端（管道/CI）：路线与版本走默认，不弹菜单。"
    return 0
  fi
  # Ctrl-C：光标恢复 + 干净退出。
  trap 'printf "\n（已取消，未安装任何东西。）\n"; exit 130' INT

  # 检测旧版本：装过且不是 latest 就先说一声（装完还会再确认）。
  local installed_now
  installed_now="$(installed_version 2>/dev/null)" || installed_now=""
  if [ -n "$installed_now" ] && [ "${installed_now#unknown}" = "$installed_now" ]; then
    local latest_now
    latest_now="$(remote_latest_version 2>/dev/null)" || latest_now=""
    if [ -n "$latest_now" ] && [ "${installed_now#v}" != "${latest_now#v}" ]; then
      warn "当前已装 $installed_now，可升级到 $latest_now。"
      say "  升级（保数据、自动备份旧版）：加 --update 重跑，或继续安装也会覆盖到新版本。"
    fi
  fi

  say ""
  hr
  say "  欢迎安装《三小妖上岗》。先做两个选择（直接回车 = 用推荐项）："
  hr

  # ---- 1. 路线 ----
  if [ "$EXPLICIT_PREBUILT" -eq 0 ]; then
    local route=""
    local tries=0
    while [ -z "$route" ] && [ "$tries" -lt 5 ]; do
      tries=$((tries + 1))
      printf '  安装路线：\n'
      printf '    1) 预编译安装（推荐：快，约 3 分钟，直接用 GitHub Release 的包，不装 Rust 不编译）\n'
      printf '    2) 源码编译（慢，约 10~40 分钟 / 约 5GB 磁盘；需要 Rust 工具链，想改代码再选这条）\n'
      printf '  选 [1-2，回车=1]：'
      read -r route || { printf '\n'; exit 130; }
      case "$route" in
        ""|1) route=1 ;;
        2)    route=2 ;;
        *)    say "  ${C_YEL}[!]${C_END} 看不懂「${route}」，请输入 1 或 2（或直接回车）。"; route="" ;;
      esac
    done
    [ -n "$route" ] || { say "连续 5 次非法输入，按默认（预编译）继续。"; route=1; }
    USE_PREBUILT=$(( route == 1 ? 1 : 0 ))
    EXPLICIT_PREBUILT=1
  fi

  # ---- 2. 版本 ----
  if [ -z "$VERSION_ARG" ]; then
    # 拉可用版本列表（Release API 优先，失败回退 git 标签，再失败回退内置已知版本）。
    local ver_list="" default_ver="" pick
    ver_list="$(list_release_versions)" || ver_list=""
    default_ver="$(printf '%s\n' "$ver_list" | head -n1)"
    if [ -z "$default_ver" ]; then
      default_ver="$KNOWN_FALLBACK_VERSION"
      warn "拉不到版本列表（Release API 和 git 标签都失败，网络问题）："
      say "  回退到脚本内置已知版本 $KNOWN_FALLBACK_VERSION（若该版本预编译包已不存在，"
      say "  脚本会自动转源码编译；也可以 Ctrl-C 退出，加 --version 指定其它版本重跑）。"
      ver_list="$KNOWN_FALLBACK_VERSION"
    fi
    local choice="" tries=0
    while [ -z "$choice" ] && [ "$tries" -lt 5 ]; do
      tries=$((tries + 1))
      printf '  版本（最新在前；回车 = %s）：\n' "$default_ver"
      printf '%s\n' "$ver_list" | head -n 8 | sed 's/^/    /'
      local total; total="$(printf '%s\n' "$ver_list" | grep -c . || true)"
      [ "$total" -gt 8 ] && printf '    ……（共 %s 个，完整列表见 %s/releases）\n' "$total" "https://github.com/$REPO_SLUG"
      printf '  填版本号（如 v0.6.1）或回车用 %s：' "$default_ver"
      read -r pick || { printf '\n'; exit 130; }
      local norm_pick=""
      [ -n "$pick" ] && norm_pick="$(normalize_tag "$pick")"
      if [ -z "$pick" ]; then
        choice="$default_ver"
      elif printf '%s\n' "$ver_list" | grep -qx "$norm_pick"; then
        choice="$norm_pick"
      else
        say "  ${C_YEL}[!]${C_END} 列表里没有「${pick}」。请照上面的版本号填（v 开头），或直接回车。"
      fi
    done
    [ -n "$choice" ] || { say "连续 5 次非法输入，按默认版本（$default_ver）继续。"; choice="$default_ver"; }
    VERSION_ARG="$choice"
    RESOLVED_REF="$choice"
  fi
  trap - INT
  return 0
}

# Release 版本列表（最新在前，只列正式版）：Release API → git 标签 → 失败返回 1。
list_release_versions() {
  local json tags out
  json="$(latest_release_json)"
  if [ -n "$json" ]; then
    # 全量列表：/releases?per_page=30，逐个取 tag_name（python3 逐行解析）。
    out="$(api_get "$API_BASE/releases?per_page=30" 15 2>/dev/null \
      | python3 -c 'import json,sys
try: rs=json.load(sys.stdin)
except Exception: sys.exit(0)
for r in rs or []:
    print((r.get("tag_name") or "").strip())' 2>/dev/null | grep -v '^$' || true)"
    [ -n "$out" ] || out="$(json_get "$json" tag_name)"
    if [ -n "$out" ]; then
      printf '%s\n' "$out" | select_latest_tag >/dev/null 2>&1 || true
      # 排序：按语义版本从新到旧。
      printf '%s\n' "$out" \
        | python3 -c "$SEMVER_PY" sortkey 2>/dev/null | sort -rV | cut -f2- \
        | awk '!seen[$0]++'
      return 0
    fi
  fi
  tags="$(GIT_TERMINAL_PROMPT=0 git ls-remote --tags --refs "$REPO_URL" 2>/dev/null \
    | sed 's#.*refs/tags/##' | sed 's/\^{}$//')"
  if [ -n "$tags" ]; then
    printf '%s\n' "$tags" | select_latest_tag >/dev/null 2>&1 || true
    printf '%s\n' "$tags" \
      | python3 -c "$SEMVER_PY" classify 2>/dev/null | paste -d'\t' <(printf '%s\n' "$tags") - \
      | awk -F'\t' '$NF=="stable"{print $1}' \
      | python3 -c "$SEMVER_PY" sortkey 2>/dev/null | sort -rV | cut -f2- \
      | awk '!seen[$0]++'
    return 0
  fi
  return 1
}

# ---------- 版本比较 / 远端 latest / 老安装兜底（--check --version-only --update 共用） ----

# 安装记录定位（不带 --prefix 时按常见位置找；找不到返回 1）。
find_state_file() {
  [ -f "$PREFIX/.install-state" ] && { printf '%s\n' "$PREFIX/.install-state"; return 0; }
  local search
  for search in "$HOME/.sanxiaoyao" "/opt/sanxiaoyao" \
                "${XDG_DATA_HOME:-$HOME/.local/share}/sanxiaoyao" "/var/lib/sanxiaoyao"; do
    if [ -f "$search/.install-state" ]; then printf '%s\n' "$search/.install-state"; return 0; fi
  done
  return 1
}

state_field() { awk -F= -v k="$1" '$1==k{sub($1"=","");print}' "$2" 2>/dev/null; }

# 本机已装版本（优先安装记录；老安装没有记录 → 兜底按二进制目录探测，
# 探测不到返回空，调用方按「没装」处理，不许崩）。
installed_version() {
  local record ver
  record="$(find_state_file)" || record=""
  if [ -n "$record" ]; then
    ver="$(state_field VERSION "$record")"
    [ -n "$ver" ] && { printf '%s\n' "$ver"; return 0; }
  fi
  # 老安装兜底：目录名 / 包内 start.sh 附近没有版本信息时，
  # 从 git 标记不了就用「unknown」。目录带版本号的情况（旧包默认不带）。
  local root="$(dirname "$record")"
  [ -n "$record" ] || root="/opt/sanxiaoyao"
  [ -d "$root/current" ] || root="$HOME/.sanxiaoyao"
  if [ -d "$root/current" ]; then
    printf 'unknown(旧安装无记录)\n'
    return 0
  fi
  return 1
}

# 远端最新正式版（Release API → git 标签 → 失败返回 1）。
remote_latest_version() {
  resolve_version_noverbose
}

resolve_version_noverbose() {
  local json tag
  json="$(latest_release_json)"
  if [ -n "$json" ]; then
    tag="$(json_get "$json" tag_name)"
    if [ -n "${tag:-}" ]; then
      if printf '%s\t1\n' "$tag" | python3 -c "$SEMVER_PY" classify 2>/dev/null \
          | grep -qx stable; then
        printf '%s\n' "$tag"; return 0
      fi
    fi
  fi
  local tags
  tags="$(GIT_TERMINAL_PROMPT=0 git ls-remote --tags --refs "$REPO_URL" 2>/dev/null \
    | sed 's#.*refs/tags/##')"
  [ -n "$tags" ] || return 1
  tag="$(printf '%s\n' "$tags" | select_latest_tag)" || return 1
  printf '%s\n' "$tag"
}

# 语义版本比较：stdout 打印 newer / same / older / incomparable（远端 a 对比本机 b）。
compare_versions() {
  python3 -c '
import re, sys
VER = re.compile(r"^[vV]?(\d+)(?:\.(\d+))?(?:\.(\d+))?(?:\.(\d+))?$")
def norm(t):
    m = VER.match((t or "").strip().split("+",1)[0])
    if not m: return None
    g = [int(x) if x else 0 for x in m.groups()]
    while len(g) > 3 and g[-1] == 0: g.pop()
    return tuple(g)
a, b = norm(sys.argv[1]), norm(sys.argv[2])
if a is None or b is None: print("incomparable")
elif a == b: print("same")
elif a > b: print("newer")
else: print("older")
' "$1" "$2" 2>/dev/null || echo incomparable
}

# 升级命令提示（可复制粘贴）。
upgrade_hint() {
  printf 'curl -fsSL %s/main/install.sh | bash -s -- --update' "$RAW_BASE"
}

# ---------- 模式：version-only / update -------------------------------------
do_version_only() {
  local cur latest rel
  cur="$(installed_version)" || cur=""
  latest="$(remote_latest_version)" || latest=""
  if [ -z "$latest" ]; then
    warn "查不到远端最新版本（网络问题或 GitHub 限流，稍后再试）。"
    exit "$EXIT_QUERY_FAIL"
  fi
  if [ -z "$cur" ]; then
    say "本机未安装；远端最新正式版：$latest"
    say "安装：$(upgrade_hint)"
    exit "$EXIT_HAS_UPDATE"
  fi
  case "$cur" in unknown*) rel=incomparable ;; *) rel="$(compare_versions "$latest" "$cur")" ;; esac
  case "$rel" in
    newer)
      say "有新版本：$latest（当前 $cur）"
      say "升级（可直接复制粘贴）："
      say "  $(upgrade_hint)"
      exit "$EXIT_HAS_UPDATE" ;;
    same|older)
      # older：本机比远端 latest 还新（预发布/自编译）——按最新处理。
      ok "已是最新：$cur（远端 latest 为 $latest）"
      exit "$EXIT_UP_TO_DATE" ;;
    *)
      say "本机版本 $cur 与远端 $latest 没法自动比较（旧安装或非标准版本号）。"
      say "远端最新正式版是 $latest；确认要升级就执行："
      say "  $(upgrade_hint)"
      exit "$EXIT_HAS_UPDATE" ;;
  esac
}

do_update() {
  step "升级（--update）：拉最新正式版重装，数据/配置保留"
  local record
  record="$(find_state_file)" || record=""
  if [ -n "$record" ]; then
    # 复用安装时的路径（升级必须装回原处，否则入口和数据对不上）。
    local v
    v="$(state_field INSTALL_ROOT "$record")"; [ -n "$v" ] && PREFIX="$v"
    v="$(state_field BIN_DIR "$record")";      [ -n "$v" ] && BIN_DIR="$v"
    v="$(state_field DATA_ROOT "$record")";    [ -n "$v" ] && DATA_ROOT="$v"
    v="$(state_field WORK_DIR "$record")";     [ -n "$v" ] && WORK_DIR="$v"
    # 2026-12-17 修：升级必须把安装记录写回「原安装根」。
    # STATE_FILE 在脚本开头按默认前缀定死，自定义 --prefix 升级时会写去
    # /opt/sanxiaoyao（目录不存在→报错），原记录不更新→下次 --check 仍提示升级。
    STATE_FILE="$PREFIX/.install-state"
    v="$(state_field VERSION "$record")"
    if [ -n "$v" ] && [ "${v#v}" != "${RESOLVED_REF#v}" ]; then
      warn "当前 $v → 升级到 $RESOLVED_REF"
    fi
  else
    warn "没有安装记录（老安装）。按默认路径升级；装在别处的请加 --prefix/--bin-dir 指回原处。"
  fi

  # 幂等：已是最新就不重装（除非显式 --version）。
  local cur latest
  cur="$(installed_version)" || cur=""
  latest="$RESOLVED_REF"
  if [ -z "$VERSION_ARG" ] && [ -n "$cur" ] && [ "$cur" = "$latest" ]; then
    ok "已是最新（$cur），无需升级。想强制重装：加 --version $cur"
    exit "$EXIT_UP_TO_DATE"
  fi

  # 交互确认（有终端才问；非交互/CI/管道直接装）。--update 默认即升级，回车=继续。
  if [ "$ASSUME_YES" -eq 0 ] && [ -t 0 ]; then
    printf '继续升级到 %s？[Y/n] ' "$RESOLVED_REF" >&2
    local reply=""
    if IFS= read -r reply </dev/tty 2>/dev/null; then :; else reply="y"; fi
    case "$reply" in n*|N*) die "已取消（未做任何改动）。单独查版本可用：--check --version-only";; esac
  fi

  # 备份旧版本目录（升级失败回滚用）。
  local backup=""
  if [ -d "$PREFIX/current" ]; then
    backup="$PREFIX/backup-$(date '+%Y%m%d-%H%M%S')"
    say "  升级前备份：$PREFIX/current → $backup"
    as_root cp -a "$PREFIX/current" "$backup" || die "备份失败，为安全起见不继续升级。" \
"手动备份后重跑：
  sudo cp -a $PREFIX/current $PREFIX/backup-manual
回滚方法（升级出问题时）：
  sudo rm -rf $PREFIX/current && sudo mv $backup $PREFIX/current"
  fi

  # 升级沿用原路线（记录里有就用记录的；默认预编译）。
  if [ -n "$record" ]; then
    local r; r="$(state_field INSTALL_ROUTE "$record")"
    case "$r" in
      source)   [ "$EXPLICIT_PREBUILT" -eq 0 ] && { USE_PREBUILT=0; EXPLICIT_PREBUILT=1; } ;;
      prebuilt) [ "$EXPLICIT_PREBUILT" -eq 0 ] && { USE_PREBUILT=1; EXPLICIT_PREBUILT=1; } ;;
    esac
  fi

  # 走正常安装流程（install_tree 会先 mv current → current.old，数据目录不动）。
  if ! main_install_update; then
    # 失败回滚。
    if [ -n "$backup" ] && [ -d "$backup" ] && [ ! -d "$PREFIX/current" ]; then
      warn "升级失败，回滚到旧版本……"
      as_root mv "$backup" "$PREFIX/current" && ok "已回滚：$PREFIX/current"
    fi
    die "升级失败（已回滚则用旧版本继续跑）。" "查看上面报错；旧备份在：${backup:-无}。"
  fi
  # 成功：清掉刚做的备份前先保留一代，等下次升级再轮换删旧。
  local old_bak
  old_bak="$(ls -1dt "$PREFIX"/backup-* 2>/dev/null | sed -n '3,$p')"
  [ -n "$old_bak" ] && as_root rm -rf $old_bak 2>/dev/null || true
  ok "升级完成：$RESOLVED_REF（数据/配置未动，旧备份保留在 ${backup:-无}）"
  exit 0
}

# 供 do_update 复用主安装流程（版本已定；交互确认在 do_update 已做过，
# 这里不再弹菜单/确认，直接装）。
main_install_update() {
  ASSUME_YES=1
  VERSION_ARG="$RESOLVED_REF"
  main_install
}

# ---------- 主流程 -----------------------------------------------------------
main_install() {
  step "第 0 步前：选路线与版本（有终端时弹菜单；无终端/CI 走默认）"
  interactive_choose
  check_system
  install_deps
  setup_ime
  net_probe

  if [ -n "${RESOLVED_REF:-}" ] && [ -n "$VERSION_ARG" ]; then
    # 交互菜单已选好（或参数已给），直接采用；不再查 API（显式版本口径）。
    RESOLVED_REF="$(normalize_tag "$VERSION_ARG")"
  else
    RESOLVED_REF="$(resolve_version)" || die "取不到版本号（Release API 和 git 标签都失败）。" \
"1) 直接指定版本（不需要 API）：... | bash -s -- --version vX.Y.Z
2) 配 GitHub Token 提高 API 配额（每分钟 60 次 → 5000 次/小时）：
     export GITHUB_TOKEN=ghp_xxxxxxxx（或 GH_TOKEN，只读公开仓库的 fine-grained token 即可）
3) 网络恢复后重跑；
4) 发布页核对：https://github.com/$REPO_SLUG/releases"
  fi

  step "准备安装 ${PROG_NAME} ${RESOLVED_REF}"
  say "  版本：    $RESOLVED_REF"
  say "  程序目录：$PREFIX"
  say "  启动器：  $BIN_DIR"
  say "  数据目录：$DATA_ROOT"
  say "  缓存目录：$WORK_DIR"
  say "  方式：    $( [ "$USE_PREBUILT" -eq 1 ] && echo '官方预编译包（不编译）' || echo '源码 + 本机编译' )"
  say "  输入法：  ${IME_SUMMARY:-未配置（不影响四端）}"

  local old_ver=""
  if [ -f "$STATE_FILE" ]; then
    old_ver="$(awk -F= '$1=="VERSION"{sub($1"=","");print}' "$STATE_FILE")"
    if [ -n "$old_ver" ] && [ "${old_ver#v}" != "${RESOLVED_REF#v}" ]; then
      warn "检测到旧版本 $old_ver，可升级到 $RESOLVED_REF（数据和配置保留，自动备份旧版）。"
    fi
  fi

  INSTALL_SOURCE="source"
  INSTALL_COMMIT=""
  SCRIPT_SELF_SHA256="$(sha256sum "${BASH_SOURCE[0]:-$0}" 2>/dev/null | awk '{print $1}')"
  [ -n "$SCRIPT_SELF_SHA256" ] || SCRIPT_SELF_SHA256="unknown(管道运行无法取脚本文件)"
  STAGED_PKG=""
  PKG_TMP_DIR=""
  if [ "$USE_PREBUILT" -eq 1 ]; then
    if download_prebuilt "$RESOLVED_REF"; then
      INSTALL_SOURCE="prebuilt"
      INSTALL_COMMIT="$(api_get "$API_BASE/releases/tags/$RESOLVED_REF" 8 2>/dev/null \
        | python3 -c 'import json,sys
try: d=json.load(sys.stdin)
except Exception: sys.exit(0)
print((d.get("target_commitish") or "unknown").strip())' 2>/dev/null || true)"
      [ -n "$INSTALL_COMMIT" ] || INSTALL_COMMIT="unknown(未查到)"
    else
      INSTALL_SOURCE="source"
    fi
  fi

  if [ "$USE_PREBUILT" -eq 0 ]; then
    ensure_git
    # 第 3 步 Rust 在前、第 4 步克隆在后，和屏幕上的步骤编号一致。
    ensure_rust
    clone_source "$RESOLVED_REF"
    build_from_source
    stage_source_package
    INSTALL_SOURCE="source"
  fi

  [ -n "${STAGED_PKG:-}" ] || die "没拿到可安装的程序目录。" "把上面的输出发出来排查。"
  install_tree

  if [ "$WANT_SELFTEST" -eq 1 ]; then
    selftest_pkg "$PREFIX/current" || true
  else
    warn "按 --no-selftest 跳过自检；之后可手动 sanguai-check。"
  fi

  # 预编译模式的临时下载/解压目录用过就清。
  if [ -n "${PKG_TMP_DIR:-}" ] && [ -d "$PKG_TMP_DIR" ]; then
    case "$PKG_TMP_DIR" in
      /tmp/*|"${TMPDIR:-/tmp}"/*|"${TMP_ARG%/}"/*) rm -rf "$PKG_TMP_DIR" 2>/dev/null || true ;;
    esac
  fi

  # 2026-12-16 修（真机实装复现）：横幅里列的每条命令，装完必须真的存在、可执行。
  # 这是「假成功」同源缺陷：宣称可用但实际不可用（用户敲 sanguai-uninstall 直接未找到命令）。
  # 任何一条缺失 → 打 [X] + 补救办法 → 不打横幅、以非 0 退出。
  step "第 9 步：命令入口自检（横幅里列的每条都要真的能用）"
  declare -a missing=()
  local n
  for n in sanguai-check sanguai sanguai-server sanguai-visitor sanguai-merchant sanguai-support sanguai-uninstall; do
    if [ -x "$BIN_DIR/$n" ]; then
      say "  [√] $n"
    else
      say "  ${C_RED}[X] $n 缺失（$BIN_DIR/$n 不存在或不可执行）${C_END}"
      missing+=("$n")
    fi
  done
  if [ "${#missing[@]}" -gt 0 ]; then
    die "命令入口自检未通过：${missing[*]}" \
"程序本体已装好（$PREFIX/current），只是入口没摆全。补救：
  1) 重跑安装（入口会被重新生成）：
     curl -fsSL $RAW_BASE/main/install.sh | bash
  2) 或手动补单个入口：把 $PREFIX/install.sh 的 --check/--uninstall 包装成脚本放进 $BIN_DIR。
  3) 确认 $BIN_DIR 在 PATH 里：echo \$PATH | grep -q '$BIN_DIR' || export PATH='$BIN_DIR:\$PATH'（可写进 ~/.bashrc 后 source 一下）。" 1
  fi
  ok "7 条命令入口全部就位：$BIN_DIR"

  step "装好了！日常就用这几条"
  say "  自检：        ${C_GRN}sanguai-check${C_END}"
  say "  起后台+控制层：${C_GRN}sanguai${C_END}（Ctrl+C 退出；无桌面自动无界面；端口 8642 / 8650）"
  say "  只起后台：    ${C_GRN}sanguai-server${C_END}"
  say "  游客端：      ${C_GRN}sanguai-visitor${C_END}（要图形桌面）"
  say "  商家端：      ${C_GRN}sanguai-merchant${C_END}（要图形桌面）"
  say "  客服端：      ${C_GRN}sanguai-support${C_END}（要图形桌面）"
  say "  看后台活着：  curl http://127.0.0.1:8642/healthz"
  say "  卸载：        ${C_GRN}sanguai-uninstall${C_END}（数据保留；--purge 连数据一起删）"
  say ""
  say "  安装记录：$STATE_FILE"
  say "  出问题先跑 sanguai-check，把最后 20 行发出来即可。"
  say ""
  say "  提示：首次登录 admin / admin123 后请立刻改密码；应用 Token 默认 sanguai-demo，正式用请改。"
  if have_root; then
    say ""
    say "  开机自启（可选）：把下面存成 /etc/systemd/system/sanxiaoyao.service，User= 填实际用户："
    say "    [Unit]"
    say "    Description=三小妖上岗 后台+控制层"
    say "    After=network.target"
    say "    [Service]"
    say "    ExecStart=$BIN_DIR/sanguai"
    say "    Restart=on-failure"
    say "    User=你的用户名"
    say "    [Install]"
    say "    WantedBy=multi-user.target"
    say "  然后：sudo systemctl daemon-reload && sudo systemctl enable --now sanxiaoyao"
  fi
  say ""
  hr
  say "  ${C_GRN}安装结束。${C_END}"
}

# --check --version-only：只做版本对比，不走体检流程（在此短路）。
if [ "$VERSION_ONLY" -eq 1 ]; then
  do_version_only
fi

case "$MODE" in
  install)   main_install ;;
  check)     do_check ;;
  version-only) do_version_only ;;
  uninstall) do_uninstall ;;
  update)
    if [ -n "$VERSION_ARG" ]; then
      RESOLVED_REF="$(normalize_tag "$VERSION_ARG")"
    else
      RESOLVED_REF="$(resolve_version)" || {
        warn "没拉到线上最新版本，回退到内置 $KNOWN_FALLBACK_VERSION。"
        RESOLVED_REF="$KNOWN_FALLBACK_VERSION"
      }
    fi
    do_update ;;
esac
