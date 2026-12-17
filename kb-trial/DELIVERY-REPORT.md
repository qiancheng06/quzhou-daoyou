# 交付报告：衢州导游试用知识库（kb-trial）

日期：2026-12-17
目录：`kb-trial/`
提交：功能/知识/评测提交见下方「提交记录」，报告补填提交在其后。

---

## 一句话结论

A~G 七项均已落地并真实跑过：46 条 Obsidian Markdown 知识、软匹配检索（无硬门槛）、
带防编造约束的模型层、36 题真实评测（软匹配 100% vs 关键词基线 58%）、
6 条真实模型样例 + 2 条离线样例、新手 README 与自检测试；
G 项新增商家多图/视频宣传位、`/api/media/*` 白名单静态服务与视频 HTTP Range。

本轮追加的两项也已落地：
- **追加 A：DeepSeek 官方接口真实打通**——HTTP 200，`deepseek-flash`，短探针 0.7s、完整问答 2.8～4.7s，
  证据在 `evidence/a-deepseek-*`；key 只从环境变量读取，仓库内无明文。
- **追加 B：多平台 `baseURL + 模型` 切换**——`providers.toml` + `local.json` + 统一 OpenAI 兼容层；
  任意 OpenAI 兼容端点用 `switch_model.py --set-base-url/--set-model` 即可，业务代码零改动。
  第二个端点用 `/tmp` 本地转换代理（上游真实网关）实测通过；**Ollama 仍因本机未安装未实测**。

---

## 追加 A：DeepSeek 官方接口实测

| 要求 | 结果 | 证据 |
|---|---|---|
| 用真实 key 打通官方接口 | ✅ HTTP 200 | `evidence/a-deepseek-probe.txt`、`evidence/a-deepseek-ask.json` |
| baseURL / 模型 | ✅ `https://api.deepseek.com` / `deepseek-chat`（服务端实际返回 `deepseek-flash`） | 探针记录 `model=deepseek-flash` |
| 真实请求/响应记录（脱敏） | ✅ 记录完整请求体、响应体；Authorization 只留 `sk-621…` | `evidence/a-deepseek-probe.txt` |
| 耗时 | ✅ 短探针 716ms；完整问答 2814ms / 4698ms（两次） | 探针 `elapsed=716ms`；ask 输出 `【HTTP】200 / 2814 ms` |
| 返回内容样例 | ✅ `content="收到"`，usage 13/1/14 | `a-deepseek-probe.txt` 末尾 |
| `ask.py` 用 deepseek 完整输出 | ✅ 44 行完整终端输出 | `evidence/a-deepseek-ask-output.txt`（完整 JSON 见 `a-deepseek-ask.json`） |
| 输出 schema 校验 | ✅ `[OK] ... warnings=0` | `python3 -I validate_output.py evidence/a-deepseek-ask.json --check-paths` |
| key 不写仓库 / 不进 git / 不进可复制命令 | ✅ 仓库内只出现 `sk-621…` 打码；完整 key 只存在于测试时的进程环境变量 | `grep -R "sk-621"` 只命中打码行（见安全核查） |
| 失败不假报 | ✅ 本轮未失败；探测/请求错误会如实带 HTTP 状态和错误体 | `ai.py` 的 `ProviderHTTPError` 路径 |

说明：`ask.py --provider deepseek` 真实完成的是一次完整问答（软匹配 top-6 → 模型 JSON → 三段式回答 → 推荐卡片），
不是只发「收到」探针；探针仅用于留下可核对的原始 HTTP 记录。

## 追加 B：多平台可切换（baseURL + 模型）

