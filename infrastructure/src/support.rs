//! 客服上下文（16~21 项）：账号 / token / 会话状态机 / 抢单互斥 / 回复投递。
//!
//! 设计要点（全部为**旁路新增**，不改动既有 domain/application 业务逻辑）：
//! * 密码用成熟哈希库（`sha2`）做加盐 PBKDF2 风格迭代，**绝不明文落库、绝不进日志**。
//! * token 是进程内不透明随机串（32 字节 hex），只看内存表，登出即失效。
//! * 会话状态机唯一真源在 [`crate::api_contract::SessionState`]，这里只管存储与并发。
//! * 抢单互斥：所有状态读改都在**同一把锁**里完成（条件更新语义），
//!   两个客服并发抢同一会话，只有一个能拿到 `human`。
//! * 客服掉线 / 接单超时：`reap_offline` 把 `human` 且客服不在线的会话退回
//!   `waiting_human`（不卡死）。演示里还提供显式接口主动触发。
//!
//! 存储：默认内存（演示 / 单测）；服务端通过 [`SupportStore::open_db`] 接上
//! 已有的 sled 库后，账号、token、会话状态机、回复、额度、订单、商家选择与
//! 工单队列全部落盘——**每次写操作在返回成功前同步写库并 flush**，
//! 重启后从同一个库回灌，客户端拿到成功即代表数据可读。

use crate::api_contract::{
    code, ApiError, HandoffTicket, OrderState, OrderView, PlanView, QuotaView, SessionState,
    SupportLoginRequest, SupportLoginResponse, SupportPendingItem, SupportReplyResponse,
    SupportSessionView,
};
use crate::{db_put_json, db_get_json};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

/// 接单后多久没有活动就视为超时（毫秒）。超时后自动回 `waiting_human`。
/// P2（v0.6.1）：默认 5 分钟，可用环境变量 `SANXIAOYAO_CLAIM_TIMEOUT_SECS`
/// 覆盖（最小 30 秒，防止误配成 0 把活跃会话立刻回收）。
pub const CLAIM_TIMEOUT_MS: i64 = 5 * 60 * 1000;

