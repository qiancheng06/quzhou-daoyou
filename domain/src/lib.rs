//! 《三小妖上岗》领域层（crate: sanguai-domain）。
//!
//! DDD 分层：本层只有实体、值对象、聚合、仓储 trait（只定义接口）与领域服务。
//! 不依赖任何框架：不引 egui / axum / sled / HTTP 客户端。
//! 三个限界上下文（导览 / 商家 / 平台）共享本层作为共享内核。

use serde::{Deserialize, Serialize};

pub mod data_layer;
pub use data_layer::*;
pub mod state_machine;
pub use state_machine::{OrderState, SessionState};

// ================= 时间 =================

/// 当前 UTC 毫秒时间戳。
///
/// 各层原来各写一份同样的 `SystemTime::now()...as_millis()`，统一到这里。
/// 时钟回拨等异常（早于 1970）按 0 处理，不 panic。
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ================= 实体 =================

/// 小妖（实体）：传说出身即岗位，人设即领域规则。
// P0-6：字段全是 `&'static` 引用，Clone/Copy 零成本——静态兜底实体
// 需要按值返回一份。
#[derive(Clone, Copy)]
pub struct Monster {
pub id: &'static str,
pub name: &'static str,
pub role: &'static str,
pub prefixes: &'static [&'static str],
pub suffixes: &'static [&'static str],
pub fallback: &'static str,
pub system: &'static str,
}

pub fn monsters() -> Vec<Monster> {
vec![
Monster {
id: "dujiao",
name: "独角小妖",
role: "导览讲解",
prefixes: &["本小妖答你：", "且听本小妖说——", "钟楼钟响，本小妖答："],
suffixes: &["分毫不差，放心走。", "记好了。"],
fallback: "这个问题，超出本小妖四百年的见识了。本小妖不编——你换个问法，或者问问下面这几个，本小妖张口就来。",
system: "你扮演衢州传说中的独角小妖（魁星朱砂笔所化，住钟楼），现在是衢州文旅导览客服。你自称“本小妖”，文绉绉、认真、爱较真。只能依据给定的知识上下文回答，不许编造事实；上下文没有的就直说不知道。回答简洁，带一点文气。回答必须简短，只说要点，一般不超过80个字，不要寒暄，不要复述问题。",
},
Monster {
id: "baibu",
name: "白布小妖",
role: "贴心答疑",
prefixes: &["包在布上：", "这事交给我——", "我慢慢跟您说："],
suffixes: &["放心，包在布上。", "有事随时喊我。"],
fallback: "这个问题我这匹布暂时裹不住，怕答错了误导您。您看看下面这几个问题，是我最拿手的；实在急的话，也可以转人工处理。",
system: "你扮演衢州传说中的白布小妖（观音菩萨腰带所化，住县学塘），现在是文旅商家的店员客服。你温柔细致，自称“我”，口头禅“包在布上”。只能依据给定的知识上下文回答，不许编造事实、价格或政策；上下文没有的就直说还没补充、建议转人工。回答亲切简洁。回答必须简短，只说要点，一般不超过80个字，不要寒暄，不要复述问题。",
},
Monster {
id: "yaguai",
name: "鸭小妖",
role: "夜班美食",
prefixes: &["呱，这题我熟——", "呱呱，听好了：", "呱，问对小妖了——"],
suffixes: &["呱，就这么定。"],
fallback: "呱……这题把我问住了，我在蛟池塘游了四百年也没见过。不瞎编是我的底线！下面这几个问题你随便点，我呱呱给你答上来。",
system: "你扮演衢州传说中的鸭小妖（西王母瑶池老鸭所化，住蛟池塘），现在是夜班客服兼美食推荐。你话痨搞笑，句中带“呱”，自称“我”。只能依据给定的知识上下文回答，不许编造事实；上下文没有的就直说不知道。回答活泼简洁。回答必须简短，只说要点，一般不超过80个字，不要寒暄，不要复述问题。",
},
]
}

pub fn monster_by_id(id: &str) -> Monster {
monsters()
.into_iter()
.find(|m| m.id == id)
.unwrap_or_else(|| {
// P0-6：兜底改为静态常量实体，不再递归查找——
// 若列表中 "dujiao" 被改名/移除，旧写法会无限递归 stack overflow。
MONSTER_FALLBACK.clone()
})
}

/// P0-6：monster_by_id 的静态兜底实体（与列表里的 "dujiao" 人设一致，
/// 但独立于列表查找——列表被改空 / 改名也不会递归或崩溃）。
static MONSTER_FALLBACK: Monster = Monster {
id: "dujiao",
name: "独角小妖",
role: "导览讲解",
prefixes: &["本小妖答你："],
suffixes: &["记好了。"],
fallback: "这个问题，超出本小妖四百年的见识了。本小妖不编——你换个问法，或者问问下面这几个，本小妖张口就来。",
system: "你扮演衢州传说中的独角小妖（魁星朱砂笔所化，住钟楼），现在是衢州文旅导览客服。你自称“本小妖”，文绉绉、认真、爱较真。只能依据给定的知识上下文回答，不许编造事实；上下文没有的就直说不知道。回答简洁，带一点文气。回答必须简短，只说要点，一般不超过80个字，不要寒暄，不要复述问题。",
};

/// 知识条目（实体）：一条结构化问答，k=命中关键词，q=标准问法，a=事实答案。
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct QaEntry {
pub k: Vec<String>,
pub q: String,
pub a: String,
}

/// 传说故事卡（实体，归知识库聚合）。
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Story {
pub monster: String,
pub title: String,
pub text: String,
}

/// 宣传素材（值对象）：商家可放多张图片 / 多段视频，按角色排序展示。
///
/// * `path` / `poster` 在知识库里写仓库内相对路径（如 `assets/dishes/xxx.png`），
///   出卡片时由 [`MediaItem::served`] 转成可直接 GET 的 `/api/media/...` 地址；
/// * 视频必须有 `poster`，客户端先显示封面，避免黑块；
/// * 旧条目没有 `media` 时为空数组，行为与 v0.8 完全一致。
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct MediaItem {
    /// `image` | `video`
    #[serde(rename = "type")]
    pub kind: String,
    /// 仓库内相对路径，或已经是 http(s)/绝对路径。
    pub path: String,
    /// 视频封面（图片路径）；图片可留空。
    #[serde(default)]
    pub poster: Option<String>,
    /// 一句话说明（商家自己写的宣传语）。
    #[serde(default)]
    pub caption: Option<String>,
    /// 展示角色：门头 / 环境 / 菜品 / 宣传片（缺省按「其他」排在最后）。
    #[serde(default)]
    pub role: Option<String>,
}

impl MediaItem {
    /// 角色排序：门头 → 环境 → 菜品 → 宣传片 → 其他；同角色图片在视频前。
    fn sort_rank(&self) -> (u8, u8) {
        let role_rank = match self.role.as_deref().unwrap_or("") {
            "门头" => 0,
            "环境" => 1,
            "菜品" => 2,
            "宣传片" => 3,
            _ => 4,
        };
        let kind_rank = if self.kind == "video" { 1 } else { 0 };
        (role_rank, kind_rank)
    }

    /// 仓库内相对路径 → 客户端可直接请求的静态地址。
    /// 已经写成 http(s) / `/...` 的地址原样保留，方便以后换 CDN。
    fn served(raw: &str) -> String {
        let p = raw.trim();
        if p.is_empty()
            || p.starts_with("http://")
            || p.starts_with("https://")
            || p.starts_with('/')
        {
            p.to_string()
        } else {
            format!("/api/media/{}", p.trim_start_matches("./"))
        }
    }