| 要求 | 结果 | 证据 |
|---|---|---|
| 统一 OpenAI 兼容层，平台由 baseURL/model/key 决定 | ✅ `ai._openai_chat` 统一拼 `/v1/chat/completions`，不硬编码 DeepSeek | `ai.py`；`tests/test_retrieval.py::ProviderConfigTest` |
| 至少支持 DeepSeek / OpenAI / 任意中转 / Ollama | ✅ `providers.toml` 内置 `deepseek/openai/ollama/custom`，另有 `offline/gateway` | `providers.toml` |
| `providers.toml` 多 profile（name/base_url/model/api_key_env/temperature） | ✅ | `providers.toml` 每个 `[providers.*]` |
| `switch_model.py --provider` / `--list` | ✅ | `--list` 输出见 README；CLI 已实跑 |
| `--set-base-url` / `--set-model` 临时覆盖 | ✅ 写入 `local.json`（gitignore），不改 `providers.toml` | 实跑 `custom` 指向本地代理 |
| 保留 `switch_model.py deepseek` 简写 | ✅ 实跑 `custom → deepseek` | 本轮终端记录 |
| 首次使用交互式引导 | ✅ 无 `local.json` 时进入 1=DeepSeek / 2=自定义 / 3=Ollama / 4=offline 引导，按提示填 baseURL/模型/key 变量名 | `evidence/b-switch-cli.txt` |
| 所有平台共用同一套人设/知识库/输出 schema | ✅ 切换只换 transport；prompt、检索、cards 均未分叉 | `ai.answer` 共用 `PROMPT_PATH` |
| DeepSeek 官方实测 | ✅ 见「追加 A」 | `evidence/a-deepseek-*` |
| 第二个 OpenAI 兼容端点实测 | ✅ 本地转换代理 `custom` profile，HTTP 200 / 11.6s / validator 0 错 | `evidence/b-compat-matrix.txt`、`b-custom-endpoint-ask.json` |
| Ollama 实测 | ❌ 未验证：`127.0.0.1:11434` 连接被拒，本机未安装 | `b-compat-matrix.txt` 第 1 节 |
| `validate_output.py` 校验模型 JSON schema | ✅ 23 条单测通过；真实 DeepSeek/代理输出均通过 `--check-paths` | `evidence/b-tests.txt` |
| 多状态图片 + 视频不回退 | ✅ 原有 `media` 排序、视频 poster、推荐卡片渲染保持；本轮真实输出含 2 图 + 1 视频 | `a-deepseek-ask-output.txt` 的【推荐卡片】 |

### 兼容性实测的边界（如实说明）

- 环境没有 Ollama；Studio 网关只开放 Anthropic `/v1/messages`，其 OpenAI 路径固定 401。
- 因此第二个端点使用 `/tmp/oai_proxy.py`：把 OpenAI `/v1/chat/completions` 转成上游 Anthropic `/v1/messages`，
  上游是真实运行的 `deepseek-v4.1-flash`；代理不提交仓库，只证明「只改 baseURL + model，`ask.py` 零改动」。
- 它**不是 Ollama、不是公网中转**，不能据此宣称已覆盖所有第三方中转的鉴权/字段差异。
- 上游是推理模型，会先输出 thinking；代理把 `max_tokens` 下限抬到 8000 才拿到正文。
  `gateway` profile 直连时 1600 预算被 thinking 吃光，JSON 截断后已如实回退离线并报错，未冒充成功。

## A. 试用知识库本体

| 要求 | 结果 | 证据 |
|---|---|---|
| Obsidian 兼容 Markdown vault，放 `kb-trial/` | ✅ | `vault/`，Obsidian 可直接 Open folder as vault |
| 一个条目一个 `.md`，frontmatter 字段齐全 | ✅ | `id,title,aliases,tags,area,type,subtype,price,hours,images,related,verified,source,summary` |
| ≥30 条 | ✅ **46 条** | 商家 8、景点 16、传说 7、FAQ 15 |
| 含真实衢州商家/景点/传说/FAQ | ✅ | 邵永丰麻饼、不老神鸡、江郎山、烂柯山、孔氏南宗家庙、龙游石窟、三小妖等 |
| 含上一轮店铺/招牌菜批次 | ✅ | 河边小灶、马站底辣味馆、南孔有礼特产铺、烂柯山下小院，保留「样板」标注 |
| 图片用仓库已有 `assets/dishes/` | ✅ | 8 条带图，共引用 6 个真实文件：`shiliu/xiangcha/santouyizhang/youzha/xiaolongkui/douding.png` |
| 没图留空、不编路径 | ✅ | 其余 38 条 `images: []`；测试逐条检查文件存在 |
| 不污染 Rust 目录 | ✅ | 本次改动只在 `kb-trial/`，未动 `Cargo.toml` / `src/` / `target/` |