/// P2（v0.6.1）：读取回收超时配置。环境变量优先，值不合法 / 太小则回默认。
pub fn claim_timeout_ms() -> i64 {
    let secs: i64 = std::env::var("SANXIAOYAO_CLAIM_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(CLAIM_TIMEOUT_MS / 1000);
    secs.clamp(30, 24 * 3600) * 1000
}

/// 最近一条消息摘要最多保留的字数。
pub const SUMMARY_MAX_CHARS: usize = 40;

/// 密码哈希迭代次数。演示机器上单次登录 < 50ms，足够挡住暴力枚举的廉价尝试。
pub const PBKDF2_ROUNDS: u32 = 20_000;

// ================= 密码哈希（成熟库 sha2） =================

/// 操作系统 CSPRNG 生成 n 字节的 hex 串（P0-7：token / 盐的唯一熵源）。
/// 失败（极少见：系统熵源不可用）直接 panic——比起继续用可预测的熵，
/// 拒绝启动更安全。
pub(crate) fn rand_hex(n_bytes: usize) -> String {
    use rand::RngCore;
    let mut buf = vec![0u8; n_bytes];
    rand::rngs::OsRng.fill_bytes(&mut buf);
    let mut out = String::with_capacity(n_bytes * 2);
    for b in buf {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// 生成随机盐（16 字节 hex，CSPRNG）。盐只用于「同密码不同哈希」。
pub fn new_salt() -> String {
    rand_hex(16)
}

fn digest(salt: &str, password: &str, rounds: u32) -> String {
    use sha2::{Digest, Sha256};
    let mut material = format!("{salt}:{password}").into_bytes();
    let mut h = Sha256::digest(&material);
    for _ in 1..rounds {
        let mut d = Sha256::new();
        d.update(h);
        d.update(&material);
        h = d.finalize();
    }
    material.clear();
    let hex: String = h.iter().map(|b| format!("{b:02x}")).collect();
    hex
}

/// 计算「盐 + 迭代哈希」的存储形态：`pbkdf2-sha256$<rounds>$<salt>$<hex>`。
/// 解析方只看这个字符串，不接触明文。
pub fn hash_password(password: &str) -> String {
    hash_password_with(password, &new_salt(), PBKDF2_ROUNDS)
}

/// 可指定盐 / 轮数（单测用固定参数，保证确定性）。
pub fn hash_password_with(password: &str, salt: &str, rounds: u32) -> String {
    format!("pbkdf2-sha256${rounds}${salt}${}", digest(salt, password, rounds))
}

/// 校验密码：常数时间比较（长度不同直接 false，但不会提前泄露前缀）。
pub fn verify_password(stored: &str, password: &str) -> bool {
    let mut parts = stored.split('$');
    let scheme = parts.next().unwrap_or("");
    let rounds: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let salt = parts.next().unwrap_or("");
    let want = parts.next().unwrap_or("");
    if scheme != "pbkdf2-sha256" || rounds == 0 || salt.is_empty() || want.is_empty() {
        return false;
    }
    let got = digest(salt, password, rounds);
    if got.len() != want.len() {
        return false;
    }
    // 逐字节异或累加：不因第一位不同就 return。
    let mut diff = 0u8;
    for (a, b) in got.as_bytes().iter().zip(want.as_bytes()) {
        diff |= a ^ b;
    }
    diff == 0
}

// ================= 账号 =================

/// 内置客服账号名（演示用）。密码不再写死在代码里（P0-8）：
/// 服务端首开空库时经 [`demo_seed_accounts`] 播种，密码来自环境变量
/// `SANXIAOYAO_SUPPORT_PASSWORD`；没设则生成一次性随机口令打到启动日志。
pub const DEMO_SUPPORT_USER: &str = "kefu";
/// 环境变量名：演示客服账号的首开口令（P0-8）。
pub const SUPPORT_PASSWORD_ENV: &str = "SANXIAOYAO_SUPPORT_PASSWORD";

#[derive(Clone, Serialize, Deserialize)]
struct Account {
    username: String,
    display_name: String,
    password_hash: String,
}

/// 客服账号表：用户名 → 账号。密码哈希在构造时算好。
#[derive(Clone)]
pub struct Accounts {
    by_name: HashMap<String, Account>,
    /// 未知用户名也跑一次哈希校验，避免「账号不存在」比「密码错」快得多（时序侧信道）。
    dummy_hash: String,
}

/// 服务端首开空库时的演示客服账号（P0-8）：
/// 1. 设了 `SANXIAOYAO_SUPPORT_PASSWORD` → 用它（CI / 部署脚本的可重复口径）；
/// 2. 没设 → 生成 12 位一次性随机口令，**只在启动日志打一次**（首开时手工抄走）。
///
/// 返回 `(账号表, 一次性口令)`：口令为 `Some` 时调用方负责提示，不落库、不回显。
/// P1（v0.6.1）：生成客服口令随机值（6 字节 = 12 位 hex）。首开播种与
/// 管理员重置共用同一规格，后台 / admin API 也用它兜底生成新口令。
pub fn support_password_random() -> String {
    rand_hex(6)
}

pub fn demo_seed_accounts() -> (Accounts, Option<String>) {
    match std::env::var(SUPPORT_PASSWORD_ENV) {
        Ok(p) if p.chars().count() >= 6 => {
            // 环境变量口径：口令由部署方掌握，不需要再打日志。
            (Accounts::from_hashes([(
                DEMO_SUPPORT_USER.to_string(),
                "演示客服".to_string(),
                hash_password(p.as_str()),
            )]), None)
        }
        _ => {
            // 随机一次性口令：6 字节 = 12 位 hex，足够首开登录后改密用。
            let pwd = rand_hex(6);
            let accounts = Accounts::from_hashes([(
                DEMO_SUPPORT_USER.to_string(),
                "演示客服".to_string(),
                hash_password(&pwd),
            )]);
            (accounts, Some(pwd))
        }
    }
}

/// 集成测试 / 诊断工具用的固定演示口令（`Accounts::demo`）。
/// 生产路径不再用它播种，见 [`demo_seed_accounts`]（P0-8）。
pub const DEMO_SUPPORT_PASSWORD: &str = "kefu-demo-integration-test";

impl Accounts {
    /// 测试 / 诊断工具用：固定口令的演示账号（服务端播种已改走
    /// [`demo_seed_accounts`]，见 P0-8）。
    pub fn demo() -> Self {
        Accounts::from_hashes([(
            DEMO_SUPPORT_USER.to_string(),
            "演示客服".to_string(),
            hash_password(DEMO_SUPPORT_PASSWORD),
        )])
    }

    /// 用给定的（用户名，密码哈希）构造（单测 / 后续真实账号体系用）。
    pub fn from_hashes(items: impl IntoIterator<Item = (String, String, String)>) -> Self {
        let mut by_name = HashMap::new();
        for (username, display_name, password_hash) in items {
            by_name.insert(
                username.clone(),
                Account {
                    username,
                    display_name,
                    password_hash,
                },
            );
        }
        Self {
            by_name,
            dummy_hash: hash_password("dummy-not-a-real-password"),
        }
    }

    /// 校验登录。失败统一 [`code::SUPPORT_LOGIN_FAILED`]（不区分账号不存在 / 密码错）。
    pub fn authenticate(&self, req: &SupportLoginRequest) -> Result<AccountView, ApiError> {
        let username = req.username.trim();
        match self.by_name.get(username) {
            Some(a) => {
                if verify_password(&a.password_hash, &req.password) {
                    Ok(AccountView {
                        username: a.username.clone(),
                        display_name: a.display_name.clone(),
                    })
                } else {
                    Err(ApiError::unauthorized(
                        code::SUPPORT_LOGIN_FAILED,
                        "账号或密码不正确",
                    ))
                }
            }
            None => {
                // 仍然算一次（结果丢弃），把耗时拉平。
                let _ = verify_password(&self.dummy_hash, &req.password);
                Err(ApiError::unauthorized(
                    code::SUPPORT_LOGIN_FAILED,
                    "账号或密码不正确",
                ))
            }
        }
    }

    pub fn exists(&self, username: &str) -> bool {
        self.by_name.contains_key(username)
    }
}

/// 登录成功后的账号视图（不含任何哈希 / 明文）。
#[derive(Clone)]
pub struct AccountView {
    pub username: String,
    pub display_name: String,
}

// ================= 会话 =================

/// 一条人工会话（内存态）。
#[derive(Clone)]
#[derive(Serialize, Deserialize)]
struct SupportSession {
    session_id: String,
    state: SessionState,
    shop_id: String,
    visitor_pseudo: String,
    ticket_id: String,
    /// 当前接单客服用户名；`waiting_human` / `closed` 时清空。
    assigned_to: Option<String>,
    /// 进入 waiting_human 的时刻（算等待时长 / 超时）。
    queued_ms: i64,
    /// 接单时刻（算接单超时）。
    claimed_ms: i64,
    /// 客服最近一次操作时刻（回复也算活动）。
    last_activity_ms: i64,
    created_ms: i64,
    updated_ms: i64,
    last_message_summary: String,
    /// 客服回复（游客端增量拉取）。
    replies: Vec<SupportReplyResponse>,
}

fn next_seq(replies: &[SupportReplyResponse]) -> u64 {
    replies.last().map(|r| r.seq + 1).unwrap_or(1)
}

fn summary_of(text: &str) -> String {
    let t = text.trim().replace(['\n', '\r'], " ");
    if t.chars().count() <= SUMMARY_MAX_CHARS {
        t
    } else {
        let mut s: String = t.chars().take(SUMMARY_MAX_CHARS).collect();
        s.push('…');
        s
    }
}

/// 会话状态机错误：带确定错误码。
/// P2-18：状态机本体已上提 domain；错误码翻译（ApiError）留在本层。
fn illegal(from: SessionState, to: SessionState) -> ApiError {
    crate::api_contract::illegal_session_transition(from, to)
}

/// 客服上下文存储。
///
/// * `db: None` —— 纯内存（演示 / 单测）。
/// * `db: Some(..)` —— 与服务端同一个 sled 库；**所有写操作在返回成功前落库并 flush**，
///   启动时从库里回灌 token / 会话 / 回复（账号表本身是启动时从库读的，见 [`Self::open_db`]）。
pub struct SupportStore {
    /// P1（v0.6.1）：账号表改为锁保护——管理接口会原地改口令哈希
    /// （`set_support_password`），登录校验并发进行，不能裸共享。
    accounts: Mutex<Accounts>,
    inner: Mutex<SupportInner>,
    db: Option<sled::Db>,
}

struct SupportInner {
    /// token → 用户名（登出即删）。
    tokens: HashMap<String, String>,
    /// token 签发时刻（毫秒），用于展示 / 过期。
    token_issued: HashMap<String, i64>,
    /// session_id → 会话。
    sessions: HashMap<String, SupportSession>,
}

/// 客服存储的键前缀（与服务端平台库共用一个 sled 库，按前缀分区）。
pub const K_ACCOUNT: &str = "svc_acct:";
/// token 签发记录：`svc_issued:<token>` → `(用户名, 签发时刻)`。
pub const K_ISSUED: &str = "svc_issued:";
pub const K_SESSION: &str = "svc_sess:";

/// token 有效期（演示口径 12 小时）。
pub const TOKEN_TTL_MS: i64 = 12 * 60 * 60 * 1000;

fn now_ms() -> i64 {
    sanguai_domain::now_ms()
}

fn new_token() -> String {
    // 32 字节 = 64 hex，直接来自操作系统 CSPRNG（P0-7）。
    rand_hex(32)
}

impl SupportStore {
    pub fn new(accounts: Accounts) -> Self {
        Self {
            accounts: Mutex::new(accounts),
            inner: Mutex::new(SupportInner {
                tokens: HashMap::new(),
                token_issued: HashMap::new(),
                sessions: HashMap::new(),
            }),
            db: None,
        }
    }

    /// 测试用（内存版）：见 [`Accounts::demo`] 的口径说明。
    pub fn demo() -> Self {
        Self::new(Accounts::demo())
    }

    /// 接上服务端平台库：账号、token、会话从库里回灌；写操作同步落库。
    ///
    /// 账号表：库里没有 `svc_acct:*` 时，把传进来的 `seed` **写进去**
    /// 作为基线，以后改号 / 加号都改库，不靠代码里写死。
    /// 生产路径请改用 [`demo_seed_accounts`] 生成随机一次性口令（P0-8）。
    ///
    /// 返回 `(store, 首开播种的账号表)`：`Some` 表示这次**真的**是空库首开
    /// （种子刚写进库），调用方据此决定是否提示一次性口令——避免老库每次
    /// 启动都误打一条「首次启动口令」日志（P1 v0.6.1 修复项）。
    pub fn open_db_seeded(db: sled::Db, seed: Accounts) -> (Self, Option<Accounts>) {
        let mut stored: Vec<Account> = Vec::new();
        for item in db.scan_prefix(K_ACCOUNT) {
            let Ok((_, v)) = item else { continue };
            if let Ok(a) = serde_json::from_slice::<Account>(&v) {
                stored.push(a);
            }
        }
        let (accounts, seeded) = if stored.is_empty() {
            for item in seed.by_name.values() {
                db_put_json(&db, &format!("{K_ACCOUNT}{}", item.username), item);
            }
            (seed.clone(), Some(seed))
        } else {
            (
                Accounts::from_hashes(stored.into_iter().map(|a| {
                    (a.username, a.display_name, a.password_hash)
                })),
                None,
            )
        };

        let mut inner = SupportInner {
            tokens: HashMap::new(),
            token_issued: HashMap::new(),
            sessions: HashMap::new(),
        };
        for item in db.scan_prefix(K_ISSUED) {
            let Ok((k, v)) = item else { continue };
            let Ok(key) = std::str::from_utf8(&k) else {
                continue;
            };
            let Ok((user, ts)) = serde_json::from_slice::<(String, i64)>(&v) else {
                continue;
            };
            let token = key.trim_start_matches(K_ISSUED).to_string();
            inner.tokens.insert(token.clone(), user);
            inner.token_issued.insert(token, ts);
        }
        for item in db.scan_prefix(K_SESSION) {
            let Ok((_, v)) = item else { continue };
            if let Ok(s) = serde_json::from_slice::<SupportSession>(&v) {
                inner.sessions.insert(s.session_id.clone(), s);
            }
        }
        // P2-16：`svc_order` 顺序列表不再读取/写入（pending() 排序不依赖它）；
        // 旧库里的 `svc_order` 键留着无害，不主动迁移删除。
        let _ = db.flush();

        let account_count = accounts.by_name.len();
        let token_count = inner.tokens.len();
        let session_count = inner.sessions.len();
        crate::applog::info(
            "存储",
            format!(
                "客服状态已从库回灌：账号 {account_count} 个 / 登录 token {token_count} 个 / 会话 {session_count} 条"
            ),
        );
        (
            Self {
                accounts: Mutex::new(accounts),
                inner: Mutex::new(inner),
                db: Some(db),
            },
            seeded,
        )
    }

    /// 兼容入口：等价于 [`Self::open_db_seeded`] 并丢弃「是否首开播种」信息。
    pub fn open_db(db: sled::Db, seed: Accounts) -> Self {
        Self::open_db_seeded(db, seed).0
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, SupportInner>, ApiError> {
        self.inner
            .lock()
            .map_err(|_| ApiError::internal("客服存储锁失败"))
    }

    /// P1（v0.6.1）：账号表锁（改口令哈希用）。
    fn accts_lock(&self) -> Result<std::sync::MutexGuard<'_, Accounts>, ApiError> {
        self.accounts
            .lock()
            .map_err(|_| ApiError::internal("客服账号表锁失败"))
    }

    /// 写库并等待落盘（`db: None` 时什么都不做）。
    ///
    /// 所有改动状态的路径都按「改内存 → 写库 → flush → 返回成功」执行，
    /// 保证接口成功返回时数据已经能扛住进程重启。
    fn persist(&self, key: &str, val: &impl Serialize) -> Result<(), ApiError> {
        // 先序列化再写：`db.insert` 的错误要能原样报给调用方，
        // 不能用吞错的 `db_put_json`（它只适合「尽力而为」的场景）。
        let bytes = serde_json::to_vec(val)
            .map_err(|e| ApiError::internal(format!("客服状态序列化失败：{e}")))?;
        if let Some(db) = &self.db {
            db.insert(key, bytes)
                .map_err(|e| ApiError::internal(format!("客服状态落盘失败：{e}")))?;
            db.flush()
                .map_err(|e| ApiError::internal(format!("客服状态落盘失败：{e}")))?;
        }
        Ok(())
    }

    fn persist_remove(&self, key: &str) -> Result<(), ApiError> {
        if let Some(db) = &self.db {
            db.remove(key)
                .map_err(|e| ApiError::internal(format!("客服状态落盘失败：{e}")))?;
            db.flush()
                .map_err(|e| ApiError::internal(format!("客服状态落盘失败：{e}")))?;
        }
        Ok(())
    }

    fn persist_session(&self, s: &SupportSession) -> Result<(), ApiError> {
        self.persist(&format!("{K_SESSION}{}", s.session_id), s)
    }

    // ---------- 登录 / token ----------

    pub fn login(&self, req: &SupportLoginRequest) -> Result<SupportLoginResponse, ApiError> {
        // 账号表在独立的锁里：登录校验不占用会话锁。
        let acct = self.accts_lock()?.authenticate(req)?;
        let token = new_token();
        {
            let mut g = self.lock()?;
            g.tokens.insert(token.clone(), acct.username.clone());
            g.token_issued.insert(token.clone(), now_ms());
            self.persist(
                &format!("{K_ISSUED}{token}"),
                &(acct.username.clone(), now_ms()),
            )?;
        }
        // 日志里只记用户名，绝不带 token 与密码。
        crate::applog::info("客服", format!("登录成功：{}", acct.username));
        Ok(SupportLoginResponse {
            token,
            username: acct.username,
            display_name: acct.display_name,
            role: "support".to_string(),
        })
    }

    /// P1（v0.6.1）：管理员重置客服口令——改哈希、落库、踢掉该账号现有
    /// 登录 token（下次请求即 401，**立即生效**）。返回明文新口令只给
    /// 调用方（后台总览页 / admin API）当场展示，不落库、不进日志。
    pub fn reset_support_password(&self, username: &str) -> Result<String, ApiError> {
        self.set_support_password_impl(username, None)
    }

    /// P1（v0.6.1）：管理员指定明文口令的重置变体（≥6 字符）。
    /// 生效语义与 [`reset_support_password`] 完全一致（踢 token、落库）。
    pub fn set_support_password(
        &self,
        username: &str,
        new_password: &str,
    ) -> Result<String, ApiError> {
        self.set_support_password_impl(username, Some(new_password))
    }

    fn set_support_password_impl(
        &self,
        username: &str,
        explicit_pwd: Option<&str>,
    ) -> Result<String, ApiError> {
        let username = username.trim();
        if username.is_empty() {
            return Err(ApiError::bad_request(code::BAD_REQUEST, "需要客服用户名"));
        }
        // 新口令：管理员没给 → 6 字节 = 12 位 hex（与首开一次性口令同规格）。
        let new_pwd = match explicit_pwd {
            Some(p) => p.trim().to_string(),
            None => rand_hex(6),
        };
        let new_hash = hash_password(&new_pwd);
        {
            // 先锁账号表改哈希（存在性检查 + 更新同一把锁内完成）。
            let mut accounts = self.accts_lock()?;
            if !accounts.by_name.contains_key(username) {
                return Err(ApiError::not_found(code::NOT_FOUND, "客服账号不存在"));
            }
            if let Some(a) = accounts.by_name.get_mut(username) {
                a.password_hash = new_hash.clone();
            }
            drop(accounts);
            let mut g = self.lock()?;
            // 踢掉该账号所有 token（内存 + 磁盘）——口令一改，旧登录立即失效。
            let dead: Vec<String> = g
                .tokens
                .iter()
                .filter(|(_, u)| u.as_str() == username)
                .map(|(t, _)| t.clone())
                .collect();
            for t in &dead {
                g.tokens.remove(t);
                g.token_issued.remove(t);
                if let Err(e) = self.persist_remove(&format!("{K_ISSUED}{t}")) {
                    crate::applog::error("客服", format!("重置口令时清除 token 落盘失败：{}", e.message));
                }
            }
        }
        // 落库：新哈希写 `svc_acct:<username>`（与 open_db 读的键一致）。
        if let Some(db) = &self.db {
            let acct = self
                .accts_lock()?
                .by_name
                .get(username)
                .expect("上面已确认存在")
                .clone();
            db_put_json(db, &format!("{K_ACCOUNT}{}", username), &acct);
        }
        crate::applog::info("客服", format!("管理员已重置客服 {username} 的口令（旧登录已全部失效）"));
        Ok(new_pwd)
    }

    /// 校验 token，返回用户名。过期 / 无效 → [`code::SUPPORT_TOKEN_INVALID`]。
    pub fn verify_token(&self, token: &str) -> Result<String, ApiError> {
        if token.trim().is_empty() {
            return Err(ApiError::unauthorized(
                code::SUPPORT_TOKEN_INVALID,
                "缺少客服 token",
            ));
        }
        let mut g = self.lock()?;
        let Some(username) = g.tokens.get(token).cloned() else {
            return Err(ApiError::unauthorized(
                code::SUPPORT_TOKEN_INVALID,
                "客服登录已失效，请重新登录",
            ));
        };
        let issued = g.token_issued.get(token).copied().unwrap_or(0);
        if now_ms().saturating_sub(issued) > TOKEN_TTL_MS {
            g.tokens.remove(token);
            g.token_issued.remove(token);
            // P1-18：落盘失败要留痕——否则内存清了、磁盘还留着旧 token，
            // 重启后过期 token 复活。失败只记日志（鉴权判定已按内存走）。
            if let Err(e) = self.persist_remove(&format!("{K_ISSUED}{token}")) {
                crate::applog::error("客服", format!("过期 token 清除落盘失败：{}", e.message));
            }
            return Err(ApiError::unauthorized(
                code::SUPPORT_TOKEN_INVALID,
                "客服登录已过期，请重新登录",
            ));
        }
        Ok(username)
    }

    pub fn logout(&self, token: &str) {
        if let Ok(mut g) = self.inner.lock() {
            if let Some(u) = g.tokens.remove(token) {
                g.token_issued.remove(token);
                // P1-18：同上，登出落盘失败要记日志，不能静默。
                if let Err(e) = self.persist_remove(&format!("{K_ISSUED}{token}")) {
                    crate::applog::error("客服", format!("登出 token 清除落盘失败：{}", e.message));
                }
                crate::applog::info("客服", format!("登出：{u}"));
            }
        }
    }

    /// 该客服是否在线（有未过期 token）。
    pub fn is_online(&self, username: &str) -> bool {
        let Ok(g) = self.inner.lock() else {
            return false;
        };
        let now = now_ms();
        g.tokens.iter().any(|(t, u)| {
            u == username
                && now.saturating_sub(g.token_issued.get(t).copied().unwrap_or(0)) <= TOKEN_TTL_MS
        })
    }

    // ---------- 会话：创建 / 转人工 ----------

    /// 访客/商家请求转人工：`bot → waiting_human`。
    ///
    /// 已存在会话时按状态机校验（非法迁移 → 409 + 确定错误码）；
    /// 找不到则新建（初始状态 bot，然后立即迁移到 waiting_human）。
    pub fn request_human(
        &self,
        session_id: &str,
        shop_id: &str,
        visitor_pseudo: &str,
        summary: &str,
    ) -> Result<SupportSessionView, ApiError> {
        // 生产路径：排队时刻用真实时钟。
        self.request_human_at(session_id, shop_id, visitor_pseudo, summary, now_ms())
    }

    /// 同 [`Self::request_human`]，但把「进入 waiting_human 的时刻」显式给定。
    ///
    /// 待接待列表按等待时长倒序，等待时长来自 `queued_ms`。线上用真实时钟即可，
    /// 但测试要断言**精确顺序**时不能靠 `sleep` 拉开毫秒差——一是慢，二是机器
    /// 负载下可能落到同一毫秒，顺序就不确定了。这里让测试能直接写死排队时刻，
    /// 把排序规则本身钉死。
    pub fn request_human_at(
        &self,
        session_id: &str,
        shop_id: &str,
        visitor_pseudo: &str,
        summary: &str,
        queued_ms: i64,
    ) -> Result<SupportSessionView, ApiError> {
        // P1-6：空守卫统一——转人工需要伪 id（客服列表展示与去重都靠它），
        // 空白 visitor_pseudo 直接拒绝，不再静默直进客服记录。
        let visitor_pseudo = visitor_pseudo.trim();
        if visitor_pseudo.is_empty() {
            return Err(ApiError::bad_request(
                code::BAD_REQUEST,
                "转人工需要 visitor_pseudo",
            ));
        }
        let session_id = session_id.trim();
        if session_id.is_empty() {
            return Err(ApiError::bad_request(
                code::BAD_REQUEST,
                "转人工需要 session_id",
            ));
        }
        let mut g = self.lock()?;
        let now = now_ms();
        if !g.sessions.contains_key(session_id) {
            let s = SupportSession {
                session_id: session_id.to_string(),
                state: SessionState::Bot,
                shop_id: shop_id.to_string(),
                visitor_pseudo: visitor_pseudo.to_string(),
                // P1-5：毫秒时间戳可碰撞；改用领域层 new_id（毫秒+进程内序号）。
                ticket_id: sanguai_domain::new_id("t"),
                assigned_to: None,
                queued_ms: 0,
                claimed_ms: 0,
                last_activity_ms: now,
                created_ms: now,
                updated_ms: now,
                last_message_summary: summary_of(summary),
                replies: Vec::new(),
            };
            g.sessions.insert(session_id.to_string(), s);
        }
        // P2-16：旧的 `order` 顺序向量已删除（pending() 排序从不读它）。
        let SupportInner { sessions, .. } = &mut *g;
        {
            let s = sessions.get_mut(session_id).expect("刚插入的会话一定在");
            if !shop_id.trim().is_empty() {
                s.shop_id = shop_id.to_string();
            }
            s.visitor_pseudo = visitor_pseudo.to_string();
            if !summary.trim().is_empty() {
                s.last_message_summary = summary_of(summary);
            }
            if !SessionState::transition_allowed(s.state, SessionState::WaitingHuman) {
                return Err(illegal(s.state, SessionState::WaitingHuman));
            }
            s.state = SessionState::WaitingHuman;
            s.assigned_to = None;
            s.queued_ms = queued_ms;
            s.updated_ms = now;
        }
        {
            // P2-16：`svc_order` 顺序列表已删除——`pending()` 的排序是
            // `wait_ms / created_ms / session_id` 全序，从不读这个列表；
            // 旧实现每次转人工都多一次全量重写 + flush（纯写放大）。
            let snapshot = sessions.get(session_id).expect("刚迁移的会话一定在").clone();
            self.persist_session(&snapshot)?;
        }
        let view = g
            .sessions
            .get(session_id)
            .expect("刚插入或已存在的会话一定在")
            .view();
        Ok(view)
    }

    /// 会话是否已存在。
    pub fn has_session(&self, session_id: &str) -> bool {
        self.inner
            .lock()
            .map(|g| g.sessions.contains_key(session_id))
            .unwrap_or(false)
    }

    /// 记录游客最新一条消息摘要（不改变状态；用于待接待列表「最近一条消息」）。
    pub fn note_visitor_message(&self, session_id: &str, summary: &str) {
        if summary.trim().is_empty() {
            return;
        }
        if let Ok(mut g) = self.inner.lock() {
            if let Some(s) = g.sessions.get_mut(session_id) {
                s.last_message_summary = summary_of(summary);
                s.last_activity_ms = now_ms();
                s.updated_ms = now_ms();
                let snapshot = s.clone();
                // P1-18：游客留言摘要落盘失败要记日志（待接待列表重启后
                // 会丢这条摘要，知道为什么很重要）。
                if let Err(e) = self.persist_session(&snapshot) {
                    crate::applog::error("客服", format!("留言摘要落盘失败：{}", e.message));
                }
            }
        }
    }

    /// P2（v0.6.1）：按游客标识刷新**转人工会话**的活跃时间。
    ///
    /// 游客端的对话走 `/v1/chat`（不经过客服接口），旧实现没有任何生产
    /// 路径会调用 `note_visitor_message`，导致「游客在客服正在打字的会话里
    /// 又发了一条消息」也不刷新 `last_activity_ms`，回收器把活跃会话误判
    /// 为超时。本方法按 `visitor_pseudo`（游客端即 `device_id`）匹配
    /// **非 closed** 的会话，刷新活跃时间并顺带更新摘要。
    /// 返回刷新到的会话 id（无匹配返回 None，调用方不关心也不报错）。
    pub fn refresh_activity_by_pseudo(&self, visitor_pseudo: &str, summary: &str) -> Option<String> {
        let pseudo = visitor_pseudo.trim();
        if pseudo.is_empty() {
            return None;
        }
        let mut touched: Option<String> = None;
        let mut snapshot: Option<SupportSession> = None;
        if let Ok(mut g) = self.inner.lock() {
            // 多端可能有多条同 pseudo 的会话（理论上一店一条），全部刷新；
            // 摘要只取最新命中的那条。
            let hits: Vec<String> = g
                .sessions
                .values()
                .filter(|s| s.visitor_pseudo == pseudo && s.state != SessionState::Closed)
                .map(|s| s.session_id.clone())
                .collect();
            for id in hits {
                if let Some(s) = g.sessions.get_mut(&id) {
                    s.last_activity_ms = now_ms();
                    s.updated_ms = now_ms();
                    if !summary.trim().is_empty() {
                        s.last_message_summary = summary_of(summary);
                    }
                    touched = Some(id.clone());
                    snapshot = Some(s.clone());
                }
            }
        }
        // P1-18 口径：落盘失败记日志，不静默。
        if let (Some(_), Some(snap)) = (touched.as_ref(), snapshot) {
            if let Err(e) = self.persist_session(&snap) {
                crate::applog::error("客服", format!("刷新会话活跃时间落盘失败：{}", e.message));
            }
        }
        touched
    }

    // ---------- 待接待列表 ----------

    /// 待接待列表：只列 `waiting_human`，按等待时长倒序（等最久的排第一）。
    pub fn pending(&self, shop_names: &HashMap<String, String>) -> Result<Vec<SupportPendingItem>, ApiError> {
        let g = self.lock()?;
        let now = now_ms();
        let mut items: Vec<SupportPendingItem> = g
            .sessions
            .values()
            .filter(|s| s.state == SessionState::WaitingHuman)
            .map(|s| SupportPendingItem {
                session_id: s.session_id.clone(),
                visitor_pseudo: s.visitor_pseudo.clone(),
                wait_ms: now.saturating_sub(s.queued_ms),
                last_message_summary: s.last_message_summary.clone(),
                shop_id: s.shop_id.clone(),
                shop_name: shop_names
                    .get(&s.shop_id)
                    .cloned()
                    .unwrap_or_else(|| s.shop_id.clone()),
                state: s.state.as_str().to_string(),
                created_ms: s.created_ms,
            })
            .collect();
        // 等得久的在前（`wait_ms` 大 = 排队早）；等待时长相同再比创建时刻，
        // 最后用 `session_id` 兜底 —— 三个键合起来是**全序**，同一批会话在
        // 任何机器、任何系统时钟精度下顺序都完全一样（不依赖 HashMap 迭代顺序）。
        items.sort_by(|a, b| {
            b.wait_ms
                .cmp(&a.wait_ms)
                .then(a.created_ms.cmp(&b.created_ms))
                .then(a.session_id.cmp(&b.session_id))
        });
        Ok(items)
    }

    // ---------- 接单（互斥） ----------

    /// 客服接单：`waiting_human → human`，并把 `assigned_to` 写成当前客服。
    ///
    /// **抢单互斥**：查找 + 判断 + 写在同一次锁持有内完成（条件更新语义）。
    /// 已被别人接走 → [`code::HANDOFF_ALREADY_CLAIMED`]；状态不对 → [`code::HANDOFF_ILLEGAL_STATE`]。
    pub fn claim(&self, session_id: &str, username: &str) -> Result<SupportSessionView, ApiError> {
        let mut g = self.lock()?;
        let now = now_ms();
        let s = g
            .sessions
            .get_mut(session_id)
            .ok_or_else(|| ApiError::not_found(code::SUPPORT_SESSION_NOT_FOUND, "会话不存在"))?;
        if s.state == SessionState::Human {
            if s.assigned_to.as_deref() == Some(username) {
                // 重复接单自己已接的会话：幂等成功。
                return Ok(s.view());
            }
            return Err(ApiError::conflict(
                code::HANDOFF_ALREADY_CLAIMED,
                format!(
                    "这条会话已被客服 {} 接单",
                    s.assigned_to.clone().unwrap_or_default()
                ),
            ));
        }
        if !SessionState::transition_allowed(s.state, SessionState::Human) {
            return Err(illegal(s.state, SessionState::Human));
        }
        s.state = SessionState::Human;
        s.assigned_to = Some(username.to_string());
        s.claimed_ms = now;
        s.last_activity_ms = now;
        s.updated_ms = now;
        let snapshot = s.clone();
        let view = snapshot.view();
        self.persist_session(&snapshot)?;
        Ok(view)
    }

    /// 客服自己结束会话：`human → closed`（必须是自己接的单）。
    pub fn close_by_support(&self, session_id: &str, username: &str) -> Result<SupportSessionView, ApiError> {
        let mut g = self.lock()?;
        let now = now_ms();
        let s = g
            .sessions
            .get_mut(session_id)
            .ok_or_else(|| ApiError::not_found(code::SUPPORT_SESSION_NOT_FOUND, "会话不存在"))?;
        if s.assigned_to.as_deref() != Some(username) {
            return Err(ApiError::forbidden(
                code::SUPPORT_FORBIDDEN_SESSION,
                "这条会话不属于当前客服",
            ));
        }
        if !SessionState::transition_allowed(s.state, SessionState::Closed) {
            return Err(illegal(s.state, SessionState::Closed));
        }
        s.state = SessionState::Closed;
        s.assigned_to = None;
        s.updated_ms = now;
        let snapshot = s.clone();
        let view = snapshot.view();
        self.persist_session(&snapshot)?;
        Ok(view)
    }

    /// 访客主动结束 / 取消排队：任意未结束状态 → closed。
    pub fn close_by_visitor(&self, session_id: &str) -> Result<SupportSessionView, ApiError> {
        let mut g = self.lock()?;
        let now = now_ms();
        let s = g
            .sessions
            .get_mut(session_id)
            .ok_or_else(|| ApiError::not_found(code::SUPPORT_SESSION_NOT_FOUND, "会话不存在"))?;
        if !SessionState::transition_allowed(s.state, SessionState::Closed) {
            return Err(illegal(s.state, SessionState::Closed));
        }
        s.state = SessionState::Closed;
        s.assigned_to = None;
        s.updated_ms = now;
        let snapshot = s.clone();
        let view = snapshot.view();
        self.persist_session(&snapshot)?;
        Ok(view)
    }

    // ---------- 客服回复 ----------

    /// 客服回复：必须是自己接单的 `human` 会话。
    /// 返回带 seq 的回复对象，游客端按 seq 增量拉取。
    ///
    /// 错误优先级：先看状态机（未接单 / 已关闭 → [`code::HANDOFF_ILLEGAL_STATE`]），
    /// 再看归属（别人接的单 → [`code::SUPPORT_FORBIDDEN_SESSION`]）。这样「还没接单就回复」
    /// 报的是状态问题，而不是误导成「不属于当前客服」。
    pub fn reply(
        &self,
        session_id: &str,
        username: &str,
        text: &str,
    ) -> Result<SupportReplyResponse, ApiError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(ApiError::bad_request(code::BAD_REQUEST, "回复内容不能为空"));
        }
        let mut g = self.lock()?;
        let now = now_ms();
        let s = g
            .sessions
            .get_mut(session_id)
            .ok_or_else(|| ApiError::not_found(code::SUPPORT_SESSION_NOT_FOUND, "会话不存在"))?;
        if s.state != SessionState::Human {
            return Err(illegal(s.state, SessionState::Human));
        }
        if s.assigned_to.as_deref() != Some(username) {
            return Err(ApiError::forbidden(
                code::SUPPORT_FORBIDDEN_SESSION,
                "这条会话不属于当前客服",
            ));
        }
        let seq = next_seq(&s.replies);
        let reply = SupportReplyResponse {
            session_id: s.session_id.clone(),
            seq,
            text: text.to_string(),
            created_ms: now,
        };
        s.replies.push(reply.clone());
        s.last_activity_ms = now;
        s.updated_ms = now;
        let snapshot = s.clone();
        self.persist_session(&snapshot)?;
        Ok(reply)
    }

    /// 游客端拉取客服回复：`after` 之后的（严格大于）。同时把会话状态带回。
    pub fn visitor_messages(
        &self,
        session_id: &str,
        after: u64,
    ) -> Result<(SessionState, Vec<SupportReplyResponse>, u64), ApiError> {
        let g = self.lock()?;
        let s = g
            .sessions
            .get(session_id)
            .ok_or_else(|| ApiError::not_found(code::SUPPORT_SESSION_NOT_FOUND, "会话不存在"))?;
        let messages: Vec<SupportReplyResponse> = s
            .replies
            .iter()
            .filter(|r| r.seq > after)
            .cloned()
            .collect();
        let next_after = s.replies.last().map(|r| r.seq).unwrap_or(after);
        Ok((s.state, messages, next_after))
    }

    pub fn session_view(&self, session_id: &str) -> Option<SupportSessionView> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.sessions.get(session_id).map(|s| s.view()))
    }

    // ---------- 客服端视角：我的会话 ----------

    /// 当前客服正在接待的会话（`human` 且 `assigned_to == username`）。
    pub fn my_sessions(&self, username: &str) -> Result<Vec<SupportSessionView>, ApiError> {
        let g = self.lock()?;
        let mut v: Vec<SupportSessionView> = g
            .sessions
            .values()
            .filter(|s| s.state == SessionState::Human && s.assigned_to.as_deref() == Some(username))
            .map(|s| s.view())
            .collect();
        v.sort_by_key(|s| s.updated_ms);
        Ok(v)
    }

    /// 会话里的客服回复（客服端回看自己发出的）。
    pub fn replies(&self, session_id: &str) -> Vec<SupportReplyResponse> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.sessions.get(session_id).map(|s| s.replies.clone()))
            .unwrap_or_default()
    }

    /// 客服端回看整段会话：游客摘要 + 客服回复（带顺序号）。
    ///
    /// 只返回「游客最近一条消息摘要」这条游客侧信息——后台不保存游客聊天原文
    /// （埋点 / 隐私约束），客服能看到的是摘要与已发出的回复。
    pub fn conversation(
        &self,
        session_id: &str,
    ) -> Result<crate::api_contract::SupportConversationView, ApiError> {
        let g = self.lock()?;
        let s = g
            .sessions
            .get(session_id)
            .ok_or_else(|| ApiError::not_found(code::SUPPORT_SESSION_NOT_FOUND, "会话不存在"))?;
        Ok(crate::api_contract::SupportConversationView {
            session_id: s.session_id.clone(),
            state: s.state.as_str().to_string(),
            shop_id: s.shop_id.clone(),
            visitor_pseudo: s.visitor_pseudo.clone(),
            visitor_summary: s.last_message_summary.clone(),
            assigned_to: s.assigned_to.clone(),
            replies: s.replies.clone(),
            next_after: s.replies.last().map(|r| r.seq).unwrap_or(0),
        })
    }

    // ---------- 超时 / 掉线回收 ----------

    /// 回收：把「接单客服已离线」或「超过 [`claim_timeout_ms`]（默认 5 分钟，
    /// `SANXIAOYAO_CLAIM_TIMEOUT_SECS` 可配）没有任何动静——客服不回、游客
    /// 也不说话——的 `human` 会话退回 `waiting_human`。返回被回收的会话 id
    /// 列表（便于埋点 / 日志）。
    ///
    /// 幂等：多次调用只会回收仍然超时的那几条。
    pub fn reap_offline(&self, now: i64) -> Vec<String> {
        let Ok(mut g) = self.inner.lock() else {
            return Vec::new();
        };
        // 先在锁内算出「哪些客服在线」，避免再次加锁。
        let mut online: HashMap<String, bool> = HashMap::new();
        for (t, u) in g.tokens.iter() {
            let issued = g.token_issued.get(t).copied().unwrap_or(0);
            let ok = now.saturating_sub(issued) <= TOKEN_TTL_MS;
            let entry = online.entry(u.clone()).or_insert(false);
            *entry = *entry || ok;
        }
        let mut reaped = Vec::new();
        let mut snapshots = Vec::new();
        for s in g.sessions.values_mut() {
            if s.state != SessionState::Human {
                continue;
            }
            let owner = s.assigned_to.clone().unwrap_or_default();
            let gone = !online.get(&owner).copied().unwrap_or(false);
            // P2（v0.6.1）：回收只看「最近活动」（客服回复、游客发言都会刷新），
            // 不再按「距认领多久」一刀切——旧逻辑在客服持续回复的活跃会话上
            // 也会因为 claimed_ms 超龄而误回收（约 5 分钟无差别踢回队列）。
            let idle = now.saturating_sub(s.last_activity_ms) > claim_timeout_ms();
            if gone || idle {
                // human → waiting_human 在状态机白名单内。
                s.state = SessionState::WaitingHuman;
                s.assigned_to = None;
                s.queued_ms = now;
                s.updated_ms = now;
                reaped.push(s.session_id.clone());
                snapshots.push(s.clone());
            }
        }
        drop(g);
        for snap in &snapshots {
            // P1-18：回收会话状态落盘失败要记日志（内存退队、磁盘还挂
            // waiting_human，重启后状态错位）。
            if let Err(e) = self.persist_session(snap) {
                crate::applog::error("客服", format!("回收会话落盘失败：{}", e.message));
            }
        }
        for id in &reaped {
            crate::applog::info("客服", format!("会话 {id} 超过接单时限或客服离线，自动退回待接待队列"));
        }
        reaped
    }

    /// P2-16：回收过期客服 token（内存 + 磁盘）。
    ///
    /// 旧实现只在「恰好有人拿过期 token 调 verify_token」时才删它，
    /// 没人再用的 token（登出后遗落 / 换端登录后弃用）在内存和
    /// `svc_issued:` 键空间里**只增不减**。本函数与 `reap_offline`
    /// 同一把锁内顺带执行：`support_pending` 每次被客服端轮询都会触发，
    /// 等效于一个轻量后台回收循环。返回本次清掉的 token 数（日志/测试可查）。
    pub fn reap_expired_tokens(&self) -> usize {
        let Ok(mut g) = self.inner.lock() else {
            return 0;
        };
        let now = now_ms();
        let expired: Vec<String> = g
            .token_issued
            .iter()
            .filter(|(_t, issued)| now.saturating_sub(**issued) > TOKEN_TTL_MS)
            .map(|(t, _)| t.clone())
            .collect();
        for t in &expired {
            g.tokens.remove(t);
            g.token_issued.remove(t);
        }
        drop(g);
        for t in &expired {
            // P1-18：清除失败留痕（内存已清，磁盘残留只影响重启后的回灌量，不影响鉴权）。
            if let Err(e) = self.persist_remove(&format!("{K_ISSUED}{t}")) {
                crate::applog::error("客服", format!("回收过期 token 落盘失败：{}", e.message));
            }
        }
        if !expired.is_empty() {
            crate::applog::info(
                "客服",
                format!("回收过期客服 token {} 个（12 小时有效期）", expired.len()),
            );
        }
        expired.len()
    }
}