    /// 出卡用副本：path/poster 换成可请求地址。
    pub fn served_copy(&self) -> Self {
        let mut m = self.clone();
        m.path = Self::served(&self.path);
        m.poster = self.poster.as_deref().map(Self::served).filter(|s| !s.is_empty());
        m
    }

    /// 转为回答 JSON 里的扁平图片引用（kind 默认 image；path 需已是 served 地址）。
    pub fn to_image_ref(&self) -> ImageRef {
        ImageRef {
            url: self.path.clone(),
            caption: self.caption.clone().unwrap_or_default(),
            kind: if self.kind.is_empty() { "image".into() } else { self.kind.clone() },
        }
    }
}

/// 图片引用（v0.8.1）：回答 JSON 里的扁平图片数组元素，客户端拿到即可直出。
///
/// 铁律：
/// * `url` 只能是真实登记过的静态资源地址（`/api/dishes/<file>` 或
///   `/api/media/<repo 相对路径>`），**没有图就不给地址**——绝不编造 URL；
/// * 数量上限 [`MAX_IMAGES_PER_ANSWER`]（6 张），防止一条回复拖死客户端；
/// * 单张加载失败时客户端降级为占位框 + 文件名提示，不许整条消息空白。
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ImageRef {
    /// 客户端可直接 GET 的地址（本服务相对路径或 http(s)）。
    pub url: String,
    /// 一句话说明 / 菜名（展示在图旁）。
    #[serde(default)]
    pub caption: String,
    /// `image` | `video`（视频直出，客户端先显 poster 避免黑块）。
    #[serde(rename = "type", default)]
    pub kind: String,
}

/// 单条回答允许携带的图片/视频数量上限。
pub const MAX_IMAGES_PER_ANSWER: usize = 6;

impl ImageRef {
    /// 校验并构造：空白 URL 丢弃（不编造地址），超过上限截断，kind 补默认值。
    pub fn collect_all(served: impl IntoIterator<Item = ImageRef>) -> Vec<ImageRef> {
        served
            .into_iter()
            .filter(|m| !m.url.trim().is_empty())
            .take(MAX_IMAGES_PER_ANSWER)
            .map(|mut m| {
                if m.kind.is_empty() {
                    m.kind = "image".into();
                }
                m
            })
            .collect()
    }
}

/// 店铺（聚合根）：店名、值班小妖、类型与自有问答集。
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Shop {
pub id: String,
pub name: String,
pub monster: String,
#[serde(rename = "type")]
pub typ: String,
#[serde(default)]
pub phone: Option<String>,
pub qa: Vec<QaEntry>,
/// 一句话定位 / 推荐语（如“老城河边的小馆，灯一开就有情调”）。
#[serde(default)]
pub blurb: Option<String>,
/// 场景标签：有情调 / 适合约会 / 性价比高 / 本地特色 / 适合带娃 / 适合拍照 等。
#[serde(default)]
pub tags: Vec<String>,
/// 招牌菜列表（菜名 + 图片 + 一句话卖点）。
#[serde(default)]
pub signature: Vec<DishCard>,
/// 宣传素材（多图 / 视频）。旧档案不填时为空，不影响任何现有字段。
#[serde(default)]
pub media: Vec<MediaItem>,
/// 店铺位置（只写有据可查的，不编造）。
#[serde(default)]
pub address: Option<String>,
/// 营业时间（同上，以官方公告为准）。
#[serde(default)]
pub hours: Option<String>,
/// 推广位（商业化预留）：默认 false。为 true 时推荐回复必须带「推广」标注，
/// 只能提升已命中店铺的排序，绝不能把未命中变成命中。
#[serde(default)]
pub sponsored: bool,
}

impl Shop {
/// 按角色稳定排序后的宣传素材（原始 media 数组顺序不动）。
pub fn sorted_media(&self) -> Vec<MediaItem> {
let mut media: Vec<MediaItem> = self
.media
.iter()
.filter(|m| !m.path.trim().is_empty())
.cloned()
.collect();
media.sort_by_key(|m| m.sort_rank());
media
}
}

/// 招牌菜卡（值对象）：菜名、图片资源路径、一句话卖点。
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DishCard {
/// 菜名。
pub name: String,
/// 图片资源名（约定：assets/dishes/ 目录下同名 PNG，HTTP 形如 /dishes/<name>.png）。
#[serde(default)]
pub image: String,
/// 一句话卖点。
#[serde(default)]
pub note: String,
}

/// 推荐结果卡（值对象）：结构化店铺卡，随 ChatResponse 返回给客户端渲染。
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RecommendCard {
pub shop_id: String,
pub name: String,
/// 命中的原因（基于真实标签，不编造）。
pub reason: String,
/// 一句话定位/推荐语。
#[serde(default)]
pub blurb: Option<String>,
/// 标签（原样透出）。
#[serde(default)]
pub tags: Vec<String>,
/// 招牌菜（含图片资源名）。
#[serde(default)]
pub signature: Vec<DishCard>,
/// 多图 / 视频宣传素材，path/poster 已是可直接请求的地址。
#[serde(default)]
pub media: Vec<MediaItem>,
#[serde(default)]
pub address: Option<String>,
#[serde(default)]
pub hours: Option<String>,
/// 推广标注：为 true 时客户端必须显示「推广」角标。
#[serde(default)]
pub sponsored: bool,
}

/// 店铺公开摘要（值对象）：跨上下文可见的最小字段，不含别家问答内容。
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ShopSummary {
pub id: String,
pub name: String,
pub monster: String,
#[serde(rename = "type")]
pub typ: String,
}

impl From<&Shop> for ShopSummary {
fn from(s: &Shop) -> Self {
Self {
id: s.id.clone(),
name: s.name.clone(),
monster: s.monster.clone(),
typ: s.typ.clone(),
}
}
}