说明：4 条商家是「样板演示数据（非真实商家）」；邵永丰、不老神鸡只写公开品牌信息，
门店地址/价格/营业时间明确标「未核实」，没有编造。

## B. 软匹配检索层

实现文件：`kb.py`

| 要求 | 结果 | 证据 |
|---|---|---|
| 归一化 | ✅ | 全半角、大小写、标点、语气词清理 |
| 别名/同义/口语扩展 | ✅ | 20+ 概念组：有情调、适合约会、性价比、带娃、拍照、雨天、不吃辣、免费等 |
| BM25 / 模糊打分 | ✅ | CJK 二元组 BM25（k1=1.5,b=0.75）+ `SequenceMatcher` + 二元组 Jaccard |
| top-k | ✅ | 默认 6，可 `--top-k` |
| 不设硬门槛 | ✅ | 检索层始终返回 top-k，不因没命中关键词返回空 |
| 候选 + 分数 + 命中理由 | ✅ | `Candidate.score` / `Candidate.reasons`，如「概念命中：适合约会」 |
| 纯关键词基线仅用于评测 | ✅ | `kb.baseline_rank`，必须完整包含标题/别名/标签 |

> 离线模板回答另设 0.30 保守阈值：模板没有模型的理解力，低分噪声宁可说「没查到」。
> 检索层本身仍不设门槛，候选会完整交给真实模型判断。已用「量子计算机怎么造」验证：
> 离线回答如实说没查到；真实模型也拒绝硬凑。

## C. AI 推断层

实现文件：`ai.py`、`prompts/guide_answer.md`、`providers.toml`、`switch_model.py`

| 要求 | 结果 | 证据 |
|---|---|---|
| 一个 prompt 模板给 top-k 原文事实 | ✅ | `prompts/guide_answer.md`，候选含正文/标签/价格/时间/图片/分数/理由 |
| 让模型判断相关性、换说法、组合 | ✅ | 系统规则第 2、3 条 |
| 强制区分原文事实 / 合理推断 | ✅ | JSON 分 `facts` / `inferences`，推断必须写 `basis` |
| 价格/时间/地址缺失必须明说 | ✅ | 硬规则第 2 条，缺失写入 `missing` |
| 不许编造 | ✅ | 规则第 1、5 条；样例中江郎山票价、龙游石窟开凿者均拒绝编造 |
| DeepSeek HTTP | ✅ **已真实实测** | `providers.toml` 读 `DEEPSEEK_API_KEY`；见「追加 A」 |
| Ollama 本地 | ✅ 代码支持 / ⚠️ 未实测 | `http://127.0.0.1:11434/v1` + `qwen2.5:7b`；本机未安装 |
| 切换只改一处 | ✅ | `python3 -I switch_model.py --provider deepseek`（简写 `... deepseek` 也保留） |
| 临时覆盖不写配置 | ✅ | `ask.py --provider ...`；`switch_model.py --set-base-url/--set-model` 只写 gitignore 的 `local.json` |

**本机实际可用的真实模型通道**：Anthropic 兼容网关
`ANTHROPIC_BASE_URL` / `ANTHROPIC_API_KEY` / `ANTHROPIC_MODEL=deepseek-v4.1-flash`。
6 条 `samples/model-*.md` 是这条通道的真实调用；文件内标注「真实模型调用」。