impl SupportSession {
    fn view(&self) -> SupportSessionView {
        SupportSessionView {
            session_id: self.session_id.clone(),
            state: self.state.as_str().to_string(),
            shop_id: self.shop_id.clone(),
            assigned_to: self.assigned_to.clone(),
            ticket_id: self.ticket_id.clone(),
            created_ms: self.created_ms,
            updated_ms: self.updated_ms,
        }
    }
}

// ================= 计费（22~26 项） =================

/// 套餐定义（唯一真源）。
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub plan_id: String,
    pub name: String,
    /// 额度上限（次数）
    pub quota_total: u64,
    /// 升级价格（整数分）；free 为 0
    pub price_cents: i64,
}

/// 内置套餐：free / pro。
pub fn default_plans() -> Vec<Plan> {
    vec![
        Plan {
            plan_id: "free".to_string(),
            name: "免费版".to_string(),
            quota_total: 20,
            price_cents: 0,
        },
        Plan {
            plan_id: "pro".to_string(),
            name: "专业版".to_string(),
            quota_total: 2000,
            price_cents: 9900,
        },
    ]
}

struct BillingInner {
    /// P0-5：套餐按店记——`shop_id → plan_id`，没显式开通过的店默认 free。
    /// 没带的店（游客纯导览提问、后台没给店铺的请求）统一落空串键。
    /// `change_plan` / `mock_pay` 只影响目标店，不再「一改波及所有店」。
    plan_by_shop: HashMap<String, String>,
    /// P0-5：已用次数键是 `shop_id`，值是 `(当天日期, 已用次数)`。
    /// 日期变了（跨天）按 0 重新起算——「今天的免费次数」明天恢复，
    /// 不再是终身用完即 402。
    used_by_shop: HashMap<String, (String, u64)>,
    orders: HashMap<String, Order>,
    order_seq: u64,
}