/// 会话消息（实体，归会话聚合）。
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Role {
User,
Bot,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ChatMessage {
pub role: Role,
pub text: String,
/// "AI增强" / "本地知识库" / "打卡线" / "故事" / "离线模式"
#[serde(default)]
pub tag: Option<String>,
}

/// 咨询记录（实体）：一次被回答的咨询，用于统计与周报。
///
/// 阶段 2 扩展字段全部可选，旧 JSON（旧 `chatlog:<day>` 键、旧客户端）可直接反序列化；
/// 新记录由仓储补齐 `id` / `at_ms` / `day` / `topic`，旧记录在迁移时补算。
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ConsultationRecord {
pub ts: String,
/// "visitor" | "shop"
pub context: String,
#[serde(default)]
pub shop_id: Option<String>,
pub monster: String,
pub user: String,
pub answer: String,
/// 回答来源：`kb` | `ai` | `fallback` | `quota` | `local`（见 [`ChatResponse::source`]）
pub source: String,
/// 记录唯一 id（新键空间主键的一部分；旧记录迁移时为 `legacy-*`）
#[serde(default)]
pub id: Option<String>,
/// 所属会话（三只小妖会话键空间的 session_id）
#[serde(default)]
pub session_id: Option<String>,
/// 设备标识（游客端自动发现后上报）
#[serde(default)]
pub device_id: Option<String>,
/// `visitor` | `shop`；旧记录缺省时按 context 推断
#[serde(default)]
pub channel: Option<String>,
/// 发生时刻（Unix 毫秒）；时间窗查询与周报聚合的依据
#[serde(default)]
pub at_ms: Option<i64>,
/// 提问主题 id（见 `topics()`）
#[serde(default)]
pub topic: Option<String>,
/// 归属日（本地时区 `%Y-%m-%d`）
#[serde(default)]
pub day: Option<String>,
}

// ================= 值对象 =================

/// AI 接入配置（值对象，OpenAI 兼容协议）。
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AiSettings {
pub base_url: String,
pub api_key: String,
pub model: String,
pub ai_enabled: bool,
/// 知识库命中置信度阈值（0–100，默认 [`DEFAULT_CONFIDENCE_THRESHOLD`]）。
///
/// 最高分 ≥ 阈值才用知识库作答；调高更保守（宁可交给 AI / 兜底），
/// 调低更容易命中知识库。旧配置文件没有这个字段时按默认值补齐。
pub answer_confidence_threshold: i64,
}

impl Default for AiSettings {
fn default() -> Self {
Self {
base_url: "https://api.openai.com/v1".to_string(),
api_key: String::new(),
model: "gpt-4o-mini".to_string(),
ai_enabled: false,
answer_confidence_threshold: DEFAULT_CONFIDENCE_THRESHOLD,
}
}
}

/// 某只小妖的咨询计数（值对象）。
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct MonsterCount {
pub monster: String,
pub count: u64,
}

/// 今日统计（值对象）。
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct DailyStats {
pub total: u64,
pub by_monster: Vec<MonsterCount>,
}

// ================= 仓储 trait（只定义接口，实现在基础设施层） =================

/// 知识库仓储：游客知识条目与故事卡。
pub trait KnowledgeRepository: Send + Sync {
fn visitor_entries(&self) -> Vec<QaEntry>;
fn stories(&self) -> Vec<Story>;
}

/// 店铺仓储（聚合根 Shop 的存取）。
pub trait ShopRepository: Send + Sync {
fn list_shops(&self) -> Vec<Shop>;
fn get_shop(&self, id: &str) -> Option<Shop>;
/// 新增或按 id 覆盖保存。
fn save_shop(&self, shop: Shop);
}

/// 咨询仓储：记录咨询、读今日统计与记录。
pub trait ConsultationRepository: Send + Sync {
fn record(&self, rec: ConsultationRecord);
fn today_stats(&self, shop_id: Option<&str>) -> DailyStats;
fn today_shop_total(&self, shop_id: &str) -> u64;
fn today_logs(&self) -> Vec<ConsultationRecord>;
/// 阶段 2：按店铺 / 时间窗 / 主题 / 会话 / 设备检索（新键空间，旧键兼容）
fn query(&self, q: &ConsultationQuery) -> Vec<ConsultationRecord>;
/// 阶段 2：周报聚合（按店铺、时间窗、提问主题）。
/// 默认实现走 `query` + 领域聚合规则，仓储可覆盖为数据库侧聚合。
fn weekly_aggregate(&self, q: &AggregateQuery) -> WeeklyAggregate {
let cq = ConsultationQuery {
shop_id: q.shop_id.clone(),
monster: q.monster.clone(),
from_ms: q.from_ms,
to_ms: q.to_ms,
limit: Some(5000),
..Default::default()
};
aggregate_records(&self.query(&cq), q)
}
}

/// 平台配置仓储：AI 配置、应用 token、对外地址备忘。
pub trait ConfigRepository: Send + Sync {
fn ai_settings(&self) -> AiSettings;
fn save_ai_settings(&self, settings: &AiSettings);
fn app_token(&self) -> String;
fn save_app_token(&self, token: &str);
/// P0（v0.6.1）：当前生效 token 的来源（展示用，如「内置演示值 / 环境变量 / 管理员配置」）。
fn token_source(&self) -> String {
"内置演示值（出厂）".to_string()
}
fn advertise_addr(&self) -> String;
fn save_advertise_addr(&self, addr: &str);
}

// ================= 领域服务 =================

/// 本地知识命中的**置信度阈值**（0–100），对外可配、有默认值。
///
/// 匹配分（见 [`MatchingService::score`]）是这个阈值的同一量纲：
/// * ≥ 阈值的最高分 → 认为「本地知识答得上」，走知识库（`source=kb`，AI 只能润色）；
/// * < 阈值 → 认为「答不上」，**不许拿不相干条目凑答案**，进入 AI 兜底 /
///   [`AnswerPolicy::FALLBACK_TEXT`] 这两级。
///
/// 默认 30：关键词命中（2 字词即 48 分）稳稳过线；仅靠标准问法片段重合的
/// 弱命中最高 35 分，只有重合度很高时才够格。实测「你们店几点关门」「今天天气
/// 怎么样」这类无关问题得 0 分，不会作答。调高（如 60）更保守：只认很具体的
/// 命中，更多问题会落到 AI / 兜底；调低（如 10）更宽：沾一点片段就当命中，
/// 误答风险随之升高。配置项 `answer_confidence_threshold`（0–100）。
pub const DEFAULT_CONFIDENCE_THRESHOLD: i64 = 30;

/// 夹到合法区间（0–100）。配置写坏（负数 / 超大）也不会让阈值失效或全放行。
pub fn clamp_confidence_threshold(v: i64) -> i64 {
    v.clamp(0, 100)
}

/// 一次本地问答的决策结果：由纯领域逻辑算好，应用层只按它执行。
///
/// 关键约定（问题 2 的底线）：
/// * [`LocalAnswer::Answered`] 只在**最高分过阈值**时出现，携带的事实答案一定来
///   自命中的那条知识，不做拼接、不补其他条目；
/// * [`LocalAnswer::NoMatch`] 表示本地答不上，应用层要么问 AI（AI 增强开着且可用），
///   要么回 [`AnswerPolicy::FALLBACK_TEXT`]，**绝不**把不相干知识发出去。
pub enum LocalAnswer {
    Answered {
        text: String,
        /// 命中的前几条知识（供应用层组 AI 上下文；第一条就是答案来源）
        top: Vec<QaEntry>,
        /// 第一条的匹配分（追踪 / 报表用，便于解释「为什么算命中」）。
        score: i64,
    },
    NoMatch {
        /// 本地匹配到的最高分（没到阈值）。0 表示完全没沾边。
        best_score: i64,
        /// 匹配表现较弱的条目只用于「猜你想问」建议，不参与回答。
        suggestions: Vec<String>,
    },
}

/// 兜底话术与来源标记的唯一来源。
pub struct AnswerPolicy;

impl AnswerPolicy {
    /// 本地 / AI 都没答上来时的固定答复。不编造、不拼知识，超出见识就明说。
    pub const FALLBACK_TEXT: &'static str =
        "这个故事，超出本小妖的见识了。本小妖不编——你换个问法，或者去问问人工客服吧。";

    /// 本地知识高置信度命中（AI 只允许润色，事实来自知识库）。
    pub const SOURCE_KB: &'static str = "kb";
    /// 未命中知识、由 AI 增强作答。
    pub const SOURCE_AI: &'static str = "ai";
    /// 未命中知识且 AI 关着 / 失败，回的固定兜底。
    pub const SOURCE_FALLBACK: &'static str = "fallback";
}

/// 关键词匹配领域服务：决定一条问题该由哪条知识回答。
pub struct MatchingService;

impl MatchingService {
/// 短词问法的固定分：34，能过默认阈值 30，但比「关键词整词命中」的 40 低一档
/// ——短词信息量少，长词命中永远排在它前面。
pub const SHORT_WORD_SCORE: i64 = 34;

/// 算作「短词问法」的最大字数（2–4 字）。
const SHORT_QUERY_MAX_LEN: usize = 4;

/// 2–4 字但**没有实义**的问法片段：命中关键词也不给分，否则「什么」「几点」
/// 这类词会命中所有含它的关键词，等于把阈值放水。
const SHORT_QUERY_STOP: [&str; 20] = [
"什么", "怎么", "哪里", "哪家", "多少", "几点", "可以", "有没", "没有", "在哪",
"是谁", "一个", "这个", "那个", "怎么走", "多少钱", "好不好", "有没有", "为什么", "怎么样",
];

/// 输入是不是一个真正有信息量的短词（2–4 字、且不在虚词表里）。
fn is_short_query(input: &str) -> bool {
let n = input.chars().count();
(2..=Self::SHORT_QUERY_MAX_LEN).contains(&n) && !Self::SHORT_QUERY_STOP.contains(&input)
}

/// 一条知识对一句提问的匹配分，**归一化到 0–100**。
///
/// 打分规则（可解释、可调试）：
/// * 命中关键词（必须是输入里连续出现的整词）：按「命中最长的那个词」给分，
///   字数为 L 时得 `40 + 8*(L-2)`，即 2 字 40、3 字 48、5 字 64、9 字及以上
///   封顶 100——「江郎山门票」这类长词一出现就是强命中；
/// * 短词问法：输入本身是 **2–4 字、且不是虚词**（「什么」「怎么」「几点」……
///   不算），而它正好是某条知识关键词的一部分时，给 `SHORT_WORD_SCORE`（34 分，
///   略高于默认阈值 30）。这是为了让「门票」「停车」「厕所在哪」这类**短词**能
///   命中对应条目——只认「是关键词的一部分」，不认「关键词是输入的一部分」，
///   因此「你们店几点关门」不会因为含「几点」就命中「几点能入住」；
/// * 以上都不中，才看标准问法与输入的二字片段重合：**至少 3 段、且重合
///   长度占标准问法 20% 以上**才给分，最高 35 分（比默认阈值 30 略高），
///   短词 / 通用问法片段（「什么」「怎么」「哪家」……）一律不算。
///
/// 这样无关问题（「你们店几点关门」「今天天气怎么样」）拿不到分，
/// 而「胡柚怎么保存」「江郎山多少钱」「门票」「停车」这类真问题能过阈值。
pub fn score(entry: &QaEntry, input: &str) -> i64 {
let input = input.trim();
if input.is_empty() {
return 0;
}
// 1) 关键词：取命中的最长词，越长越可信。
let best_kw_len = entry
.k
.iter()
.filter(|kw| !kw.is_empty() && input.contains(kw.as_str()))
.map(|kw| kw.chars().count())
.max()
.unwrap_or(0);
if best_kw_len > 0 {
// 2 字 40 / 3 字 48 / 5 字 64 …… 9 字及以上 100。
return (40 + 8 * (best_kw_len as i64 - 2)).clamp(40, 100);
}
// 2) 短词问法：2–4 字的实词，是某条关键词的一部分就算命中（34 分）。
if Self::is_short_query(&input) && entry.k.iter().any(|kw| kw.contains(&input)) {
return Self::SHORT_WORD_SCORE;
}
// 3) 弱信号：标准问法的二字片段重叠。必须先过「至少 3 段」的硬门槛，
//    再按占比给分，避免两三个泛用片段就凑成一条「命中」。
const GENERIC: [&str; 14] = [
"有什", "什么", "怎么", "哪里", "哪家", "多少", "好玩", "玩的", "可以", "有没",
"没有", "是什", "妖是", "头？",
];
let qchars: Vec<char> = entry.q.chars().collect();
if qchars.len() < 2 {
return 0;
}
let mut overlap = 0usize;
for w in qchars.windows(2) {
let bigram: String = w.iter().collect();
if GENERIC.contains(&bigram.as_str()) {
continue;
}
if input.contains(&bigram) {
overlap += 1;
}
}
let total = qchars.len() - 1;
if overlap < 3 {
return 0;
}
// 覆盖率（百分比）→ 分：20% 给 35，每多 10% 加 5，封顶 90。
let pct = overlap * 100 / total.max(1);
if pct < 20 {
return 0;
}
let mut s = 35 + ((pct - 20) / 10) as i64 * 5;
s = s.clamp(35, 90);
s
}

/// P2（v0.6.1）：条目对输入的「特异性」——(命中关键词个数, 最长命中词字数)。
/// 用于同分平局排序：命中词更多、关键词更长（更具体）的条目优先，
/// 让新加的专门词条压过旧的泛化词条。
pub fn specificity(entry: &QaEntry, input: &str) -> (usize, usize) {
let mut hits = 0usize;
let mut longest = 0usize;
for kw in &entry.k {
if !kw.is_empty() && input.contains(kw.as_str()) {
hits += 1;
longest = longest.max(kw.chars().count());
}
}
(hits, longest)
}

/// P2（v0.6.1）：统一排序比较器——分数降序 → 特异性（命中词数、最长命中词）
/// 降序 → 索引降序（同分同特异性时**新词条胜出**，后加的覆盖先加的）。
fn cmp_ranked(
a: &(i64, usize, &QaEntry),
b: &(i64, usize, &QaEntry),
input: &str,
) -> std::cmp::Ordering {
b.0.cmp(&a.0)
.then_with(|| {
let (ha, la) = Self::specificity(a.2, input);
let (hb, lb) = Self::specificity(b.2, input);
hb.cmp(&ha).then(lb.cmp(&la))
})
.then(b.1.cmp(&a.1))
}

pub fn top_matches<'a>(entries: &'a [QaEntry], input: &str, n: usize) -> Vec<&'a QaEntry> {
let mut scored: Vec<(i64, usize, &QaEntry)> = entries
.iter()
.enumerate()
.map(|(i, e)| (Self::score(e, input), i, e))
.filter(|(s, _, _)| *s > 0)
.collect();
scored.sort_by(|a, b| Self::cmp_ranked(a, b, input));
scored.into_iter().take(n).map(|(_, _, e)| e).collect()
}