## D. 真实评测与样例

### 评测设置

- 问题集：`eval/questions.json`，**36 条**（直接问法 18 + 口语改写 18）。
- 改写题全部不含条目完整原词；其中 15 条纯关键词基线完全召回不到，满足「≥10 条」。
- k=5；指标 hit@1 / hit@5 / MRR@5 / 零召回数。
- 复现：`python3 -I eval.py`（纯标准库，不调模型，结果可重复）。

### 真实运行结果（`eval/results.md` / `eval/results.json`）

| 指标 | 软匹配 | 纯关键词基线 |
|---|---:|---:|
| 总 hit@1 | **100%** | 58% |
| 总 hit@5 | **100%** | 58% |
| 总 MRR@5 | **100%** | 58% |
| 直接问法 hit@5 | 100% | 100% |
| 口语改写 hit@5 | **100%** | **17%** |
| 零召回问题数 | **0** | **15** |

典型改写题（基线完全无命中）：
- 「小情侣想找个灯光好看的馆子」→ 河边小灶（0.527）
- 「外头落雨，有什么不淋雨的地方」→ 雨天 FAQ（0.582）
- 「不吃辣的人有什么推荐」→ 开化清水鱼（0.493）
- 「衢州哪里不用花钱也能逛」→ 水亭门（0.513）
- 「那几个妖怪的故事发生在哪几条街」→ 独角小妖（0.568）

### 端到端样例

真实模型调用 **6 条**（`samples/model-*.md`）：
`model-hebian`、`model-daiwa`、`model-yutian`、`model-jianglangshan-ticket`、
`model-sanxiaoyao`、`model-longyoushiku`。

离线模板拼接 **2 条**（`samples/offline-*.md`）：`offline-hebian`、`offline-daiwa`。
两组在 `samples/README.md` 中明确分类，文件头也写明模式，未把离线冒充模型。

关键验证：
- 「江郎山门票多少钱」：真实模型不报价，明确说资料库没写死，`missing` 含明确价格。
- 「龙游石窟是谁挖的」：承认没有公认答案，不编开凿者/年代。
- 「三小妖是谁」：组合 3 条传说 + 客服身份，事实与推断分开。
- 「外头落雨…」：组合龙游石窟/根宫佛国/孔庙，提示台阶湿滑，缺失价格/时间。
- 「量子计算机怎么造」：真实模型明确拒绝，不拿低分条目硬凑。

## E. 新手说明

`README.md` 提供三条复制即用命令：

```bash
python3 -I ask.py "衢州哪家吃饭有情调"
python3 -I new_entry.py --id laowang --type 商家 --title "老王烤饼" --area "柯城区·水亭门"
python3 -I switch_model.py deepseek
```

同时包含：文件布局、`providers.toml` 多平台配置、`switch_model.py` 切换/覆盖命令、
DeepSeek/Ollama/OpenAI/自定义端点环境变量、`validate_output.py` 校验示例、知识条目字段说明、
常见失败（401、超时、Ollama 未启动、推理模型把 token 用在 thinking、图片路径错、条目搜不到）处理表。
`vault/README.md` 给运营/商家看；`vault/_templates/entry.md` 是模板，加载时自动跳过。

## G. 多状态宣传素材（多图 / 视频）

### G1 数据结构（增量、向后兼容）

`domain/src/lib.rs` 新增 `MediaItem`，`Shop` 与 `RecommendCard` 各加一个 `#[serde(default)] media: Vec<MediaItem>`：

```json
{"type":"image","path":"assets/dishes/santouyizhang.png","caption":"三头一掌，越辣越香","role":"菜品"}
{"type":"video","path":"assets/media/demo-qingwei.mp4","poster":"assets/dishes/santouyizhang.png","caption":"…","role":"宣传片"}
```