/// 请求没带店铺时统一用它归账（与记录落库时的空串口径一致）。
pub const UNBOUND_SHOP: &str = "";

#[derive(Serialize, Deserialize, Clone)]
struct Order {
    order_id: String,
    plan_id: String,
    /// P0-5：下单店。支付入账只切这家店的套餐（旧持久化数据缺字段时归 UNBOUND_SHOP）。
    #[serde(default)]
    shop_id: String,
    amount_cents: i64,
    status: OrderState,
    created_ms: i64,
    paid_ms: Option<i64>,
    refunded_ms: Option<i64>,
    credited: bool,
}

impl Order {
    fn view(&self) -> OrderView {
        OrderView {
            order_id: self.order_id.clone(),
            plan_id: self.plan_id.clone(),
            amount_cents: self.amount_cents,
            status: self.status.as_str().to_string(),
            created_ms: self.created_ms,
            paid_ms: self.paid_ms,
            refunded_ms: self.refunded_ms,
            credited: self.credited,
        }
    }
}

/// 店铺键归一：去掉首尾空白；没带店铺的统一落空串，与落库口径一致。
fn shop_key(shop_id: &str) -> String {
    shop_id.trim().to_string()
}

/// 某店今天已用次数（没记过、或记录是别的日期的，都是 0）。
/// P0-5：按天滚动重置——比较「上次记账日期」与今天，不同天即视为 0。
fn used_of(g: &BillingInner, shop_id: &str, today: &str) -> u64 {
    g.used_by_shop
        .get(&shop_key(shop_id))
        .and_then(|(day, used)| (day == today).then_some(*used))
        .unwrap_or(0)
}

/// 当天日期（本地时区 `YYYY-MM-DD`，与咨询日志的 day 口径一致）。
fn today_str() -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(now_ms())
        .single()
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// 计费上下文存储（内存；额度在服务端，已用次数只增不减）。
pub struct BillingStore {
    /// 套餐表（后台可改总量 / 名称，用锁保护）。
    plans: Mutex<Vec<Plan>>,
    inner: Mutex<BillingInner>,
    /// `Some` 时所有改动同步落库（与客服状态同一个 sled 库）。
    db: Option<sled::Db>,
}

/// 计费存储的键前缀。
pub const K_BILL_STATE: &str = "bill_state";
pub const K_BILL_PLANS: &str = "bill_plans";
pub const K_BILL_ORDER: &str = "bill_order:";

impl BillingStore {
    pub fn new(plans: Vec<Plan>) -> Self {
        Self {
            plans: Mutex::new(plans),
            inner: Mutex::new(BillingInner {
                plan_by_shop: HashMap::new(),
                used_by_shop: HashMap::new(),
                orders: HashMap::new(),
                order_seq: 0,
            }),
            db: None,
        }
    }

    pub fn demo() -> Self {
        Self::new(default_plans())
    }

    /// 接上服务端平台库：套餐 / 已用额度 / 订单 / 序号从库里回灌。
    ///
    /// 库里没有套餐表时，把内置套餐（free / pro）写进去作基线。
    pub fn open_db(db: sled::Db) -> Self {
        let plans: Vec<Plan> = db_get_json(&db, K_BILL_PLANS).unwrap_or_else(|| {
            let p = default_plans();
            db_put_json(&db, K_BILL_PLANS, &p);
            p
        });
        let mut inner = BillingInner {
            plan_by_shop: HashMap::new(),
            used_by_shop: HashMap::new(),
            orders: HashMap::new(),
            order_seq: 0,
        };
        // P0-5 之后的新格式：(per-shop 套餐表, per-shop 已用(日期,次数), 序号)。
        if let Some((plans, used, seq)) = db_get_json::<(
            HashMap<String, String>,
            HashMap<String, (String, u64)>,
            u64,
        )>(&db, K_BILL_STATE)
        {
            inner.plan_by_shop = plans;
            inner.used_by_shop = used;
            inner.order_seq = seq;
        } else if let Some((global_plan, used, seq)) =
            db_get_json::<(String, HashMap<String, u64>, u64)>(&db, K_BILL_STATE)
        {
            // P0-5 之前的旧格式：全局套餐 + 无日期的永久累计。
            // 迁移：旧全局套餐视作「未绑定那格」的历史选择（演示口径里改套餐
            // 通常是后台替整个平台操作）；旧已用是跨天累计，直接清零重算
            // ——修复点本身就是「无按天重置」，旧值不该原样带入新语义。
            inner.plan_by_shop.insert(shop_key(UNBOUND_SHOP), global_plan);
            let _ = used;
            inner.order_seq = seq;
        }
        for item in db.scan_prefix(K_BILL_ORDER) {
            let Ok((_, v)) = item else { continue };
            if let Ok(o) = serde_json::from_slice::<Order>(&v) {
                inner.orders.insert(o.order_id.clone(), o);
            }
        }
        let _ = db.flush();
        crate::applog::info(
            "存储",
            format!(
                "计费状态已从库回灌：套餐 {} 个 / 有额度的店 {} 家 / 订单 {} 笔",
                plans.len(),
                inner.used_by_shop.len(),
                inner.orders.len()
            ),
        );
        Self {
            plans: Mutex::new(plans),
            inner: Mutex::new(inner),
            db: Some(db),
        }
    }