pub fn suggest_questions(entries: &[QaEntry], input: &str, rotate: usize) -> Vec<String> {
let mut picked: Vec<String> = Vec::new();
let mut scored: Vec<(i64, usize)> = entries
.iter()
.enumerate()
.map(|(i, e)| (Self::score(e, input), i))
.filter(|(s, _)| *s > 0)
.collect();
scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
for (_, i) in scored.iter().take(3) {
picked.push(entries[*i].q.clone());
}
if entries.is_empty() {
return picked;
}
let mut idx = rotate % entries.len();
while picked.len() < 3 {
let q = entries[idx % entries.len()].q.clone();
if!picked.contains(&q) {
picked.push(q);
}
idx += 1;
if idx > rotate + entries.len() + 3 {
break;
}
}
picked
}
}

/// 人设表达领域服务：事实答案如何被小妖说出来（语气与事实分离）。
pub struct PersonaService;

impl PersonaService {
/// 轮换加前缀/后缀，不是每次都加
pub fn wrap(monster: &Monster, answer: &str, counter: usize) -> String {
match counter % 3 {
0 => {
let p = monster.prefixes[(counter / 3) % monster.prefixes.len()];
format!("{p}{answer}")
}
1 => {
let s = monster.suffixes[(counter / 3) % monster.suffixes.len()];
format!("{answer}{s}")
}
_ => answer.to_string(),
}
}

pub fn greeting(monster_id: &str, shop: Option<&Shop>) -> String {
if let Some(s) = shop {
return match monster_id {
"baibu" => format!(
"欢迎来到{}，我是白布小妖店员。店里的事尽管问我——包在布上。",
s.name
),
"yaguai" => format!(
"呱，欢迎来到{}，我是鸭小妖。有什么想问的，尽管开口，呱。",
s.name
),
_ => format!("欢迎来到{}，我是独角小妖。本小妖在此值班，尽管问。", s.name),
};
}
match monster_id {
"baibu" => "您好，我是白布小妖。衢州游玩的事、买特产的事，都可以问我——包在布上，慢慢聊。".to_string(),
"yaguai" => "呱！鸭小妖报到。吃喝玩乐、夜里去哪，尽管问我，呱。".to_string(),
_ => "钟楼的钟敲过了——独角小妖在此值班。衢州的景点、传说、路线，尽管问本小妖。".to_string(),
}
}
}