- `type` 只认 `image` / `video`；`poster` 视频必填；`role` 取 门头 / 环境 / 菜品 / 宣传片。
- 旧档案不写 `media` 时反序列化为空数组，`signature`、`price`、`hours`、推广位全部原样保留。
- 已覆盖测试：`old_shop_json_without_new_fields_still_deserializes` 断言 `media.is_empty()`。

### G2 卡片输出

`RecommendCard.media` 按 门头 → 环境 → 菜品 → 宣传片 → 其他 稳定排序（同角色图片在视频前），
`path` / `poster` 由仓库相对路径转成可直接请求的 `/api/media/...`；已经是 `http(s)://` 的地址原样保留。
旧客户端不认识 `media` 时忽略即可；没有素材的店输出 `[]`，不会出现 `null` 或字段缺失。

### G3 静态服务（真实可 GET）

`infrastructure/src/http_server.rs`：

- 路由 `GET /api/media/*file`（同时挂 `/v1/media/*file`），与 `/api/dishes/*` 一样免 JSON 信封但不免 `X-App-Token`。
- 10 个文件白名单**精确匹配**（8 张 PNG + 2 段 MP4），路径参数不拼目录，天然没有 `../` 穿越面；白名单外一律 404。
- 正确 Content-Type：`image/png` / `video/mp4`；带 `Accept-Ranges: bytes`、`Cache-Control: public, max-age=86400`。
- 视频支持单段 HTTP Range：合法范围返回 **206** + `Content-Range: bytes start-end/total` + 精确 `Content-Length`；
  越界 / 多段 / 非法 Range 返回 **416** + `Content-Range: bytes */total`。

### G4 素材真实性

- 图片全部复用仓库已有 `assets/dishes/*.png`，没有新增伪造图片。
- 本机没有商家实拍视频，因此用现有菜品图生成了 2 段**明确的占位宣传片**：
  `assets/media/demo-qingwei.mp4`（21,265 B）、`assets/media/demo-hebian.mp4`（19,205 B），
  H.264 / 480×320 / 4.0 秒 / 无音轨，合计 44K。生成方式：ffmpeg 将两张菜品图做 4 秒 xfade 轮播。
- **这两段不是任何商家的实拍素材**，数据里的 `caption` 也写明「生成占位，非实拍」。
- 证据：`evidence/media-ffprobe.txt`（codec/尺寸/时长/字节）、`evidence/media-frame-qingwei.jpg`（第 1 秒抽帧）。

### G5 兼容与回归

| 检查 | 结果 |
|---|---|
| 旧领域单测不回归 | ✅ 由 GitHub Actions `cargo test -p sanguai-domain` 验证（见 CI 取证） |
| HTTP 集成测试不回归 | ✅ `recommend_chain` 全链路在 CI 跑，含旧卡片、推荐、静态图、新多图/视频 |
| 多图顺序与字段 | ✅ 单测 `media_sorted_by_role_and_served_paths` + 集成断言 2 图 1 视频 |
| 视频 Range | ✅ 集成断言 206 / `video/mp4` / `Accept-Ranges` / `Content-Range` / 100 字节响应体 |
| 白名单外 404 | ✅ 集成断言 `/api/media/assets/media/secret.mp4` → 404 |
| 越界 Range 416 | ✅ 集成断言 `bytes=99999999-` → 416 |
| 无 media 旧条目 | ✅ 集成断言至少一张旧卡片 `media == []` |
| Python 侧 | ✅ 23 条单测全过（`evidence/b-tests.txt`；G 时期 12 条见 `evidence/python-tests.txt`） |

### G6 真实运行证据

- 离线回答（真实读取 vault、真实检索）：`evidence/g-media-offline.txt`
  —— 回答里出现菜品图、可点击视频链接，原文事实列出 media，缺失价格/时间照旧明说。