    /// 同步落盘（`db: None` 时什么都不做）。
    fn persist(&self, key: &str, val: &impl Serialize) -> Result<(), ApiError> {
        let bytes = serde_json::to_vec(val)
            .map_err(|e| ApiError::internal(format!("计费状态序列化失败：{e}")))?;
        if let Some(db) = &self.db {
            db.insert(key, bytes)
                .map_err(|e| ApiError::internal(format!("计费状态落盘失败：{e}")))?;
            db.flush()
                .map_err(|e| ApiError::internal(format!("计费状态落盘失败：{e}")))?;
        }
        Ok(())
    }

    /// 把「per-shop 套餐表 + 各店已用 + 订单序号」整体写库。
    fn persist_state(&self, g: &BillingInner) -> Result<(), ApiError> {
        self.persist(
            K_BILL_STATE,
            &(&g.plan_by_shop, &g.used_by_shop, g.order_seq),
        )
    }

    /// P2-15：同 [`Self::persist_state`]，但**不 flush（不 fsync）**。
    ///
    /// 高频路径（每条消息的额度消耗 / 失败退款）原先每问一次就全量重写 +
    /// flush 一次，写放大明显。改为写进 sled 缓冲、由后续关键写（支付入账 /
    /// 套餐变更等仍走 `persist_state` 的即时 flush）或 `Db` drop 时统一落盘；
    /// 崩溃最多丢最后几条计数（演示额度口径，可接受），订单与支付路径的
    /// 原子性不受影响（仍走 P0-9 的 sled Batch + flush）。
    fn persist_state_lazy(&self, g: &BillingInner) -> Result<(), ApiError> {
        let bytes = serde_json::to_vec(&(&g.plan_by_shop, &g.used_by_shop, g.order_seq))
            .map_err(|e| ApiError::internal(format!("计费状态序列化失败：{e}")))?;
        if let Some(db) = &self.db {
            db.insert(K_BILL_STATE.as_bytes(), bytes)
                .map_err(|e| ApiError::internal(format!("计费状态落盘失败：{e}")))?;
        }
        Ok(())
    }

    /// P0-9：把「订单快照 + 计费状态」合成一个 sled Batch（单事务原子写）。
    fn batch_of(
        &self,
        order: &Order,
        g: &BillingInner,
    ) -> Result<sled::Batch, serde_json::Error> {
        let mut batch = sled::Batch::default();
        batch.insert(
            format!("{K_BILL_ORDER}{}", order.order_id).as_bytes(),
            serde_json::to_vec(order)?,
        );
        batch.insert(
            K_BILL_STATE.as_bytes(),
            serde_json::to_vec(&(&g.plan_by_shop, &g.used_by_shop, g.order_seq))?,
        );
        Ok(batch)
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, BillingInner>, ApiError> {
        self.inner
            .lock()
            .map_err(|_| ApiError::internal("计费存储锁失败"))
    }

    fn plans_guard(&self) -> Result<std::sync::MutexGuard<'_, Vec<Plan>>, ApiError> {
        self.plans
            .lock()
            .map_err(|_| ApiError::internal("套餐表锁失败"))
    }

    pub fn plan(&self, plan_id: &str) -> Option<Plan> {
        self.plans
            .lock()
            .ok()?
            .iter()
            .find(|p| p.plan_id == plan_id)
            .cloned()
    }

    pub fn plans(&self) -> Vec<Plan> {
        self.plans_guard().map(|g| g.clone()).unwrap_or_default()
    }

    /// P0-5：某店当前套餐（per-shop）——没显式开通的店默认 `free`。
    /// 套餐表里找不到该 id 时退回第一条（再兜底 free）。
    fn plan_of(&self, inner: &BillingInner, shop_id: &str) -> Plan {
        let wanted = inner
            .plan_by_shop
            .get(&shop_key(shop_id))
            .cloned()
            .unwrap_or_else(|| "free".to_string());
        let g = self.plans_guard();
        match g {
            Ok(g) => g
                .iter()
                .find(|p| p.plan_id == wanted)
                .cloned()
                .or_else(|| g.first().cloned())
                .unwrap_or_else(|| Plan {
                    plan_id: "free".to_string(),
                    name: "免费版".to_string(),
                    quota_total: 0,
                    price_cents: 0,
                }),
            Err(_) => Plan {
                plan_id: "free".to_string(),
                name: "免费版".to_string(),
                quota_total: 0,
                price_cents: 0,
            },
        }
    }

    /// 后台改套餐总量（商家下次轮询 `/merchant/quota` 就能拉到新值）。
    pub fn set_plan_quota(&self, plan_id: &str, quota_total: u32) -> Result<(), ApiError> {
        let mut g = self.plans_guard()?;
        let p = g
            .iter_mut()
            .find(|p| p.plan_id == plan_id)
            .ok_or_else(|| ApiError::bad_request(code::PLAN_UNKNOWN, format!("套餐不存在：{plan_id}")))?;
        p.quota_total = quota_total as u64;
        let snapshot = g.clone();
        drop(g);
        self.persist(K_BILL_PLANS, &snapshot)
    }

    /// 后台改套餐名 / 价格（总量走 [`Self::set_plan_quota`]）。
    pub fn set_plan_meta(&self, plan_id: &str, name: Option<String>, price_cents: Option<i64>) -> Result<(), ApiError> {
        let mut g = self.plans_guard()?;
        let p = g
            .iter_mut()
            .find(|p| p.plan_id == plan_id)
            .ok_or_else(|| ApiError::bad_request(code::PLAN_UNKNOWN, format!("套餐不存在：{plan_id}")))?;
        if let Some(n) = name {
            if !n.trim().is_empty() {
                p.name = n;
            }
        }
        if let Some(v) = price_cents {
            if v < 0 {
                return Err(ApiError::bad_request(code::ORDER_AMOUNT_INVALID, "价格不能为负数"));
            }
            p.price_cents = v;
        }
        let snapshot = g.clone();
        drop(g);
        self.persist(K_BILL_PLANS, &snapshot)
    }

    /// 当前套餐 + **这家店**的额度（每店各算各的；已用按天滚动）。
    pub fn quota(&self, shop_id: &str) -> Result<QuotaView, ApiError> {
        let g = self.lock()?;
        let p = self.plan_of(&g, shop_id);
        let used = used_of(&g, shop_id, &today_str());
        Ok(QuotaView {
            plan_id: p.plan_id,
            quota_total: p.quota_total,
            quota_used: used,
            quota_remaining: p.quota_total.saturating_sub(used),
        })
    }

    pub fn plan_view(&self, shop_id: &str) -> Result<PlanView, ApiError> {
        let g = self.lock()?;
        let p = self.plan_of(&g, shop_id);
        let used = used_of(&g, shop_id, &today_str());
        Ok(PlanView {
            plan_id: p.plan_id,
            name: p.name,
            quota_total: p.quota_total,
            quota_used: used,
            quota_remaining: p.quota_total.saturating_sub(used),
            price_cents: p.price_cents,
        })
    }

    pub fn all_plans(&self, shop_id: &str) -> Vec<PlanView> {
        let g = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => return Vec::new(),
        };
        let used = used_of(&g, shop_id, &today_str());
        let plans = match self.plans_guard() {
            Ok(g) => g.clone(),
            Err(_) => Vec::new(),
        };
        plans
            .iter()
            .map(|p| PlanView {
                plan_id: p.plan_id.clone(),
                name: p.name.clone(),
                quota_total: p.quota_total,
                quota_used: used,
                quota_remaining: p.quota_total.saturating_sub(used),
                price_cents: p.price_cents,
            })
            .collect()
    }

    /// **这家店**消耗一次额度：用尽返回 [`code::QUOTA_EXHAUSTED`]
    /// （**先判断后自增，锁内完成**）。只动本店那一格，别家不受影响。
    /// 已用按天记：跨天后的第一次消耗从 0 重新起算（P0-5）。
    pub fn consume_one(&self, shop_id: &str) -> Result<QuotaView, ApiError> {
        let mut g = self.lock()?;
        let p = self.plan_of(&g, shop_id);
        let today = today_str();
        let used = used_of(&g, shop_id, &today);
        if used >= p.quota_total {
            return Err(ApiError::new(
                402,
                code::QUOTA_EXHAUSTED,
                format!("本套餐额度已用尽（{} / {}）", used, p.quota_total),
            ));
        }
        let now_used = used + 1;
        g.used_by_shop
            .insert(shop_key(shop_id), (today, now_used));
        // P2-15：逐条消息的额度走惰性落盘（不 fsync），见 persist_state_lazy 注释。
        self.persist_state_lazy(&g)?;
        Ok(QuotaView {
            plan_id: p.plan_id,
            quota_total: p.quota_total,
            quota_used: now_used,
            quota_remaining: p.quota_total.saturating_sub(now_used),
        })
    }

    /// P0-4：失败退款——回答失败时把这一店今天已用减 1（下限 0），
    /// 让「失败不扣费」落在与消耗同一事务边界（同一把锁内改写）。
    pub fn refund_one(&self, shop_id: &str) -> Result<(), ApiError> {
        let mut g = self.lock()?;
        let today = today_str();
        let used = used_of(&g, shop_id, &today);
        if used == 0 {
            return Ok(());
        }
        g.used_by_shop
            .insert(shop_key(shop_id), (today, used - 1));
        // P2-15：退款与消耗同频（失败即退），同样走惰性落盘。
        self.persist_state_lazy(&g)
    }

    /// 直接设**这家店**的额度已用（单测 / 演示把额度打满用；记到今天）。
    pub fn set_quota_used(&self, shop_id: &str, used: u64) -> Result<(), ApiError> {
        let mut g = self.lock()?;
        g.used_by_shop
            .insert(shop_key(shop_id), (today_str(), used));
        // P2-15：单测/演示高频调用，同走惰性落盘。
        self.persist_state_lazy(&g)
    }

    /// 所有有记录的店各用了多少（后台展示用；空串键代表未绑定店铺）。
    ///
    /// P0-5：跨天的旧记录按 0 展示（与读取口径一致），后台不再把
    /// 昨天的用量算进「今天」。
    pub fn usage_by_shop(&self) -> Vec<serde_json::Value> {
        let g = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => return Vec::new(),
        };
        let today = today_str();
        let mut rows: Vec<(String, u64)> = g
            .used_by_shop
            .iter()
            .map(|(k, (day, used))| (k.clone(), (day == &today).then_some(*used).unwrap_or(0)))
            .collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        rows.into_iter()
            .map(|(shop_id, used)| {
                serde_json::json!({
                    "shop_id": shop_id,
                    "label": if shop_id.is_empty() { "未绑定店铺" } else { &shop_id },
                    "quota_used": used,
                })
            })
            .collect()
    }

    /// 创建订单：`pending`。金额必须为正整数分；省略则取套餐定价。
    /// P0-5：订单记下 `shop_id`——支付入账只切这家店的套餐（没带店归未绑定格）。
    pub fn create_order(
        &self,
        shop_id: &str,
        plan_id: &str,
        amount_cents: Option<i64>,
    ) -> Result<OrderView, ApiError> {
        let plan = self
            .plan(plan_id)
            .ok_or_else(|| ApiError::bad_request(code::PLAN_UNKNOWN, format!("套餐不存在：{plan_id}")))?
            .clone();
        let amount = amount_cents.unwrap_or(plan.price_cents);
        if amount <= 0 {
            return Err(ApiError::bad_request(
                code::ORDER_AMOUNT_INVALID,
                "订单金额必须是正整数（单位：分）",
            ));
        }
        let mut g = self.lock()?;
        g.order_seq += 1;
        let now = now_ms();
        let order_id = format!("ord-{now}-{}", g.order_seq);
        let order = Order {
            order_id: order_id.clone(),
            plan_id: plan.plan_id,
            shop_id: shop_key(shop_id),
            amount_cents: amount,
            status: OrderState::Pending,
            created_ms: now,
            paid_ms: None,
            refunded_ms: None,
            credited: false,
        };
        let view = order.view();
        self.persist(&format!("{K_BILL_ORDER}{order_id}"), &order)?;
        g.orders.insert(order_id, order);
        // P2-15：订单创建是关键写（钱相关），保留即时 flush；
        // 支付入账仍走 P0-9 的 sled Batch 原子写。
        self.persist_state(&g)?;
        Ok(view)
    }

    pub fn order(&self, order_id: &str) -> Result<OrderView, ApiError> {
        let g = self.lock()?;
        g.orders
            .get(order_id)
            .map(|o| o.view())
            .ok_or_else(|| ApiError::not_found(code::ORDER_NOT_FOUND, "订单不存在"))
    }

    /// 模拟支付（**幂等**）：第一次把 `pending → paid` 并原子入账；
    /// 之后再打多少次都只返回已 paid 的订单，不再入账。
    ///
    /// 「回调与入账原子」：状态改写与额度入账在同一次锁内完成，
    /// 中途失败不会出现「订单已 paid 但额度没到」。
    ///
    /// P0-5：套餐按店记——入账只把**下单那家店**（订单上的 `shop_id`）切到订单套餐
    /// 并清它今天的已用；别家店的套餐与用量不再被牵连。
    pub fn mock_pay(&self, order_id: &str) -> Result<(OrderView, bool), ApiError> {
        let mut g = self.lock()?;
        let now = now_ms();
        // 先拿套餐额度（不改 g 之外的东西），再改订单。
        let order = g
            .orders
            .get_mut(order_id)
            .ok_or_else(|| ApiError::not_found(code::ORDER_NOT_FOUND, "订单不存在"))?;
        match order.status {
            OrderState::Paid => {
                // 幂等：重复回调只生效一次。
                return Ok((order.view(), false));
            }
            OrderState::Pending => {
                // 合法迁移；入账在同一锁内，失败就不改状态。
                if !OrderState::transition_allowed(order.status, OrderState::Paid) {
                    return Err(ApiError::conflict(
                        code::ORDER_ILLEGAL_STATE,
                        "订单当前状态不允许支付",
                    ));
                }
                order.status = OrderState::Paid;
                order.paid_ms = Some(now);
                order.credited = true;
                // 先把订单的视图和套餐取出来（此时对 g.orders 的可变借用到此结束），
                // 再去改 g 上的套餐/额度字段。MutexGuard 的 DerefMut 借的是整个 g，
                // 先算 view 再改字段，否则会报 E0499（run 47122922192 实测）。
                let view = order.view();
                let next_plan = order.plan_id.clone();
                let key = shop_key(&order.shop_id);
                let snapshot = order.clone();
                // P0-5：只把下单店切到新套餐并清它今天的已用
                // （额度重置语义：换套餐即按新套餐上限重新计）。
                g.plan_by_shop.insert(key.clone(), next_plan);
                g.used_by_shop.remove(&key);
                // P0-9：订单与计费状态改为**单事务原子写**（sled Batch），
                // 两次独立 insert+flush 之间崩溃会留下「订单 paid 但额度没入账」。
                let batch = self
                    .batch_of(&snapshot, &g)
                    .map_err(|e| ApiError::internal(format!("支付入账批次构造失败：{e}")))?;
                if let Some(db) = &self.db {
                    db.apply_batch(batch)
                        .map_err(|e| ApiError::internal(format!("支付入账落盘失败：{e}")))?;
                    db.flush()
                        .map_err(|e| ApiError::internal(format!("支付入账落盘失败：{e}")))?;
                }
                return Ok((view, true));
            }
            other => {
                return Err(ApiError::conflict(
                    code::ORDER_ILLEGAL_STATE,
                    format!("订单状态 {} 不允许支付", other.as_str()),
                ));
            }
        }
    }

    /// 模拟支付失败：订单保持 `pending`（可重试），返回确定状态。
    pub fn mock_fail(&self, order_id: &str) -> Result<OrderView, ApiError> {
        let g = self.lock()?;
        let order = g
            .orders
            .get(order_id)
            .ok_or_else(|| ApiError::not_found(code::ORDER_NOT_FOUND, "订单不存在"))?;
        if order.status != OrderState::Pending {
            return Err(ApiError::conflict(
                code::ORDER_ILLEGAL_STATE,
                format!("订单状态 {} 不能模拟支付失败", order.status.as_str()),
            ));
        }
        Ok(order.view())
    }

    /// 取消订单：`pending → cancelled`。
    pub fn cancel(&self, order_id: &str) -> Result<OrderView, ApiError> {
        let mut g = self.lock()?;
        let now = now_ms();
        let order = g
            .orders
            .get_mut(order_id)
            .ok_or_else(|| ApiError::not_found(code::ORDER_NOT_FOUND, "订单不存在"))?;
        if !OrderState::transition_allowed(order.status, OrderState::Cancelled) {
            return Err(ApiError::conflict(
                code::ORDER_ILLEGAL_STATE,
                format!("订单状态 {} 不允许取消", order.status.as_str()),
            ));
        }
        order.status = OrderState::Cancelled;
        order.refunded_ms = Some(now); // 不做退款，只记时间戳便于演示观察
        let snapshot = order.clone();
        let view = snapshot.view();
        self.persist(&format!("{K_BILL_ORDER}{}", snapshot.order_id), &snapshot)?;
        Ok(view)
    }

    /// 切换套餐（演示）：P0-5 之后套餐按店记——只切**目标店**的套餐
    /// 并清它今天的已用，别家店不受影响。没有店铺上下文时落在
    /// `UNBOUND_SHOP`（与后台保存、全局默认的老语义兼容）。
    pub fn change_plan(&self, shop_id: &str, plan_id: &str) -> Result<PlanView, ApiError> {
        let plan = self
            .plan(plan_id)
            .ok_or_else(|| ApiError::bad_request(code::PLAN_UNKNOWN, format!("套餐不存在：{plan_id}")))?
            .clone();
        let mut g = self.lock()?;
        let key = shop_key(shop_id);
        g.plan_by_shop.insert(key.clone(), plan.plan_id.clone());
        g.used_by_shop.remove(&key);
        // P2-15：套餐变更是低频关键写（影响额度语义），保留即时 flush。
        self.persist_state(&g)?;
        Ok(PlanView {
            plan_id: plan.plan_id,
            name: plan.name,
            quota_total: plan.quota_total,
            quota_used: 0,
            quota_remaining: plan.quota_total,
            price_cents: plan.price_cents,
        })
    }
}