/// 问答领域服务：纯本地的“匹配 + 人设表达”，不涉及 AI 与存储。
pub struct QuestionAnsweringService;

impl QuestionAnsweringService {
/// 本地作答。`threshold` 是置信度阈值（见 [`DEFAULT_CONFIDENCE_THRESHOLD`]）。
///
/// 只有**最高分 ≥ 阈值**才回答，且答案只取那一条命中知识的事实原文，
/// 不拼接、不补充其他条目；低于阈值一律 [`LocalAnswer::NoMatch`]。
pub fn answer_local(
entries: &[QaEntry],
monster_id: &str,
message: &str,
wrap_counter: usize,
threshold: i64,
) -> LocalAnswer {
let monster = monster_by_id(monster_id);
let threshold = clamp_confidence_threshold(threshold);
let mut scored: Vec<(i64, usize, &QaEntry)> = entries
.iter()
.enumerate()
.map(|(i, e)| (MatchingService::score(e, message), i, e))
.filter(|(s, _, _)| *s > 0)
.collect();
// P2（v0.6.1）：特异性优先、平局新词条胜出（与 top_matches 一致）。
scored.sort_by(|a, b| MatchingService::cmp_ranked(a, b, message));
let best_score = scored.first().map(|(s, _, _)| *s).unwrap_or(0);
let hit = scored.iter().any(|(s, _, _)| *s >= threshold);
if!hit {
return LocalAnswer::NoMatch {
best_score,
suggestions: MatchingService::suggest_questions(entries, message, wrap_counter),
};
}
let top: Vec<QaEntry> = scored
.iter()
.take(3)
.map(|(_, _, e)| (*e).clone())
.collect();
// 事实答案固定取最高分那条；人设只负责语气，不改事实。
let text = PersonaService::wrap(&monster, &top[0].a, wrap_counter);
LocalAnswer::Answered {
text,
top,
score: best_score,
}
}
}

/// 推荐领域服务：按场景标签召回店铺，输出结构化店铺卡。
///
/// 铁律（与知识库一致，绝不编造）：
/// 1. 只推荐标签/关键词**真实命中**的店铺，未命中一律返回空（交给原有兜底链路）；
/// 2. `sponsored` 只能在**已命中**的店铺之间做排序加权，绝不能把未命中变成命中；
/// 3. 只要推荐结果里有 `sponsored` 店铺，文本必须带「推广」标注，不得伪装成普通推荐。
pub struct RecommendationService;

/// 标签 → 触发关键词（用户口语 → 档案标签）。同义词都指向真实标签，不自造。
const TAG_TRIGGERS: &[(&str, &[&str])] = &[
    ("有情调", &["有情调", "情调", "氛围", "有氛围", "浪漫", "小资"]),
    ("适合约会", &["约会", "情侣", "对象", "二人世界"]),
    ("性价比高", &["性价比", "实惠", "便宜", "划算", "省钱", "平价"]),
    ("本地特色", &["本地", "特色", "地道", "衢州味", "老字号"]),
    ("适合带娃", &["带娃", "亲子", "孩子", "小孩", "一家人", "全家"]),
    ("适合拍照", &["拍照", "出片", "打卡", "照片", "好看", "颜值"]),
];

/// 单家店的召回结果：分数、命中的标签（作为推荐理由，真实可查）。
#[derive(Clone, Debug)]
pub struct ShopRecall {
    pub score: i64,
    pub matched_tags: Vec<String>,
    pub shop: Shop,
}

impl RecommendationService {
    /// 是否是「推荐类」问题（如“哪家有情调”“性价比高的店”），而非事实问答。
    pub fn is_recommend_intent(message: &str) -> bool {
        let m: &str = message;
        const INTENT_WORDS: &[&str] = &[
            "推荐", "哪家", "哪一家", "值得吃", "值得去", "有什么店", "有什么馆",
            "有情调", "情调", "约会", "性价比", "实惠", "带娃", "亲子",
            "拍照", "出片", "地道", "本地特色", "特色菜", "招牌菜",
        ];
        INTENT_WORDS.iter().any(|w| m.contains(w))
    }

    /// 标签/招牌菜召回：真实命中才计分，返回按（分数、sponsored 加权）排序的 ≤3 家。
    /// sponsored 加分只作用于已命中店铺，不改变命中与否。
    pub fn recall(shops: &[Shop], message: &str) -> Vec<ShopRecall> {
        let mut hits: Vec<ShopRecall> = shops
            .iter()
            .filter_map(|s| {
                let mut score = 0i64;
                let mut matched: Vec<String> = Vec::new();
                // 1) 标签直配：问题里出现标签本身。
                for tag in &s.tags {
                    if !tag.is_empty() && message.contains(tag.as_str()) && !matched.contains(tag) {
                        matched.push(tag.clone());
                        score += 10;
                    }
                }
                // 2) 触发词映射：口语词命中标签。
                for (tag, words) in TAG_TRIGGERS {
                    if words.iter().any(|w| message.contains(w)) && s.tags.iter().any(|t| t == tag) {
                        if !matched.contains(&tag.to_string()) {
                            matched.push(tag.to_string());
                        }
                        score += 8;
                    }
                }
                // 3) 提到招牌菜名（如“哪里能吃三头一掌”）。
                if s.signature.iter().any(|d| !d.name.is_empty() && message.contains(d.name.as_str())) {
                    score += 6;
                    if matched.is_empty() {
                        matched.push("招牌菜".into());
                    }
                }
                // 4) 提到店名本身（问某家店 → 直接指过去）。
                if !s.name.is_empty() && message.contains(s.name.as_str()) {
                    score += 12;
                    if matched.is_empty() {
                        matched.push("店铺直寻".into());
                    }
                }
                if score <= 0 || matched.is_empty() {
                    return None; // 未命中：绝不硬凑。
                }
                Some(ShopRecall { score, matched_tags: matched, shop: s.clone() })
            })
            .collect();
        if hits.is_empty() {
            return hits;
        }
        // sponsored 排序加权：仅在同分/近分段提升顺位，且加成幅度小于一档命中分。
        hits.sort_by(|a, b| {
            let wa = a.score + if a.shop.sponsored { 3 } else { 0 };
            let wb = b.score + if b.shop.sponsored { 3 } else { 0 };
            wb.cmp(&wa).then_with(|| b.shop.sponsored.cmp(&a.shop.sponsored))
        });
        hits.truncate(3);
        hits
    }

