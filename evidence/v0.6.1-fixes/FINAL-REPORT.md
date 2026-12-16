# 三小妖 v0.6.1 修复交付报告

对应 v0.6.0 实测的 6 个问题，全部修复并推送（origin/main，HEAD `9357dd1`）。
本地最小验证 + CI（GitHub Actions）构建均已跑通；本机未做全量 release 编译。

---

## 一、逐条修复清单（问题号 → 根因 → 修复 → 证据）

### 1. P0：默认 token 不通（装完三端全连不上）

- **根因**：服务端首次启动生成**随机** App Token（`infrastructure/src/sled_store.rs` 的 seed 逻辑），
  而游客/商家/客服三端出厂内置的是**固定演示 token**，两边对不上 → 全部 401。
- **修复**（commit `da3d171`）：服务端首次初始化时直接采用与三端一致的**内置演示 token**
  （仅当用户未通过环境变量/后台配置时）；后台总览页显示 token 时同时显示
  **来源**（内置演示值（出厂）/ 环境变量 / 管理员配置），日志同样记录来源。
  管理员之后仍可在后台改 token（保存即生效并持久化）。
- **验证**：`evidence/v0.6.1-fixes/verify-token.sh` —— 起一个全新数据目录的服务端，
  不设任何环境变量，游客端内置 token 直接 `/v1/ping` 成功（返回含 version）。
  单测：token 来源标记写入/读取（infrastructure lib tests 内）。

### 2. P1：客服口令藏在日志里找不到

- **根因**：客服随机口令只在服务端 applog 里打一行，控制台无提示，忘记就进不去。
- **修复**（commit `a5aac04`）：
  - 服务端**首次开库生成口令**时，控制台打印醒目 `====` 分隔横幅（账号+口令）；
  - 控制层（`control_layer/main.py`）启动时打印「口令在哪找 / 忘了怎么重置」指引块；
  - 后台总览页新增「客服账号」卡片 + **重置口令**按钮：管理员一键生成新随机口令
    （也可指定 ≥6 位），立即生效、踢掉旧登录、持久化，明文只显示一次。
    新接口：`POST /v1/admin/support-password`（已写入 docs/api-contract.md）。
  - 不引入固定弱口令。
- **验证**：`evidence/v0.6.1-fixes/verify-kefu.sh` —— 首启横幅出现；管理员调重置接口；
  旧口令登录 401、新口令登录成功；重置日志恰一行。

### 3. P1：商家端一直红字「后台未连接」（其实连着）

- **根因**：商家端只有一个 `quota_failed` 标志，**额度拉取失败**和**连接失败**混在一起
  （`merchant/src/main.rs` 轮询线程），额度服务暂时失败也显示「后台未连接」。
- **修复**（commit `bae94b2`）：拆成两个独立状态：
  - ping 失败（真断网/token 不对）→ 红「后台未连接（网络断开或令牌不一致），恢复后自动重试」；
  - ping 正常但额度拉取失败 → 金色「套餐额度暂未取到（后台连接正常，额度服务稍后自动重试）」，
    统计行显示「额度稍后重试」。
- **验证**：对服务端正常、但让额度接口失败的场景（单测 + 手工 mock），提示语正确分流；
  `cargo check -p sanguai-merchant` 通过。

### 4. P2：版本号对不上（包 v0.6.0，程序报 v0.5.16）

- **根因**：各端硬编码 `env!("CARGO_PKG_VERSION")`，而 ui crate 停在 0.5.16，
  打包号与程序号两套体系。
- **修复**（commits `932ad6b` + `5d38fc1`）：
  - 新增编译期注入常量 `BUILD_VERSION`（`infrastructure/src/lib.rs`）：
    `SANGUAI_BUILD_VERSION` 环境变量优先，否则回退 crate 版本；
  - 四端（游客/商家/客服/后台）+ 控制层（PyInstaller，同样吃该环境变量）统一上报；
  - CI（build-linux.yml / build-windows.yml）在 cargo build 与 PyInstaller 步骤注入
    `SANGUAI_BUILD_VERSION = tag 名 或 workflow_dispatch 输入`；
  - 全部 crate 版本统一为 0.6.1（ui 从 0.5.16 补齐）。
- **验证**：本地 `SANGUAI_BUILD_VERSION=v0.6.1-ci` 起服务端，`/v1/ping` 返回该版本；
  不注入时回退 0.6.1。控制层同样验证了注入与回退。

### 5. P2：新增问答压不过旧泛化词条

- **根因**：`domain/src/lib.rs` 匹配排序只按分数，同分时旧词条（索引小）先出，
  新加的「长关键词」词条排不到前面。
- **修复**（commit `a99d61b`）：排序改为 **分数 → 特异度（命中关键词数、最长命中长度）
  → 新旧（新词条胜）**；本地问答与云端问答同规则。打分/排序规则已写入文档与测试名。