- 解析后的媒体字段：`evidence/g-media-fields.json`（2 图 + 1 视频，视频带 poster）。
- 视频可播放性：`evidence/media-ffprobe.txt`、`evidence/media-frame-qingwei.jpg`。
- 真实 HTTP 状态/响应头：GitHub Actions **Build Linux run `49995242900`** 中
  `cargo test ... --test recommend_chain -- --nocapture` 的 `==== EVIDENCE ...` 行，
  完整日志留档见 `evidence/ci-recommend-chain.log`（230 行，已去掉 CI 前缀）。关键三行：
  - `GET /api/media/assets/dishes/santouyizhang.png -> 200 image/png`
  - `GET /api/media/assets/media/demo-qingwei.mp4 Range: bytes=0-99 -> 206 video/mp4 Content-Range: bytes 0-99/21265`
  - `白名单外路径 404；越界 Range 416`（同一测试内断言通过）

### G7 商家新增 / 替换素材步骤

1. 把图片/视频放进 `assets/media/`（图片也可继续用 `assets/dishes/`），文件名用英文小写/短横线。
2. 视频先转成浏览器可播的 H.264 MP4，并准备一张同主题封面图；不要依赖服务端转码。
3. 在 `infrastructure/src/http_server.rs` 的 `MEDIA_FILES` 白名单里加一行
   `("assets/media/xxx.mp4", include_bytes!("../../assets/media/xxx.mp4"), "video/mp4")`，
   图片则用 `"image/png"`；**不加白名单不会被服务**（这是防穿越的代价，需重新编译发版）。
4. 在知识条目 `media`（vault frontmatter / `assets/kb.json`）里填 `type/path/poster/caption/role`；
   路径写仓库相对路径，不要写本机绝对路径。
5. 用 `python3 -I -m unittest discover -s tests` 与 `python3 -I ask.py "店名"` 自测，再走 GitHub Actions 构建。
6. 如果以后换 CDN：`media.path` 可直接写 `https://...`，`served()` 会原样输出，不必进白名单；
   前提是 CDN 自己支持 Range 与正确 Content-Type。

## F. 交付、构建与清理

| 要求 | 结果 |
|---|---|
| 全部改动在 `kb-trial/` + G 的 Rust/素材文件 | ✅ A~F 只在 `kb-trial/`；G 另动 `domain`、`infrastructure`、`assets`（见 `git status`） |
| 提交并 push main | ✅ 见「提交记录」 |
| 不影响 Rust 构建 | ✅ 未加依赖、未改 Cargo 配置；未运行 `cargo build --release` |
| 构建验证走 GitHub Actions | ✅ 遵守；Rust 改动的编译与测试全部交给 CI |
| v0.8.0 店铺名/招牌菜图/推广位兼容 | ✅ 卡片新增 `media`，旧字段原样；无 media 的店输出 `[]` |
| 清理临时产物 | ✅ 已删 `__pycache__`、误建嵌套目录；`target/` 为本机既有，不动 |
| 磁盘占用 | `kb-trial/` 约 **796K**（含本轮新增 evidence）；`assets/media/` **44K**；根盘 40G 已用 27G、可用 14G（68%） |

自检命令与结果：

```bash
cd kb-trial
python3 -I -m unittest discover -s tests -v
# Ran 23 tests in 3.593s ... OK
```

覆盖：条目数/类型、frontmatter 完整、id 唯一、related 有效、图片真实存在、
36 题全部 hit@5、≥10 条改写题基线零召回、无关键词也返回候选、离线不编价格、无关问题如实说不知道，
media 路径真实存在、视频带 poster、非法 media 被丢弃；
以及多平台 profile/URL 拼接/key 环境变量/覆盖优先级/无鉴权平台，
和 `validate_output.py` 的合法输出、缺 poster、缺必填段、图片路径不存在、从 ask 输出提取 raw。

---

## 提交记录