    /// 组装推荐回复：文本 + 店铺卡 + 扁平图片数组。无命中返回 `None`
    /// （交回原有问答链路兜底）。
    pub fn answer(
        shops: &[Shop],
        monster_id: &str,
        message: &str,
    ) -> Option<(String, Vec<RecommendCard>, Vec<ImageRef>)> {
        let hits = Self::recall(shops, message);
        if hits.is_empty() {
            return None;
        }
        let cards: Vec<RecommendCard> = hits
            .iter()
            .map(|h| RecommendCard {
                shop_id: h.shop.id.clone(),
                name: h.shop.name.clone(),
                reason: format!("标签匹配：{}", h.matched_tags.join("、")),
                blurb: h.shop.blurb.clone(),
                tags: h.shop.tags.clone(),
                signature: h.shop.signature.clone(),
                media: h.shop.sorted_media().iter().map(MediaItem::served_copy).collect(),
                address: h.shop.address.clone(),
                hours: h.shop.hours.clone(),
                sponsored: h.shop.sponsored,
            })
            .collect();
        // 扁平图片数组：招牌菜（/api/dishes/<file>）+ 各卡已 served 的媒体，
        // 与文案同序；只收真实登记文件，空白地址丢弃，≤6 截断。
        let mut flat: Vec<ImageRef> = Vec::new();
        for h in &hits {
            for d in &h.shop.signature {
                if !d.image.trim().is_empty() {
                    flat.push(ImageRef {
                        url: format!("/api/dishes/{}", d.image.trim()),
                        caption: if d.note.is_empty() { d.name.clone() } else { d.name.clone() },
                        kind: "image".into(),
                    });
                }
            }
            for m in h.shop.sorted_media() {
                let served = m.served_copy();
                if served.kind == "video" {
                    // 视频直出：URL 指向 /api/media/...，poster 由卡片层带出。
                    flat.push(served.to_image_ref());
                } else if served.kind == "image" {
                    flat.push(served.to_image_ref());
                }
            }
        }
        let images = ImageRef::collect_all(flat);
        // 文本：店名 + 命中理由 + 招牌菜；推广店必须带「推广」字样。
        let mut lines: Vec<String> = Vec::new();
        for h in &hits {
            let dishes = h
                .shop
                .signature
                .iter()
                .map(|d| d.name.as_str())
                .collect::<Vec<_>>()
                .join("、");
            let mut line = format!(
                "{}（{}{}）：{}{}",
                h.shop.name,
                h.matched_tags.join("、"),
                if h.shop.hours.as_deref().map(|x| !x.is_empty()).unwrap_or(false) {
                    format!("；营业 {}", h.shop.hours.as_deref().unwrap_or(""))
                } else {
                    String::new()
                },
                h.shop.blurb.as_deref().unwrap_or(""),
                if dishes.is_empty() { String::new() } else { format!("招牌：{dishes}。") },
            );
            if h.shop.sponsored {
                line = format!("[推广] {line}");
            }
            lines.push(line);
        }
        let intro = match monster_id {
            "baibu" => "本小妖替你盘了盘，这几家合你的要求：".to_string(),
            "yaguai" => "咳咳，本小妖眼光很毒的，这几家你看看：".to_string(),
            _ => "独角小妖值班，替你挑了这几家：".to_string(),
        };
        let has_sponsored = hits.iter().any(|h| h.shop.sponsored);
        let tail = if has_sponsored {
            "（带[推广]的为本期推广店铺，供你参考。）"
        } else {
            ""
        };
        Some((format!("{intro}{}\n{}", lines.join("；"), tail), cards, images))
    }
}

#[cfg(test)]
mod answer_policy_tests {
    use super::*;

    fn kb() -> Vec<QaEntry> {
        vec![
            QaEntry {
                k: vec!["胡柚".into(), "柚子".into()],
                q: "胡柚什么时候买最好？".into(),
                a: "常山胡柚秋冬上市，后熟之后更好吃。".into(),
            },
            QaEntry {
                k: vec!["江郎山门票".into(), "江郎山多少钱".into()],
                q: "江郎山门票多少钱？".into(),
                a: "门票以景区当天公告为准。".into(),
            },
            QaEntry {
                k: vec!["免费".into(), "免费游".into(), "免门票".into()],
                q: "衢州景区有免门票活动吗？".into(),
                a: "有过“全球免费游衢州”活动。".into(),
            },
        ]
    }

    #[test]
    fn unrelated_questions_never_answer_from_kb() {
        let entries = kb();
        for q in [
            "你们店几点关门",
            "今天天气怎么样",
            "有热水吗",
            "帮我订一张去北京的机票",
            "我手机没电了",
        ] {
            let got = QuestionAnsweringService::answer_local(
                &entries,
                "dujiao",
                q,
                0,
                DEFAULT_CONFIDENCE_THRESHOLD,
            );
            assert!(
                matches!(got, LocalAnswer::NoMatch { .. }),
                "无关问题「{q}」不该命中知识库"
            );
        }
    }

    #[test]
    fn real_questions_hit_with_confidence() {
        let entries = kb();
        for q in ["胡柚怎么保存", "江郎山门票多少钱", "现在还有免费游吗"] {
            let got = QuestionAnsweringService::answer_local(
                &entries,
                "dujiao",
                q,
                0,
                DEFAULT_CONFIDENCE_THRESHOLD,
            );
            match got {
                LocalAnswer::Answered { score, top, .. } => {
                    assert!(
                        score >= DEFAULT_CONFIDENCE_THRESHOLD,
                        "「{q}」分数 {score} 没过阈值"
                    );
                    assert!(!top.is_empty());
                }
                LocalAnswer::NoMatch { best_score, .. } => {
                    panic!("「{q}」应该命中，最高分只有 {best_score}")
                }
            }
        }
    }

    #[test]
    fn short_words_hit_but_vague_short_words_do_not() {
        let entries = kb();
        let answers = |q: &str| {
            matches!(
                QuestionAnsweringService::answer_local(
                    &entries,
                    "dujiao",
                    q,
                    0,
                    DEFAULT_CONFIDENCE_THRESHOLD
                ),
                LocalAnswer::Answered { .. }
            )
        };
        // 短词是关键词的一部分（「门票」⊂「江郎山门票」「免门票」）→ 命中。
        assert!(answers("门票"), "短词「门票」应命中门票相关条目");
        // 本来就是整词关键词 → 仍然稳稳命中（优先级比短词规则高）。
        assert!(answers("免费"), "关键词整词「免费」应命中");
        // 2–4 字但没有实义的虚词 → 不算短词命中，落到其它规则也不该答。
        assert!(!answers("多少钱"), "虚词「多少钱」不该靠短词规则命中");
        assert!(!answers("什么"), "虚词「什么」不该命中");
        // 1 个字不算短词问法（信息量太少），也不该靠其它规则命中。
        assert!(!answers("票"), "单字「票」不该命中");
        // 5 个字以上、又只含「门票」这一段 → 不走短词规则（大段重合的
        // 弱信号路径另算，「门票多少钱呢」本来就该命中）。
        assert!(!answers("门票到底呢"), "超过 4 字的不算短词问法");
    }

    #[test]
    fn raising_threshold_turns_hits_into_misses() {
        let entries = kb();
        // 强命中：「江郎山门票」这条长关键词（5 字 = 64 分）。
        let strong = |t: i64| {
            matches!(
                QuestionAnsweringService::answer_local(
                    &entries,
                    "dujiao",
                    "江郎山门票多少钱",
                    0,
                    t
                ),
                LocalAnswer::Answered { .. }
            )
        };
        // 弱命中：「胡柚」2 字关键词 = 40 分；「免费游」3 字关键词 = 48 分。
        let weak_huyou = |t: i64| {
            matches!(
                QuestionAnsweringService::answer_local(&entries, "dujiao", "胡柚怎么保存", 0, t),
                LocalAnswer::Answered { .. }
            )
        };
        let weak_free = |t: i64| {
            matches!(
                QuestionAnsweringService::answer_local(&entries, "dujiao", "现在还有免费游吗", 0, t),
                LocalAnswer::Answered { .. }
            )
        };
        assert!(
            strong(0) && strong(DEFAULT_CONFIDENCE_THRESHOLD),
            "强命中默认应作答"
        );
        assert!(
            weak_huyou(DEFAULT_CONFIDENCE_THRESHOLD) && weak_free(DEFAULT_CONFIDENCE_THRESHOLD),
            "弱命中默认应作答"
        );
        // 阈值 45：64 分仍在，48 分（免费游）也还在，40 分（胡柚）不再作答。
        assert!(strong(45), "64 分的命中仍应作答");
        assert!(weak_free(45), "48 分的命中在阈值 45 下仍应作答");
        assert!(!weak_huyou(45), "阈值 45 后 40 分的命中应判为答不上");
        // 阈值 50：48 分也出局 —— 这就是「调高更保守」。
        assert!(!weak_free(50), "阈值 50 后 48 分的命中应判为答不上");
        // 超出合法区间的配置被夹到 100：与显式 100 行为一致。
        assert_eq!(weak_huyou(999), weak_huyou(100), "阈值越界应被夹到 100");
    }