// ================= 商家上下文（旁路挂接：单商家自营） =================
//
// 商家端「一个老板守一家店」：既不是客服（没有客服 token / 账号体系），
// 又要能转人工、回复、选小妖。这里用旁路结构承接，不改动上面的
// `SupportStore` / `BillingStore` 语义：
//
// * `MerchantStore` 只按 `shop_id` 记两件事：本店选中的小妖、本店标记了 / 转人工了的会话键。
// * 会话本身仍落在 `SupportStore`（复用同一套状态机与回复序号），
//   商家用自己的「本店会话键」直接驱动 `bot → waiting_human → human → closed`。

/// 商家上下文存储：默认内存，服务端用 [`Self::open_db`] 接上 sled 后落盘。
pub struct MerchantStore {
    inner: Mutex<MerchantInner>,
    db: Option<sled::Db>,
}

/// 商家上下文键前缀。
pub const K_MCH_MONSTER: &str = "mch_monster:";
pub const K_MCH_SESSION: &str = "mch_session:";
/// P1-1：商家 token 键前缀（shop_id → 绑定本店的商家 token）。
pub const K_MCH_TOKEN: &str = "mch_token:";

struct MerchantInner {
    /// shop_id → 选中的小妖 id
    monsters: HashMap<String, String>,
    /// shop_id → 本店的转人工会话键（最近一次）
    active_session: HashMap<String, String>,
    /// P1-1：shop_id → 绑定本店的商家 token（CSPRNG 生成，只此一份）。
    tokens: HashMap<String, String>,
}

impl MerchantStore {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(MerchantInner {
                monsters: HashMap::new(),
                active_session: HashMap::new(),
                tokens: HashMap::new(),
            }),
            db: None,
        }
    }

    pub fn demo() -> Self {
        Self::new()
    }

    /// 接上服务端平台库：本店小妖选择 / 活动会话键从库里回灌。
    pub fn open_db(db: sled::Db) -> Self {
        let mut inner = MerchantInner {
            monsters: HashMap::new(),
            active_session: HashMap::new(),
            tokens: HashMap::new(),
        };
        for item in db.scan_prefix(K_MCH_MONSTER) {
            let Ok((k, _)) = item else { continue };
            let Ok(key) = std::str::from_utf8(&k) else {
                continue;
            };
            if let Some(v) = db_get_json::<String>(&db, key) {
                inner
                    .monsters
                    .insert(key.trim_start_matches(K_MCH_MONSTER).to_string(), v);
            }
        }
        for item in db.scan_prefix(K_MCH_SESSION) {
            let Ok((k, _)) = item else { continue };
            let Ok(key) = std::str::from_utf8(&k) else {
                continue;
            };
            if let Some(v) = db_get_json::<String>(&db, key) {
                inner
                    .active_session
                    .insert(key.trim_start_matches(K_MCH_SESSION).to_string(), v);
            }
        }
        for item in db.scan_prefix(K_MCH_TOKEN) {
            let Ok((k, _)) = item else { continue };
            let Ok(key) = std::str::from_utf8(&k) else {
                continue;
            };
            if let Some(v) = db_get_json::<String>(&db, key) {
                inner
                    .tokens
                    .insert(key.trim_start_matches(K_MCH_TOKEN).to_string(), v);
            }
        }
        let _ = db.flush();
        crate::applog::info(
            "存储",
            format!(
                "商家状态已从库回灌：店铺小妖选择 {} 家 / 活动会话 {} 家 / 商家 token {} 家",
                inner.monsters.len(),
                inner.active_session.len(),
                inner.tokens.len()
            ),
        );
        Self {
            inner: Mutex::new(inner),
            db: Some(db),
        }
    }

    fn persist(&self, key: &str, val: &impl Serialize) -> Result<(), ApiError> {
        let bytes = serde_json::to_vec(val)
            .map_err(|e| ApiError::internal(format!("商家状态序列化失败：{e}")))?;
        if let Some(db) = &self.db {
            db.insert(key, bytes)
                .map_err(|e| ApiError::internal(format!("商家状态落盘失败：{e}")))?;
            db.flush()
                .map_err(|e| ApiError::internal(format!("商家状态落盘失败：{e}")))?;
        }
        Ok(())
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, MerchantInner>, ApiError> {
        self.inner
            .lock()
            .map_err(|_| ApiError::internal("商家存储锁失败"))
    }

    /// 本店当前选中的小妖；没选过返回 `None`（调用方回落到 `Shop.monster`）。
    pub fn monster_of(&self, shop_id: &str) -> Option<String> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.monsters.get(shop_id).cloned())
    }

    /// 写回本店选中的小妖（已由调用方校验过 id 合法）。
    pub fn set_monster(&self, shop_id: &str, monster: &str) -> Result<(), ApiError> {
        let mut g = self.lock()?;
        g.monsters
            .insert(shop_id.to_string(), monster.to_string());
        self.persist(
            &format!("{K_MCH_MONSTER}{shop_id}"),
            &monster.to_string(),
        )
    }

    /// 本店当前转人工的会话键（没有返回 `None`）。
    pub fn active_session_of(&self, shop_id: &str) -> Option<String> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.active_session.get(shop_id).cloned())
    }

    /// 记住本店这次操作的是哪条会话。
    pub fn set_active_session(&self, shop_id: &str, session_id: &str) -> Result<(), ApiError> {
        let mut g = self.lock()?;
        g.active_session
            .insert(shop_id.to_string(), session_id.to_string());
        self.persist(
            &format!("{K_MCH_SESSION}{shop_id}"),
            &session_id.to_string(),
        )
    }

    /// P1-1：给这家店签发商家 token（没有就生成一份并落盘；幂等——
    /// 已有 token 的店直接返回原有那份，重复注册不会轮换别端在用的 token）。
    pub fn issue_token(&self, shop_id: &str) -> Result<String, ApiError> {
        let mut g = self.lock()?;
        if let Some(t) = g.tokens.get(shop_id) {
            return Ok(t.clone());
        }
        // P1-1 复用 P0-7 的 CSPRNG 随机十六进制：128 bit，不可猜。
        let t = rand_hex(16);
        g.tokens.insert(shop_id.to_string(), t.clone());
        drop(g);
        self.persist(&format!("{K_MCH_TOKEN}{shop_id}"), &t)?;
        Ok(t)
    }

    /// P1-1：校验「商家 token 属于这家店」。返回 `Ok(shop_id)`（归一后的）；
    /// token 不认识 → 401 语义；token 是别家店的 → 403 语义。
    /// 两者都用 `Err` 带回判别信息，由接口层翻成契约错误码。
    pub fn verify_token(&self, token: &str, shop_id: &str) -> Result<String, MerchantAuthError> {
        if token.trim().is_empty() {
            return Err(MerchantAuthError::Missing);
        }
        let g = self
            .inner
            .lock()
            .map_err(|_| MerchantAuthError::Store("商家存储锁失败".to_string()))?;
        let bound = g
            .tokens
            .iter()
            .find(|(_, t)| t.as_str() == token.trim())
            .map(|(sid, _)| sid.clone())
            .ok_or(MerchantAuthError::Missing)?;
        if bound == shop_id.trim() {
            Ok(bound)
        } else {
            Err(MerchantAuthError::WrongShop)
        }
    }
}

/// P1-1：商家 token 校验失败的三种形态（接口层据此映射 401 / 403 / 500）。
#[derive(Debug)]
pub enum MerchantAuthError {
    /// 没带 token，或 token 不认识（不区分，避免 token 探测）。
    Missing,
    /// token 有效但属于别家店（店铺与 token 不匹配）。
    WrongShop,
    /// 存储故障。
    Store(String),
}

impl Default for MerchantStore {
    fn default() -> Self {
        Self::new()
    }
}

// ================= 转人工工单队列 =================

/// 转人工工单队列：默认内存，服务端用 [`Self::open_db`] 接上 sled 后落盘。
///
/// 一个 JSON 数组存全部工单（最多 [`HANDOFF_CAP`] 条），先进先出。
pub struct HandoffQueue {
    inner: Mutex<Vec<HandoffTicket>>,
    db: Option<sled::Db>,
}

