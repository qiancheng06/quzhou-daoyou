# v0.6.1 六项修复 · 验证脚本

三个脚本对着**CI 构建出的 server 包**跑（本机不编译 release）：

```bash
# 1. 取 CI 产物（GitHub Actions → Build Linux → sanguai-server-linux artifact）
#    解包后进入 server 目录，起服务（headless）：
SANGUAI_PORT=8642 ./sanguai-server --headless > server.log 2>&1 &

# 2. P0 默认 token 开箱即连（无需任何环境变量）
./verify-token.sh

# 3. P1 客服口令（首开横幅 + 管理员重置 + 新口令登录）
ADMIN_PWD=<后台管理员密码> ./verify-kefu.sh   # 脚本里两处占位符替换后执行

# 4. P2 问答优先级（新词条压过旧泛化词条）
TECHANG_MERCHANT_TOKEN=<商家token> ./verify-qa-priority.sh
```

单测证据（本机 FORCE_LOCAL_BUILD 最小范围，跑完即删 target/）：

- `cargo test -p sanguai-domain --lib` → 12 passed（含 P2 三个新测试：
  newer_specific_entry_beats_older_generic_entry /
  tie_on_score_and_specificity_goes_to_newer_entry /
  top_matches_orders_by_specificity_then_recency）
- `cargo test -p sanguai-infrastructure --lib` → 148 passed（含 P2 接单回收
  五个新测试：idle_beyond_timeout_is_reaped /
  active_session_with_old_claim_ms_is_not_reaped /
  visitor_message_refreshes_activity_and_prevents_reap /
  refresh_activity_ignores_closed_and_unknown_pseudo /
  claim_timeout_config_clamps_bad_values + reap_uses_configured_env_timeout）
- `cargo check -p sanguai-server -p sanguai-visitor -p sanguai-merchant -p sanguai-support`
  → Finished（四端编译通过，含 P0/P1 的 GUI 改动）
- 控制层：`python3 -I main.py --selftest` → SELFTEST OK；带
  SANGUAI_BUILD_VERSION=v0.6.1-ci 启动 → 启动横幅 + kefu 指引块打印正常；
  VERSION 注入与回退（0.6.1）验证通过。
- 磁盘：跑完删除 target/（61M），cargo registry 为 12/03 既有缓存（285M，非本次新增）。

版本注入：打 tag（如 v0.6.1）或 workflow_dispatch 手动触发并填 version。