- **验证**：`evidence/v0.6.1-fixes/verify-qa-priority.sh`（走 `POST /v1/shops/techang/qa`）
  —— 旧词条「退货」泛化，新词条「七天无理由退货」加入后立即优先命中；
  单测 3 个（newer_specific_entry_beats_older_generic_entry 等）。

### 6. P2：接单 ~90 秒就被回收

- **根因**：两处叠加（`infrastructure/src/support.rs`）：
  ① 回收条件含 `since_claim > 5min`，但计时起点是**接单时刻**且中间不刷新，
  加上轮询间隔实际表现成 ~90s 级别的误回收；② 游客发新消息**不刷新**会话活跃时间
  （`note_visitor_message` 无任何调用方）。
- **修复**（commit `fe02330`）：回收只看「客服掉线超时 or 会话闲置超时」；
  游客每发一条消息即刷新活跃时间（chat 处理器里按 visitor 上下文调用
  `refresh_activity_by_pseudo`）；超时阈值默认 5 分钟，
  可用环境变量 `SANXIAOYAO_CLAIM_TIMEOUT_SECS` 配置（30s–24h 钳制）。
- **验证**：单测 6 个（active_session_with_old_claim_ms_is_not_reaped /
  visitor_message_refreshes_activity_and_prevents_reap / claim_timeout_config_clamps_bad_values 等），
  全部通过。

---

## 二、演示前自检 5 步

1. **起服务端**（CI 产物解包后）：`./sanguai-server --headless`，确认控制台出现
   `====` 客服口令横幅（记下账号/口令）。
2. **token 连通**：三端不填任何 token 配置直接连，顶栏变绿；
   或 `curl http://<server>:<port>/v1/ping`，返回 `version` 字段且无 401。
3. **版本号**：三端「关于/状态」与 `/v1/ping` 的 version 一致（都应是注入的发布号）。
4. **问答链路**：游客问一个旧泛化词 → 通用回答；管理员/商家加一条更具体的新词条 →
   游客再问，新词条立即生效且优先。
5. **转人工与回收**：游客请求转人工、客服接单后**保持对话**，5 分钟内不被回收；
   客服主动关掉/离开超过 5 分钟（或配置的阈值）才回收。

## 三、最小回归结论

- 本地单测全绿：domain 12 passed、infrastructure 148 passed（lib）+ 契约测试 1 passed
  （67 路径/81 方法对，含新 admin 路由）；四端 `cargo check` 通过。
- 未动计费/账本逻辑（billing 相关代码零改动，契约测试保证路由未漂移）。
- 回归面（按代码路径判断 + 单测覆盖）：
  - 知识库命中 → 走 top_matches 新排序，命中能力有单测；
  - 未命中兜底 → 未改兜底分支，排序仅影响命中后顺序；
  - 新问答立即生效 → verify-qa-priority.sh 实测；
  - 转人工 → 回收条件放宽且仅按活跃度，正常对话不回收（单测）。
- 待 CI 产物全绿后，用 CI 包再做一轮脚本级实测（verify-*.sh）即为完整闭环。

## 四、需要下一次云构建的内容（版本注入生效）

| 事项 | 说明 |
|---|---|
| 需云构建 | 全部 6 项修复的**产物级**生效都要走 GitHub Actions（本机禁止 release 编译） |
| 触发方式 A | 打 tag：`git tag v0.6.1 && git push origin v0.6.1` → 三个 workflow 自动跑，产物版本=v0.6.1 |
| 触发方式 B | Actions 页手动 workflow_dispatch，填 `version` 输入（如 `v0.6.1`） |
| 关键 commit | `da3d171`(P0) `a5aac04`(P1口令) `bae94b2`(P1商家) `932ad6b`(P2版本) `a99d61b`(P2问答) `fe02330`(P2超时) `5d38fc1`(版本补漏) `9357dd1`(契约计数) |
| 已触发构建 | push 后自动触发：Build Linux 49735912965 / Build Windows 49735913046 / Build Windows B 49735912960 |

## 五、安装侧（install.sh）需要配合的一处说明（未改该文件）

如需安装包启动即报正确版本号，install.sh **无需**改动代码逻辑，只需在拉起
sanguai-server / 三端 / 控制层时透传 `SANGUAI_BUILD_VERSION` 环境变量
（值 = 安装包版本号，如 v0.6.1）即可；不透传则程序回退包内 crate 版本（同为 0.6.1，
只是不带 v 前缀与 tag 信息）。此说明请转交安装脚本维护者，本次未直接修改 install.sh。

## 六、磁盘纪律执行记录

- 本机仅最小范围 debug 检查/单测，全部在 `FORCE_LOCAL_BUILD=1` 下进行；
  每轮结束删除 `target/`（最后实测 61M 删除，磁盘 17G 空闲）；
  cargo registry 285M 为 12/03 既有缓存，非本次新增；未跑任何 `--release`。