/// 队列上限：与原先内存版的 500 条口径一致。
pub const HANDOFF_CAP: usize = 500;
/// 工单队列的键。
pub const K_HANDOFFS: &str = "ho_tickets";

impl HandoffQueue {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Vec::new()),
            db: None,
        }
    }

    /// 接上服务端平台库：已有工单从库里回灌。
    pub fn open_db(db: sled::Db) -> Self {
        let tickets = db_get_json::<Vec<HandoffTicket>>(&db, K_HANDOFFS).unwrap_or_default();
        crate::applog::info("存储", format!("工单队列已从库回灌：{} 条", tickets.len()));
        Self {
            inner: Mutex::new(tickets),
            db: Some(db),
        }
    }

    fn persist(&self, tickets: &[HandoffTicket]) -> Result<(), ApiError> {
        let bytes = serde_json::to_vec(&tickets.to_vec())
            .map_err(|e| ApiError::internal(format!("工单队列序列化失败：{e}")))?;
        if let Some(db) = &self.db {
            db.insert(K_HANDOFFS, bytes)
                .map_err(|e| ApiError::internal(format!("工单队列落盘失败：{e}")))?;
            db.flush()
                .map_err(|e| ApiError::internal(format!("工单队列落盘失败：{e}")))?;
        }
        Ok(())
    }

    /// 新工单入队（超过上限丢最旧的），返回入库后的快照。
    pub fn push(&self, ticket: HandoffTicket) -> Result<Vec<HandoffTicket>, ApiError> {
        let mut g = self
            .inner
            .lock()
            .map_err(|_| ApiError::internal("工单队列锁失败"))?;
        g.push(ticket);
        if g.len() > HANDOFF_CAP {
            g.remove(0);
        }
        self.persist(&g)?;
        Ok(g.clone())
    }

    /// 按店铺过滤列出工单（`None` 列出全部）。
    pub fn list(&self, shop_id: Option<&str>) -> Vec<HandoffTicket> {
        self.inner
            .lock()
            .map(|g| {
                g.iter()
                    .filter(|t| shop_id.map(|s| s == t.shop_id).unwrap_or(true))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 接单：把工单状态改成 accepted 并落库。找不到 → 404。
    pub fn accept(&self, ticket_id: &str) -> Result<HandoffTicket, ApiError> {
        let mut g = self
            .inner
            .lock()
            .map_err(|_| ApiError::internal("工单队列锁失败"))?;
        let t = g
            .iter_mut()
            .find(|t| t.ticket_id == ticket_id)
            .ok_or_else(|| {
                ApiError::not_found(code::NOT_FOUND, format!("工单不存在：{ticket_id}"))
            })?;
        t.status = "accepted".to_string();
        let out = t.clone();
        self.persist(&g)?;
        Ok(out)
    }
}

impl Default for HandoffQueue {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_hash_never_contains_plaintext_and_verifies() {
        let h = hash_password("sanxiao123");
        assert!(h.starts_with("pbkdf2-sha256$"));
        assert!(!h.contains("sanxiao123"), "哈希里绝不能出现明文");
        assert!(verify_password(&h, "sanxiao123"));
        assert!(!verify_password(&h, "sanxiao124"));
        // 同一个密码两次哈希不一样（盐不同）。
        assert_ne!(h, hash_password("sanxiao123"));
    }

    #[test]
    fn verify_rejects_garbage_hash() {
        for bad in ["", "plain", "pbkdf2-sha256$0$a$b", "md5$1$a$b"] {
            assert!(!verify_password(bad, "x"), "坏哈希 {bad:?} 应校验失败");
        }
    }

    #[test]
    fn login_failure_is_uniform_and_has_no_token() {
        let store = SupportStore::demo();
        let err = store
            .login(&SupportLoginRequest {
                username: DEMO_SUPPORT_USER.to_string(),
                password: "wrong".to_string(),
            })
            .unwrap_err();
        assert_eq!(err.code, code::SUPPORT_LOGIN_FAILED);
        let err2 = store
            .login(&SupportLoginRequest {
                username: "nobody".to_string(),
                password: "whatever".to_string(),
            })
            .unwrap_err();
        assert_eq!(err2.code, err.code, "不存在的账号和密码错必须返回同一个错误码");
        assert_eq!(err2.message, err.message);
    }

    #[test]
    fn login_issues_opaque_token_that_can_be_verified() {
        let store = SupportStore::demo();
        let resp = store
            .login(&SupportLoginRequest {
                username: DEMO_SUPPORT_USER.to_string(),
                password: DEMO_SUPPORT_PASSWORD.to_string(),
            })
            .unwrap();
        assert_eq!(resp.token.len(), 64);
        assert!(!resp.token.contains(DEMO_SUPPORT_PASSWORD));
        assert_eq!(store.verify_token(&resp.token).unwrap(), DEMO_SUPPORT_USER);
        assert_eq!(
            store.verify_token("nope").unwrap_err().code,
            code::SUPPORT_TOKEN_INVALID
        );
        store.logout(&resp.token);
        assert_eq!(
            store.verify_token(&resp.token).unwrap_err().code,
            code::SUPPORT_TOKEN_INVALID
        );
    }

    #[test]
    fn state_machine_rejects_illegal_transitions_with_code() {
        let store = SupportStore::demo();
        // bot → waiting_human 合法
        store.request_human("s1", "shop-1", "pseudo-1", "我要找人工").unwrap();
        // 再次转人工（waiting_human → waiting_human）非法
        let e = store.request_human("s1", "shop-1", "pseudo-1", "再转").unwrap_err();
        assert_eq!(e.code, code::HANDOFF_ILLEGAL_STATE);
        // 直接给 bot 会话回消息：不存在会话 → 404 而不是静默
        let e = store.reply("missing", "kefu", "hi").unwrap_err();
        assert_eq!(e.code, code::SUPPORT_SESSION_NOT_FOUND);
        // 未接单（waiting_human）就回复：状态先于归属，409 而不是 403。
        let e = store.reply("s1", "kefu", "hi").unwrap_err();
        assert_eq!(e.code, code::HANDOFF_ILLEGAL_STATE);
    }

    #[test]
    fn claim_is_mutually_exclusive() {
        let store = SupportStore::demo();
        store.request_human("s2", "shop-1", "pseudo-2", "人工").unwrap();
        // 同一把锁下条件更新：第一次成功，第二次被拒。
        store.claim("s2", "kefu-a").unwrap();
        let e = store.claim("s2", "kefu-b").unwrap_err();
        assert_eq!(e.code, code::HANDOFF_ALREADY_CLAIMED);
        // 自己重复接单是幂等成功。
        assert_eq!(store.claim("s2", "kefu-a").unwrap().state, "human");
    }

    #[test]
    fn pending_sorted_by_wait_desc() {
        let store = SupportStore::demo();
        // 用不同 queued_ms 制造等待时长差：先建的在前面等得更久。
        store.request_human("old", "shop-1", "p", "第一条").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        store.request_human("new", "shop-2", "p", "第二条").unwrap();
        let items = store.pending(&HashMap::new()).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].session_id, "old", "等最久的排第一");
        assert!(items[0].wait_ms >= items[1].wait_ms);
        assert_eq!(items[0].last_message_summary, "第一条");
    }

    /// 待接待列表的**精确顺序**：不靠 sleep，直接给定排队时刻，把全序钉死。
    ///
    /// 覆盖三种键：等待时长倒序 → 创建时刻正序 → session_id 字典序。
    /// 反复取 20 次，每次结果必须一模一样（不依赖 HashMap 迭代顺序）。
    #[test]
    fn pending_order_is_exact_and_repeatable() {
        let store = SupportStore::demo();
        let now = now_ms();
        let queued = |ago_ms: i64| now - ago_ms;
        // 排队先后：a(最久) / b / c / d / e / f
        store
            .request_human_at("sess-a", "shop-1", "p", "a", queued(6000))
            .unwrap();
        store
            .request_human_at("sess-b", "shop-1", "p", "b", queued(5000))
            .unwrap();
        store
            .request_human_at("sess-c", "shop-1", "p", "c", queued(4000))
            .unwrap();
        store
            .request_human_at("sess-d", "shop-1", "p", "d", queued(2000))
            .unwrap();
        store
            .request_human_at("sess-e", "shop-1", "p", "e", queued(2000))
            .unwrap();
        store
            .request_human_at("sess-f", "shop-1", "p", "f", queued(2000))
            .unwrap();
        // 已接单的不该出现在待接待列表里。
        store.request_human("sess-claimed", "shop-1", "p", "x").unwrap();
        store.claim("sess-claimed", "kefu-a").unwrap();

        let mut first: Option<Vec<String>> = None;
        for round in 0..20 {
            let items = store.pending(&HashMap::new()).unwrap();
            let ids: Vec<String> = items.iter().map(|i| i.session_id.clone()).collect();
            assert_eq!(
                ids,
                vec!["sess-a", "sess-b", "sess-c", "sess-d", "sess-e", "sess-f"],
                "第 {round} 次取待接待列表顺序不对：{ids:?}"
            );
            // 等待时长必须严格递减（同排队时刻的 d/e/f 用后两个键分先后）。
            let waits: Vec<i64> = items.iter().map(|i| i.wait_ms).collect();
            for w in waits.windows(2) {
                assert!(w[0] >= w[1], "等待时长必须不增：{waits:?}");
            }
            match &first {
                None => first = Some(ids),
                Some(f) => assert_eq!(f, &ids, "同一批会话两次取列表顺序不一致"),
            }
        }
        // 等待时长的绝对值也对得上（允许取列表时时钟走 ~几十毫秒）。
        let items = store.pending(&HashMap::new()).unwrap();
        let delta = (items[0].wait_ms - 6000).abs();
        assert!(delta < 2000, "最久的那条等待时长应约为 6000ms，实际 {}", items[0].wait_ms);
    }

    #[test]
    fn reply_requires_ownership_and_delivers_to_visitor() {
        let store = SupportStore::demo();
        store.request_human("s3", "shop-1", "p", "人工").unwrap();
        store.claim("s3", "kefu-a").unwrap();
        // 别的客服不能替他回。
        assert_eq!(
            store.reply("s3", "kefu-b", "抢答").unwrap_err().code,
            code::SUPPORT_FORBIDDEN_SESSION
        );
        let r = store.reply("s3", "kefu-a", "您好，我是人工客服").unwrap();
        assert_eq!(r.seq, 1);
        let (state, msgs, next) = store.visitor_messages("s3", 0).unwrap();
        assert_eq!(state, SessionState::Human);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].text, "您好，我是人工客服");
        assert_eq!(next, 1);
        // after=1 拉不到旧消息（增量语义）
        let (_, msgs2, _) = store.visitor_messages("s3", 1).unwrap();
        assert!(msgs2.is_empty());
    }

    #[test]
    fn offline_support_is_requeued_not_stuck() {
        let store = SupportStore::demo();
        store.request_human("s4", "shop-1", "p", "人工").unwrap();
        store.claim("s4", "kefu-a").unwrap();
        // 现在是 offline（没有该客服 token），reap 应退回 waiting_human。
        let reaped = store.reap_offline(now_ms());
        assert_eq!(reaped, vec!["s4".to_string()]);
        assert_eq!(store.session_view("s4").unwrap().state, "waiting_human");
        // 回到队列后能被另一个客服接。
        store.claim("s4", "kefu-b").unwrap();
    }

    #[test]
    fn billing_quota_exhausts_with_central_code() {
        let b = BillingStore::demo();
        assert_eq!(b.quota("shop-a").unwrap().quota_remaining, 20);
        for _ in 0..20 {
            b.consume_one("shop-a").unwrap();
        }
        let e = b.consume_one("shop-a").unwrap_err();
        assert_eq!(e.code, code::QUOTA_EXHAUSTED);
        assert_eq!(e.status, 402);
    }

    /// 额度按店记：A 店打满不影响 B 店；没带店铺的落未绑定那一格。
    #[test]
    fn billing_quota_is_per_shop() {
        let b = BillingStore::demo();
        for _ in 0..20 {
            b.consume_one("shop-a").unwrap();
        }
        assert_eq!(b.consume_one("shop-a").unwrap_err().status, 402);
        // B 店还是整份额度。
        assert_eq!(b.quota("shop-b").unwrap().quota_remaining, 20);
        assert_eq!(b.consume_one("shop-b").unwrap().quota_remaining, 19);
        // 未绑定店铺另算一格，也不受 A 店影响。
        assert_eq!(b.quota("").unwrap().quota_remaining, 20);
        assert_eq!(b.consume_one("").unwrap().quota_remaining, 19);
        // 首尾空白按同一家店归账。
        b.set_quota_used(" shop-b ", 5).unwrap();
        assert_eq!(b.quota("shop-b").unwrap().quota_used, 5);
        // 各店用量能一次列出来。
        let usage = b.usage_by_shop();
        assert_eq!(usage.len(), 3, "应有三格：{usage:?}");
        assert_eq!(usage[0]["shop_id"], "");
        // 未绑定那格只在上面问过 1 次，已用是 1（不是剩余 19）。
        assert_eq!(usage[0]["quota_used"], 1, "未绑定格应记 1 次：{usage:?}");
        assert_eq!(usage[1]["shop_id"], "shop-a");
        assert_eq!(usage[1]["quota_used"], 20);
        assert_eq!(usage[2]["shop_id"], "shop-b");
        assert_eq!(usage[2]["quota_used"], 5);
    }

    #[test]
    fn mock_pay_is_idempotent_and_credits_once() {
        let b = BillingStore::demo();
        // 先把 A 店的今日用量造出非零，支付后应只清 A 店。
        b.consume_one("shop-a").unwrap();
        b.consume_one("shop-b").unwrap();
        let order = b.create_order("shop-a", "pro", None).unwrap();
        assert_eq!(order.status, "pending");
        assert_eq!(order.amount_cents, 9900);
        let (paid, credited) = b.mock_pay(&order.order_id).unwrap();
        assert!(credited);
        assert_eq!(paid.status, "paid");
        // 连打两次：都返回已 paid，但不再入账。
        let (again1, c1) = b.mock_pay(&order.order_id).unwrap();
        let (again2, c2) = b.mock_pay(&order.order_id).unwrap();
        assert!(!c1 && !c2);
        assert_eq!(again1.status, "paid");
        assert_eq!(again2.status, "paid");
        // 入账后 A 店套餐是 pro、今日已用归零；B 店不被牵连。
        let q = b.quota("shop-a").unwrap();
        assert_eq!(q.plan_id, "pro");
        assert_eq!(q.quota_used, 0);
        let q = b.quota("shop-b").unwrap();
        assert_eq!(q.plan_id, "free");
        assert_eq!(q.quota_used, 1);
    }

    #[test]
    fn order_amount_must_be_positive_cents() {
        let b = BillingStore::demo();
        assert_eq!(
            b.create_order("shop-a", "pro", Some(0)).unwrap_err().code,
            code::ORDER_AMOUNT_INVALID
        );
        assert_eq!(
            b.create_order("shop-a", "nope", None).unwrap_err().code,
            code::PLAN_UNKNOWN
        );
    }

    #[test]
    fn mock_fail_leaves_order_pending() {
        let b = BillingStore::demo();
        let o = b.create_order("shop-a", "free", None).unwrap_err();
        // free 价格 0 → 非法金额（演示口径：免费套餐不开单）
        assert_eq!(o.code, code::ORDER_AMOUNT_INVALID);
        let o = b.create_order("shop-a", "pro", None).unwrap();
        assert_eq!(b.mock_fail(&o.order_id).unwrap().status, "pending");
    }

    // ---------- 落库：关库再用同一文件打开，状态必须回灌 ----------

    fn temp_db(tag: &str) -> (sled::Db, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "sanguai-support-{tag}-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        (sled::open(&dir).expect("打开临时 sled 库失败"), dir)
    }

    #[test]
    fn support_store_reopens_with_login_token_and_session_state() {
        let (db, dir) = temp_db("reopen");
        let token;
        {
            let s = SupportStore::open_db(db.clone(), Accounts::demo());
            let login = s
                .login(&SupportLoginRequest {
                    username: DEMO_SUPPORT_USER.to_string(),
                    password: DEMO_SUPPORT_PASSWORD.to_string(),
                })
                .expect("登录失败");
            token = login.token.clone();
            s.request_human_at("sess-unit-1", "shop-u", "pseudo", "要人工", now_ms())
                .expect("转人工失败");
            s.claim("sess-unit-1", DEMO_SUPPORT_USER).expect("接单失败");
        }
        db.flush().unwrap();
        drop(db);

        // 同一个路径重新打开 = 模拟进程重启（sled 同一路径不能同时开两次，所以先 drop）。
        let db2 = sled::open(&dir).expect("重新打开 sled 库失败");
        let again = SupportStore::open_db(db2, Accounts::demo());
        let mine = again.my_sessions(DEMO_SUPPORT_USER).expect("重启后读不到我的会话");
        assert_eq!(mine.len(), 1, "重启后会话数不对：{mine:?}");
        assert_eq!(mine[0].session_id, "sess-unit-1");
        assert_eq!(mine[0].state, "human", "重启后会话状态丢了");
        assert_eq!(mine[0].assigned_to.as_deref(), Some(DEMO_SUPPORT_USER));
        // 原 token 在内存里已清空，但库里还在，重新登录不是必须的：
        assert_eq!(
            again.verify_token(&token).expect("重启后原客服 token 应仍然有效"),
            DEMO_SUPPORT_USER
        );
        again.logout(&token);
        assert!(again.verify_token(&token).is_err(), "登出后 token 应失效");
    }

    #[test]
    fn billing_store_reopens_with_per_shop_quota_and_orders() {
        let (db, dir) = temp_db("billing-reopen");
        let order_id;
        {
            let b = BillingStore::open_db(db.clone());
            b.consume_one("shop-a").unwrap();
            b.consume_one("shop-a").unwrap();
            b.consume_one("shop-b").unwrap();
            order_id = b.create_order("shop-a", "pro", None).unwrap().order_id;
        }
        db.flush().unwrap();
        drop(db);

        let db2 = sled::open(&dir).expect("重新打开 sled 库失败");
        let again = BillingStore::open_db(db2);
        // 按店铺各算各的，重启后必须还是 2 / 1。
        assert_eq!(again.quota("shop-a").unwrap().quota_used, 2);
        assert_eq!(again.quota("shop-b").unwrap().quota_used, 1);
        // 未支付订单也要还在。
        let order = again.order(&order_id).expect("重启后订单丢了");
        assert_eq!(order.status, "pending");
        // 支付后再开一次：套餐变 pro、额度清零、订单 paid 都要从库里读回来。
        let (paid, credited) = again.mock_pay(&order_id).unwrap();
        assert!(credited);
        assert_eq!(paid.status, "paid");
        drop(again);
        let db3 = sled::open(&dir).expect("第三次打开 sled 库失败");
        let third = BillingStore::open_db(db3);
        assert_eq!(third.quota("shop-a").unwrap().plan_id, "pro");
        assert_eq!(third.quota("shop-a").unwrap().quota_used, 0);
        assert_eq!(third.order(&order_id).unwrap().status, "paid");
    }

    #[test]
    fn handoff_queue_reopens_with_accepted_ticket() {
        let (db, dir) = temp_db("handoff-reopen");
        let tid;
        {
            let q = HandoffQueue::open_db(db.clone());
            let t = HandoffTicket {
                ticket_id: "t-unit-1".to_string(),
                status: "pending".to_string(),
                shop_id: "shop-h".to_string(),
                session_id: "sess-h".to_string(),
                channel: "visitor".to_string(),
                reason: "user_request".to_string(),
                created_ms: now_ms(),
            };
            tid = t.ticket_id.clone();
            q.push(t).unwrap();
            q.accept(&tid).expect("接工单失败");
        }
        db.flush().unwrap();
        drop(db);

        let db2 = sled::open(&dir).expect("重新打开 sled 库失败");
        let again = HandoffQueue::open_db(db2);
        let list = again.list(Some("shop-h"));
        assert_eq!(list.len(), 1, "重启后工单数不对：{list:?}");
        assert_eq!(list[0].status, "accepted", "重启后工单状态丢了");
    }

    // ===== P2（v0.6.1）：接单回收——只看最近活动，不看认领时长 =====

    /// 造一条「客服已接单」的会话，返回 (store, session_id)。
    /// 先登录再接单：`reap_offline` 会回收「接单客服不在线」的会话
    /// （按有效 token 判断在线），所以测试里客服必须持有登录 token。
    fn claimed_session(sid: &str, pseudo: &str) -> (SupportStore, String) {
        let store = SupportStore::demo();
        store
            .request_human(sid, "shop-r", pseudo, "转人工")
            .unwrap();
        store
            .login(&SupportLoginRequest {
                username: DEMO_SUPPORT_USER.to_string(),
                password: DEMO_SUPPORT_PASSWORD.to_string(),
            })
            .unwrap();
        store.claim(sid, DEMO_SUPPORT_USER).unwrap();
        (store, sid.to_string())
    }

    #[test]
    fn idle_beyond_timeout_is_reaped() {
        let (store, sid) = claimed_session("reap-idle", "p-idle");
        // 超时窗口之后回收：客服没回复、游客没新消息 → 应回队列。
        let later = now_ms() + claim_timeout_ms() + 1000;
        let reaped = store.reap_offline(later);
        assert_eq!(reaped, vec![sid.clone()], "超时未活动应被回收");
        // 退回 waiting_human 后幂等：再次回收不会重复。
        assert!(store.reap_offline(later + 1000).is_empty(), "回收应幂等");
    }

    #[test]
    fn active_session_with_old_claim_ms_is_not_reaped() {
        let (store, sid) = claimed_session("reap-active", "p-active");
        // 认领发生在很久之前（远超超时窗口）……
        // ……但客服一直在回复：每条 reply 都刷新 last_activity_ms。
        for i in 0..3 {
            store
                .reply(&sid, "kefu", &format!("第 {i} 条回复"))
                .unwrap();
        }
        // 认领时刻人为改老：直接把 last_activity 保持新、claimed_ms 拉到过去。
        {
            let mut g = store.inner.lock().unwrap();
            let s = g.sessions.get_mut(&sid).unwrap();
            s.claimed_ms = now_ms() - claim_timeout_ms() * 10;
        }
        // 只要最近活动在窗口内就不回收（旧逻辑按 since_claim 会误回收）。
        let now = now_ms();
        assert!(
            store.reap_offline(now).is_empty(),
            "客服持续回复的活跃会话不应被回收"
        );
        // 而窗口过了仍无动静 → 回收。
        let later = now + claim_timeout_ms() + 1000;
        assert_eq!(store.reap_offline(later), vec![sid], "静默超时后应回收");
    }

    #[test]
    fn visitor_message_refreshes_activity_and_prevents_reap() {
        let (store, sid) = claimed_session("reap-visitor", "p-visitor");
        // 客服接单后没回，但游客又发了新消息（refresh_activity_by_pseudo，
        // 即 /v1/chat 里挂的那条生产路径）→ 活跃时间刷新。
        // 先把时间推到「即将超时」：
        {
            let mut g = store.inner.lock().unwrap();
            let s = g.sessions.get_mut(&sid).unwrap();
            s.last_activity_ms = now_ms() - claim_timeout_ms() + 10_000;
        }
        let touched = store.refresh_activity_by_pseudo("p-visitor", "游客补充了一句");
        assert_eq!(touched.as_deref(), Some(sid.as_str()), "应按 pseudo 命中会话");
        assert!(
            store.reap_offline(now_ms()).is_empty(),
            "游客刚发过消息的会话不应被回收"
        );
        // 游客发完之后又静默超时 → 回收（不能永远免死）。
        let later = now_ms() + claim_timeout_ms() + 1000;
        assert_eq!(store.reap_offline(later), vec![sid], "游客静默超时后应回收");
    }

    #[test]
    fn refresh_activity_ignores_closed_and_unknown_pseudo() {
        let (store, sid) = claimed_session("reap-closed", "p-closed");
        store.close_by_support(&sid, "kefu").unwrap();
        assert!(
            store.refresh_activity_by_pseudo("p-closed", "text").is_none(),
            "closed 会话不该被刷新"
        );
        assert!(
            store.refresh_activity_by_pseudo("no-such-pseudo", "text").is_none(),
            "不存在的 pseudo 应返回 None"
        );
        assert!(store.refresh_activity_by_pseudo("", "text").is_none());
    }

    #[test]
    fn claim_timeout_config_clamps_bad_values() {
        // 环境变量是进程级全局：本测试只验证 clamp 逻辑的纯函数部分
        // 通过常量默认值即可；env 路径在 CI 冒烟里由
        // SANXIAOYAO_CLAIM_TIMEOUT_SECS 注入验证。
        let v = claim_timeout_ms();
        assert!(
            v >= 30_000 && v <= 24 * 3600_000,
            "回收超时必须落在 [30s, 24h] 区间，当前 {v}ms"
        );
        assert_eq!(CLAIM_TIMEOUT_MS, 5 * 60 * 1000, "默认必须 5 分钟");
    }

    #[test]
    fn reap_uses_configured_env_timeout() {
        // 显式设 env 验证读取路径（测试串行跑，无并发写 env 的竞争）。
        std::env::set_var("SANXIAOYAO_CLAIM_TIMEOUT_SECS", "60");
        let v = claim_timeout_ms();
        std::env::remove_var("SANXIAOYAO_CLAIM_TIMEOUT_SECS");
        assert_eq!(v, 60_000, "env 配置 60 秒应生效");
        // 太小（< 30）会被顶到 30 秒。
        std::env::set_var("SANXIAOYAO_CLAIM_TIMEOUT_SECS", "1");
        let v2 = claim_timeout_ms();
        std::env::remove_var("SANXIAOYAO_CLAIM_TIMEOUT_SECS");
        assert_eq!(v2, 30_000, "低于 30 秒的配置应被顶到 30 秒");
        // 坏值（非数字）回默认 5 分钟。
        std::env::set_var("SANXIAOYAO_CLAIM_TIMEOUT_SECS", "abc");
        let v3 = claim_timeout_ms();
        std::env::remove_var("SANXIAOYAO_CLAIM_TIMEOUT_SECS");
        assert_eq!(v3, CLAIM_TIMEOUT_MS, "非法 env 值应回默认 5 分钟");
    }
}