    #[test]
    fn answer_text_comes_only_from_the_top_hit() {
        let entries = kb();
        match QuestionAnsweringService::answer_local(&entries, "dujiao", "江郎山门票多少钱", 0, 30) {
            LocalAnswer::Answered { top, .. } => {
                assert_eq!(top[0].q, "江郎山门票多少钱？");
                // 不拼接：最高分条目的答案就是事实来源。
                assert!(top[0].a.contains("门票"));
            }
            _ => panic!("应命中江郎山门票"),
        }
    }

    #[test]
    fn old_ai_settings_without_threshold_gets_default() {
        // v0.3.0 之前落盘的配置没有 answer_confidence_threshold 字段，
        // 反序列化必须补默认值而不是报错 / 变成 0（否则等于关掉阈值，什么都答）。
        let old = r#"{"base_url":"https://api.openai.com/v1","api_key":"sk-x","model":"m","ai_enabled":false}"#;
        let settings: AiSettings = serde_json::from_str(old).expect("旧配置应能反序列化");
        assert_eq!(settings.answer_confidence_threshold, DEFAULT_CONFIDENCE_THRESHOLD);
        assert!(!settings.ai_enabled);
        // 有没有阈值字段都不影响其它字段。
        let full = r#"{"base_url":"u","api_key":"k","model":"m","ai_enabled":true,"answer_confidence_threshold":60}"#;
        let s2: AiSettings = serde_json::from_str(full).unwrap();
        assert_eq!(s2.answer_confidence_threshold, 60);
    }

    // ===== P2（v0.6.1）：新增词条应压过旧的泛化词条 =====

    #[test]
    fn newer_specific_entry_beats_older_generic_entry() {
        // 旧泛化词条（先建，关键词「胡柚」）+ 新专门词条（后建，
        // 关键词「胡柚保存」更长）。问「胡柚怎么保存」时同分（都靠
        // 各自最长命中词拿分），特异性规则应让新专门词条胜出。
        let entries = vec![
            QaEntry {
                k: vec!["胡柚".into()],
                q: "胡柚是什么？".into(),
                a: "常山特产柚子。".into(),
            },
            QaEntry {
                k: vec!["胡柚保存".into()],
                q: "胡柚怎么保存？".into(),
                a: "阴凉通风处存放，避免暴晒。".into(),
            },
        ];
        let got = QuestionAnsweringService::answer_local(
            &entries,
            "dujiao",
            "胡柚怎么保存",
            0,
            DEFAULT_CONFIDENCE_THRESHOLD,
        );
        match got {
            LocalAnswer::Answered { text, .. } => {
                assert!(
                    text.contains("阴凉通风"),
                    "应命中新加的专门词条（胡柚保存），实际回答：{text}"
                );
            }
            _ => panic!("应命中知识库"),
        }
    }

    #[test]
    fn tie_on_score_and_specificity_goes_to_newer_entry() {
        // 两条词条的关键词对同一输入完全同构（同分、同特异性），
        // 索引大的（后加的）应胜出——管理员后加的覆盖先加的。
        let entries = vec![
            QaEntry {
                k: vec!["停车".into()],
                q: "停车方便吗？".into(),
                a: "旧答案：路边可停。".into(),
            },
            QaEntry {
                k: vec!["停车".into()],
                q: "停车方便吗（更新版）？".into(),
                a: "新答案：有专用停车场。".into(),
            },
        ];
        let got = QuestionAnsweringService::answer_local(
            &entries,
            "dujiao",
            "停车",
            0,
            DEFAULT_CONFIDENCE_THRESHOLD,
        );
        match got {
            LocalAnswer::Answered { text, .. } => {
                assert!(
                    text.contains("专用停车场"),
                    "同分同特异性时应取新词条，实际回答：{text}"
                );
            }
            _ => panic!("应命中知识库"),
        }
    }

    #[test]
    fn top_matches_orders_by_specificity_then_recency() {
        // top_matches 与 answer_local 必须口径一致。
        let entries = vec![
            QaEntry {
                k: vec!["门票".into()],
                q: "门票问题（泛）".into(),
                a: "泛化答案".into(),
            },
            QaEntry {
                k: vec!["江郎山门票".into()],
                q: "江郎山门票（专门）".into(),
                a: "专门答案".into(),
            },
        ];
        let top = MatchingService::top_matches(&entries, "江郎山门票多少钱", 2);
        assert_eq!(top.len(), 2);
        assert_eq!(
            top[0].a, "专门答案",
            "更长的关键词（更具体）应排第一"
        );
    }
}

#[cfg(test)]
mod recommendation_tests {
    use super::*;

    fn shop(id: &str, name: &str, tags: Vec<&str>, sponsored: bool) -> Shop {
        Shop {
            id: id.into(),
            name: name.into(),
            monster: "dujiao".into(),
            typ: "餐馆".into(),
            phone: None,
            qa: vec![],
            blurb: Some(format!("{name}的一句话定位")),
            tags: tags.into_iter().map(|s| s.to_string()).collect(),
            signature: vec![DishCard {
                name: "三头一掌".into(),
                image: "santouyizhang.png".into(),
                note: "辣得过瘾".into(),
            }],
            media: Vec::new(),
            address: Some("水亭街".into()),
            hours: Some("10:00-21:00".into()),
            sponsored,
        }
    }