- A~F 功能/知识/评测提交：`e59e02c0c52f90092e9bd692ed59a9c01a0f8669`（`e59e02c`，新增 `kb-trial/` 全部内容）
- G 功能提交：`6c57a1f`（多图/视频宣传位、`/api/media/*` Range 服务、占位视频、12 条 Python 测试）
- G 契约修复：`a9d6680`（`/media/*file` 纳入 `docs/api-contract.md`，契约计数 70/84；Linux + 两个 Windows 工作流均绿）
- CI 取证配置：`dd12175`（`recommend_chain` 加 `--nocapture`；Build Linux run `49995242900` 全绿）
- 报告补填提交：`9b7cd1f`（补提交号与 CI 取证）、`db82946`（磁盘实测值）
- 追加 A/B 代码、证据与文档：`6e0e1a4`（`providers.toml`、统一兼容层、`validate_output.py`、DeepSeek 实测与兼容矩阵）
- 追加 B CLI 实测证据：`137461a`（首次交互引导、`--list`、旧简写、非法地址/未知平台）
- 本轮最终提交 `a6d80c7` 的 GitHub Actions 三条工作流全绿：
  Build Linux run `50002784874`、Build Windows run `50002784993`、
  Build Windows B (system IME only) run `50002784977`（均 `completed / success`）。
- 远端：`origin/main`（`https://github.com/monikalnbo/quzhou-daoyou.git`）

## 未完成 / 受限项（如实列出）

1. **DeepSeek 官方 API 已补测（本轮完成）**：HTTP 200、`deepseek-flash`，证据见「追加 A」。
   注意 `deepseek-chat` 请求由服务端调度到 `deepseek-flash`，报告如实记录实际返回模型。
2. **Ollama 仍未实测**：本机 `127.0.0.1:11434` 连接被拒，未安装服务/模型。代码路径已实现，
   安装后 `ollama serve` + `ollama pull qwen2.5:7b` 即可用同一套 OpenAI 兼容层。
3. **第二个兼容端点不是公网中转**：使用 `/tmp` 本地 OpenAI→Anthropic 转换代理，上游是真实网关模型；
   能证明 baseURL 切换零代码改动，但不能代表所有第三方中转的鉴权/字段差异。
4. **早期 6 条真实样例不是 `deepseek-chat`**：仍走环境网关 `deepseek-v4.1-flash`；
   本轮新增的 DeepSeek 官方完整问答见 `evidence/a-deepseek-ask-output.txt`，两者分开陈述。
5. **Python 检索未接生产 Rust 服务**：`kb-trial/` 仍是独立 Python 试点；
   G 只把「多图/视频」接进了 Rust 卡片与静态服务，没有把 Python 软匹配接进去。
6. **没有向量检索**：当前是标准库 BM25 + 概念 + 模糊，优点是离线可复现、零依赖；
   语义泛化不如 embedding，后续可加。
7. **部分内容是样板**：4 条商家为演示数据；真实品牌的价格/营业时间未核实。
   上线前必须由商家/官方补全。
8. **视频是生成占位，不是实拍**：两段 demo MP4 由菜品图轮播生成，只用于验证
   卡片字段、Content-Type、Range 与播放链路；绝不能当商家宣传片对外投放。
9. **白名单素材需重新编译**：新图片/视频要进 `MEDIA_FILES` 并重新发版；当前没有商家上传后台、
   没有转码、没有缩略图生成，视频格式需商家/运营自行转成 H.264 MP4 并配 poster。
10. **客户端 UI 未适配**：Rust API 已输出 `media`，但游客端/商家端界面还没写多图画廊和视频播放器；
   本项只保证「数据 + HTTP 可用」。视频只支持单段 Range，多段请求明确回 416。
11. **素材接口仍要 App Token**：与 `/api/dishes/*` 一致，`<img>`/`<video>` 标签需客户端统一带
    `X-App-Token`，未做匿名静态域名。