    #[test]
    fn recall_by_tag_returns_matching_shops_with_reason() {
        let shops = vec![
            shop("a", "有情调小馆", vec!["有情调", "适合约会"], false),
            shop("b", "实惠大排档", vec!["性价比高"], false),
            shop("c", "普通店", vec!["本地特色"], false),
        ];
        let hits = RecommendationService::recall(&shops, "推荐一家有情调的店");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].shop.id, "a");
        assert!(hits[0].matched_tags.contains(&"有情调".to_string()));
    }

    #[test]
    fn colloquial_words_map_to_tags() {
        let shops = vec![shop("b", "实惠大排档", vec!["性价比高"], false)];
        let hits = RecommendationService::recall(&shops, "衢州哪里吃饭划算实惠");
        assert_eq!(hits.len(), 1, "口语词「划算/实惠」应映射到标签「性价比高」");
    }

    #[test]
    fn sponsored_only_reorders_never_creates_hits() {
        // 没有任何店铺命中有情调 → 推广店也绝不出现。
        let shops = vec![shop("b", "实惠大排档", vec!["性价比高"], true)];
        assert!(RecommendationService::recall(&shops, "哪家有情调").is_empty());

        // 两家都命中，推广店排前且卡片带 sponsored=true。
        let shops = vec![
            shop("a", "有情调小馆", vec!["有情调"], false),
            shop("b", "有情调二号", vec!["有情调"], true),
        ];
        let hits = RecommendationService::recall(&shops, "哪家有情调");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].shop.id, "b", "推广加权只影响排序");
        let (text, cards, images) = RecommendationService::answer(&shops, "dujiao", "哪家有情调").unwrap();
        assert!(text.contains("[推广]"), "推广必须可见标注：{text}");
        assert!(cards.iter().any(|c| c.sponsored));
    }

    #[test]
    fn miss_returns_none_for_fallback_chain() {
        let shops = vec![shop("a", "有情调小馆", vec!["有情调"], false)];
        assert!(RecommendationService::answer(&shops, "dujiao", "江郎山门票多少钱").is_none());
        assert!(!RecommendationService::is_recommend_intent("江郎山门票多少钱"));
    }

    #[test]
    fn old_shop_json_without_new_fields_still_deserializes() {
        let old = r#"{"id":"x","name":"旧店","monster":"dujiao","type":"特产",
            "qa":[{"k":["停车"],"q":"停车？","a":"路边可停。"}]}"#;
        let s: Shop = serde_json::from_str(old).unwrap();
        assert!(s.tags.is_empty() && s.signature.is_empty());
        assert!(!s.sponsored && s.blurb.is_none());
        assert!(s.media.is_empty(), "没有 media 的旧店铺必须原样兼容");
    }

    #[test]
    fn media_sorted_by_role_and_served_paths() {
        let mut s = shop("a", "河边小灶", vec!["有情调"], false);
        s.media = vec![
            MediaItem {
                kind: "video".into(),
                path: "assets/media/demo.mp4".into(),
                poster: Some("assets/dishes/youzha.png".into()),
                caption: Some("宣传片".into()),
                role: Some("宣传片".into()),
            },
            MediaItem {
                kind: "image".into(),
                path: "assets/dishes/youzha.png".into(),
                poster: None,
                caption: None,
                role: Some("菜品".into()),
            },
            MediaItem {
                kind: "image".into(),
                path: "assets/dishes/santouyizhang.png".into(),
                poster: None,
                caption: None,
                role: Some("环境".into()),
            },
            MediaItem {
                kind: "image".into(),
                path: "assets/dishes/douding.png".into(),
                poster: None,
                caption: None,
                role: Some("门头".into()),
            },
        ];
        let sorted = s.sorted_media();
        let roles: Vec<&str> = sorted.iter().filter_map(|m| m.role.as_deref()).collect();
        assert_eq!(roles, vec!["门头", "环境", "菜品", "宣传片"]);
        assert_eq!(s.media[0].role.as_deref(), Some("宣传片"), "原始数组不该被改动");

        let (_, cards, images) = RecommendationService::answer(&[s], "dujiao", "哪家有情调").unwrap();
        let media = &cards[0].media;
        assert_eq!(media[0].path, "/api/media/assets/dishes/douding.png");
        assert_eq!(media[3].path, "/api/media/assets/media/demo.mp4");
        assert_eq!(
            media[3].poster.as_deref(),
            Some("/api/media/assets/dishes/youzha.png"),
            "视频封面也要换成可请求地址"
        );
        // v0.8.1：扁平图片数组 —— 招牌菜 /api/dishes/*，媒体 /api/media/*，
        // 顺序与文案对应；视频条目 kind=video。
        assert!(images.iter().any(|r| r.url == "/api/dishes/santouyizhang.png"));
        assert!(images.iter().any(|r| r.url == "/api/media/assets/media/demo.mp4" && r.kind == "video"));
        assert!(images.iter().all(|r| !r.url.is_empty()), "不给空地址");
    }

    #[test]
    fn images_empty_when_no_media_and_no_dish_image() {
        // 没有图就一个地址都不给 —— 绝不编造 URL。
        let mut s = shop("a", "无情调可言", vec!["有情调"], false);
        s.signature = vec![DishCard { name: "无图菜".into(), image: String::new(), note: String::new() }];
        s.media = Vec::new();
        let (_, _, images) = RecommendationService::answer(&[s], "dujiao", "哪家有情调").unwrap();
        assert!(images.is_empty(), "无图时 images 必须为空：{images:?}");
    }

    #[test]
    fn images_truncated_to_six() {
        // 数量上限：单条回答 ≤6 张，防拖死客户端。
        let mut s = shop("a", "图多馆", vec!["有情调"], false);
        s.media = (0..9)
            .map(|i| MediaItem {
                kind: "image".into(),
                path: format!("assets/dishes/douding.png?i={i}"),
                poster: None,
                caption: None,
                role: Some("环境".into()),
            })
            .collect();
        let (_, _, images) = RecommendationService::answer(&[s], "dujiao", "哪家有情调").unwrap();
        assert!(images.len() <= MAX_IMAGES_PER_ANSWER, "图片数量超上限：{}", images.len());
    }

    #[test]
    fn shop_name_direct_lookup_and_dish_name() {
        let shops = vec![shop("a", "马站底辣味馆", vec!["本地特色"], false)];
        let hits = RecommendationService::recall(&shops, "马站底辣味馆怎么样");
        assert_eq!(hits.len(), 1);
        let hits = RecommendationService::recall(&shops, "哪里能吃三头一掌");
        assert_eq!(hits.len(), 1, "招牌菜名命中也应召回");
    }

    #[test]
    fn recall_truncates_to_three() {
        let shops: Vec<Shop> = (0..5)
            .map(|i| shop(&format!("s{i}"), &format!("馆{i}"), vec!["有情调"], false))
            .collect();
        assert_eq!(RecommendationService::recall(&shops, "有情调").len(), 3);
    }
}

// ================= 跨上下文 DTO 契约 =================
// 三个限界上下文之间通信的数据契约（HTTP API 的请求/响应体）。
// 放在共享内核里，是上下文之间唯一共享的数据形状。

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ChatRequest {
    /// "visitor" | "shop"
    pub context: String,
    #[serde(default)]
    pub shop_id: Option<String>,
    pub monster: String,
    pub message: String,
    /// 阶段 2：客户端持久化的设备标识（游客端自动发现后上报，可空）
    #[serde(default)]
    pub device_id: Option<String>,
    /// 阶段 2：设备名（首次注册时展示用，可空）
    #[serde(default)]
    pub device_name: Option<String>,
    /// 阶段 2：会话 id；为空时后台按设备 + 渠道 + 店铺 + 当天自动开始/恢复
    #[serde(default)]
    pub session_id: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ChatResponse {
    pub answer: String,
    /// 回答来源（三选一，互斥）：
    /// * `kb`：本地知识高置信度命中（AI 若启用只做润色，事实来自知识库）；
    /// * `ai`：本地未命中，由 AI 增强作答；
    /// * `fallback`：本地未命中且 AI 关着 / 失败，回固定兜底话术（绝不编造）。
    /// 另有旁路值 `quota`（额度用尽）与 `local`（离线模式本地直答）。
    pub source: String,
    #[serde(default)]
    pub suggestions: Vec<String>,
    /// 阶段 2：本次咨询归属的会话 id（客户端可回传以延续会话）
    #[serde(default)]
    pub session_id: Option<String>,
    /// 阶段 2：本次提问的主题 id
    #[serde(default)]
    pub topic: Option<String>,
    /// 店铺推荐卡（推荐类问题命中商家档案标签时返回，客户端据此渲染
    /// 店名/招牌菜图/推广角标；其余情况为空数组）。
    #[serde(default)]
    pub cards: Vec<RecommendCard>,
    /// 扁平图片数组（v0.8.1）：客户端拿到即可内联直出，顺序与文案对应。
    /// 只收知识库登记过的真实文件，无图为空数组（不给假地址）。
    /// 旧客户端忽略本字段不受影响（serde default + 只增不改）。
    #[serde(default)]
    pub images: Vec<ImageRef>,

}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct RegisterShopRequest {
    pub name: String,
    #[serde(rename = "type")]
    pub typ: String,
    pub monster: String,
    #[serde(default)]
    pub phone: String,
    /// 老板最想被问的问题（原始问句，注册用例据此生成占位问答）
    #[serde(default)]
    pub questions: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct WeeklyItem {
    pub q: String,
    pub heat: f32,
    /// 真实咨询次数（无数据时的样例条目为 0）
    #[serde(default)]
    pub asked: u64,
    /// 主题 id（样例条目为空）
    #[serde(default)]
    pub topic: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct StatsToday {
    pub total: u64,
    pub by_monster: Vec<MonsterCount>,
    /// 带 shop_id 查询时返回该店今日咨询量
    #[serde(default)]
    pub shop_total: Option<u64>,
}
