# kb-trial：衢州导游试用知识库（Obsidian + 软匹配 + AI 推断）

这套东西是给「衢州导游 · 三小妖上岗」做试点的：知识库用 Obsidian 能直接打开的 Markdown，
检索走「相关就能召回」的软匹配，最后交给大模型判断相关性、换说法、组合回答。
**价格、营业时间、地址、电话、预约规则只允许来自知识库原文；查不到就明说没有，不许编。**

> 目录独立在 `kb-trial/`，不碰 Rust 的 `Cargo.toml` / `src/` / `target/`，也不影响 v0.8.0 的
> 「店铺名 + 招牌菜图片 + 推广位」能力。

---

## 三条命令（复制就能跑）

在 `kb-trial/` 目录下执行：

```bash
# 1）跑 demo：问一个口语问题（默认离线模板，不花钱、不联网）
python3 -I ask.py "衢州哪家吃饭有情调"

# 2）加一条新知识：生成带完整 frontmatter 的 Markdown，再用编辑器填内容
python3 -I new_entry.py --id laowang --type 商家 --title "老王烤饼" --area "柯城区·水亭门"

# 3）切换模型：平台、地址、模型名都在 providers.toml 里
python3 -I switch_model.py deepseek
```

切换后确认：

```bash
python3 -I switch_model.py --show
python3 -I switch_model.py --list
```

### 多平台：只改 baseURL + 模型，业务代码不动

`providers.toml` 是唯一的平台配置源；`local.json`（已 gitignore）只存本机选择和临时覆盖。
所有平台共用同一套 `prompts/guide_answer.md` 人设、知识库检索、三段式输出和推荐卡片 schema。

| provider | 用途 | 地址 / 模型 | 需要的环境变量 |
|---|---|---|---|
| `offline` | 不联网，检索 + 模板拼回答 | 无 | 无 |
| `deepseek` | DeepSeek 官方（已实测） | `https://api.deepseek.com` / `deepseek-chat` | `DEEPSEEK_API_KEY` |
| `openai` | OpenAI 官方 | `https://api.openai.com/v1` / `gpt-4o-mini` | `OPENAI_API_KEY` |
| `ollama` | 本机模型 | `http://127.0.0.1:11434/v1` / `qwen2.5:7b` | 无 |
| `custom` | 任意 OpenAI 兼容平台 / 中转 / 自建网关（已用本地转换代理实测） | 自己填 | 按需 `CUSTOM_API_KEY` |
| `gateway` | 项目环境里的 Anthropic 兼容网关（旧） | `ANTHROPIC_BASE_URL` | `ANTHROPIC_API_KEY` |

**换平台示例（不碰代码）：**

```bash
# 看有哪些平台，* 是当前
python3 -I switch_model.py --list

# 切到 DeepSeek 官方（key 只从环境变量读，不写进任何文件）
export DEEPSEEK_API_KEY=sk-你的key
python3 -I switch_model.py --provider deepseek
python3 -I ask.py "衢州哪家吃饭有情调"

# 任意 OpenAI 兼容平台：临时填 baseURL + 模型名
python3 -I switch_model.py --provider custom \
  --set-base-url http://127.0.0.1:18080/v1 \
  --set-model 你的模型名

# 清除这台机器的临时覆盖
python3 -I switch_model.py --clear-overrides --provider custom
```

首次不带参数运行 `switch_model.py` 会进入交互式引导，按提示选平台、填 baseURL 和模型名即可。

**Key 安全**：仓库里不存任何 key。只从 `api_key_env` 指定的环境变量读取；
也可以自己放 `kb-trial/.env`，但 `.env` / `.env.*` / `local.json` 都已写进 `.gitignore`，
报告和命令里一律打码。

**实测状态（2026-12-17）**：
- DeepSeek 官方：真实 200，`deepseek-flash`，耗时 0.7s / 2.8~4.7s（短探针 / 完整问答），见 `evidence/a-deepseek-*`；
- 第二个 OpenAI 兼容端点：环境里没有 Ollama，Studio 网关的 OpenAI 路径返回 401，
  因此用 `/tmp` 下的本地 OpenAI→Anthropic 转换代理（上游是真实网关模型）验证，`ask.py` 零改动跑通 200 / 11.6s，
  见 `evidence/b-compat-matrix.txt`；这是本地兼容性代理，不是 Ollama、也不是公网中转；
- `switch_model.py` 的首次交互引导、`--list`、旧简写、非法地址/未知平台报错都已实跑，见 `evidence/b-switch-cli.txt`；
- 输出 schema：`validate_output.py` 对上面两份真实输出都通过（含图片/视频路径存在性检查）。

### 输出格式校验

```bash
# 校验一次真实问答（ask.py --json 的输出）
python3 -I ask.py "带娃去哪玩" --provider deepseek --json > /tmp/ask.json
python3 -I validate_output.py /tmp/ask.json --check-paths
```

校验内容：`answer`、`facts/inferences/missing/used_entries`、`confidence`，
以及可选 `cards` 的 id/title/type/area/summary/price/hours、`images` 数组、
`media` 的 image/video 类型、视频必须有 poster、路径必须真实存在。
失败会打印 `[FAIL] 字段/原因` 并以非 0 退出。

---

## 文件布局

```
kb-trial/
├── README.md                  # 本文件
├── providers.toml             # 唯一模型配置：各平台 base_url / model / key 环境变量
├── local.json                 # 本机当前平台和临时覆盖（gitignore，不提交）
├── kb.py                      # 解析 vault、软匹配检索、离线兜底回答
├── ai.py                      # 组装 prompt、OpenAI/Anthropic 兼容调用、解析 JSON
├── ask.py                     # 命令行入口：提问、打印候选和回答、存档
├── switch_model.py            # 切平台 / 列平台 / 临时改 baseURL 和模型
├── validate_output.py         # 校验模型输出 JSON schema 和图片/视频路径
├── new_entry.py               # 一条命令生成新条目模板
├── eval.py                    # 真实评测：软匹配 vs 纯关键词
├── prompts/guide_answer.md    # 系统提示词（防编造规则 + JSON 输出格式）
├── vault/                     # Obsidian 知识库本体，一个条目一个 .md
│   ├── README.md              # 给运营看的填写说明
│   ├── _templates/entry.md    # 新条目模板（加载时自动跳过）
│   ├── shops/                 # 商家（8 条）
│   ├── attractions/           # 景点（16 条）
│   ├── legends/               # 传说（7 条）
│   └── faq/                   # 常见问题（15 条）
├── eval/
│   ├── questions.json         # 36 条问题：18 条直问 + 18 条口语改写
│   ├── results.json           # 真实评测原始结果
│   └── results.md             # 真实评测对比表
├── samples/                   # 端到端回答样例（真实模型 / 离线分开放）
├── evidence/                  # 实测证据：DeepSeek 探针、完整问答、兼容矩阵、测试日志
└── tests/test_retrieval.py    # 标准库 unittest，自检数据、召回、平台配置、输出校验
```

知识库共 **46 条**（≥30）：商家 8、景点 16、传说 7、FAQ 15。
图片只引用仓库里真实存在的 `assets/dishes/*.png`；没有图的条目 `images: []`，不编路径。
商家宣传位可另填 `media`（多图 + 视频），路径同样必须是仓库里真实存在的文件；视频必须有 `poster` 封面。

---

## 知识条目长什么样

`vault/shops/hebian.md` 示例：

```markdown
---
id: hebian
title: "河边小灶（样板）"
aliases: ["河边小灶", "信安湖边小灶", "湖边吃饭"]
tags: ["有情调", "适合约会", "性价比高", "本地特色"]
area: "柯城区·信安湖畔"
type: 商家
subtype: "本地菜"
price: ""
hours: ""
images: ["assets/dishes/xiaolongkui.png"]
media: [{"type":"image","path":"assets/dishes/xiaolongkui.png","caption":"小笼粿","role":"菜品"},{"type":"video","path":"assets/media/demo-hebian.mp4","poster":"assets/dishes/xiaolongkui.png","caption":"样板宣传片（生成占位）","role":"宣传片"}]
related: ["shuitingmen", "qingwei"]
verified: "样板演示"
source: "试用知识库样板"
summary: "信安湖边的小灶馆子，窗边位一开灯就有情调。"
---

## 一句话
...
```

- `title` 是正式名；`aliases` 放游客口语说法；`tags` 放「适合约会 / 适合带娃 / 性价比高」这类软标签。
- `price` / `hours` 没核实就留空，正文写「以官方公告为准」，AI 会被强制标注为「资料里没写」。
- `images` 只填仓库里真实存在的相对路径；没有就 `[]`。
- `media` 可选，多图 / 视频宣传位；每项字段 `type`（image/video）、`path`、`poster`（视频封面，视频必填）、`caption`、`role`（门头/环境/菜品/宣传片）。输出时按门头 → 环境 → 菜品 → 宣传片排序；视频不会被当成图片。
- `related` 填其他条目的 `id`，方便互相跳转。
- 新增条目后自测：

```bash
python3 -I ask.py "老王烤饼" --top-k 5
```

---

## 软匹配是怎么做的（为什么不是关键词硬检测）

1. **归一化**：全半角、大小写、标点、常见语气词（「一下」「请问」）先清掉。
2. **概念扩展**：内置 20 多组概念，例如
   - 有情调/适合约会 ← 小情侣、灯光好看、浪漫、氛围
   - 性价比高 ← 划算、实惠、不贵、预算不多
   - 适合带娃 ← 小朋友、孩子、亲子、不累
   - 适合拍照 ← 出片、拍照好看、发朋友圈
   - 雨天室内 ← 落雨、淋雨、下雨、室内
   - 不吃辣 ← 清淡、怕辣、不辣
3. **多路打分**：概念命中 + BM25（CJK 二元组）+ 模糊相似度 + 类型先验 + 名称命中 − 负向惩罚。
4. **不设硬门槛**：只要分数 > 0，候选就带出来交给 AI；不是「没命中关键词就回不知道」。
5. **可解释**：每条候选带 `score` 和 `reasons`，例如「概念命中：适合约会」「模糊相似 0.62」。

纯关键词基线只认「问题里完整包含标题/别名/标签」，只用于评测对比，不用于线上回答。

---

## 评测结果（真实运行，不是估算）

```bash
python3 -I eval.py
```

当前结果（46 条知识、36 条问题、k=5）：

| 指标 | 软匹配 | 纯关键词基线 |
|---|---:|---:|
| 总 hit@1 | **100%** | 58% |
| 总 hit@5 | **100%** | 58% |
| 总 MRR@5 | **100%** | 58% |
| 口语改写 hit@5 | **100%** | 17% |
| 零召回问题数 | **0** | 15 |

完整逐题表见 `eval/results.md`。其中 18 条口语改写题里，15 条基线完全召回不到，
满足「至少 10 条不含条目原词」的要求。

---

## 常见失败怎么办

| 现象 | 原因 | 处理 |
|---|---|---|
| `ModuleNotFoundError` / 读不到条目 | 不在 `kb-trial/` 下执行 | `cd kb-trial` 再跑；统一用 `python3 -I` |
| DeepSeek 报 401 | 没设 `DEEPSEEK_API_KEY` 或 key 错 | `export DEEPSEEK_API_KEY=sk-...`，再 `--provider deepseek` |
| DeepSeek 超时 | 网络/接口慢 | 调大 `providers.toml` 里该平台的 `timeout_sec`，或临时 `--provider offline` |
| Ollama 连接失败 | 没启动或没 pull 模型 | `ollama serve`；`ollama pull qwen2.5:7b` |
| 网关报「没有 text block」/ JSON 截断 | 推理模型把 `max_tokens` 用在了 thinking，正文为空或被截断 | 调大该平台 `max_tokens`，或换非推理模型；仍失败就 `--provider offline` 留证据，不要冒充模型输出 |
| `validate_output.py` 报缺 poster / 路径不存在 | 视频没封面，或图片/视频路径写错 | 按提示补 `poster`，路径只写仓库里真实存在的相对路径 |
| 回答里没有价格/时间 | 条目本来就没核实 | 这是正确行为；补 `price` / `hours` 后再试 |
| 新条目搜不到 | frontmatter 少 `id/title`，或文件放在 `_templates` | 用 `new_entry.py` 生成；确认在 `shops/attractions/legends/faq` 下 |
| 图片不显示 | `images` 路径写错 | 只写仓库真实路径，如 `assets/dishes/shiliu.png` |

---

## 边界（当前没做的）

- 这是**试用知识库**，部分商家条目是「样板」，真实店名（邵永丰、不老神鸡）也只写公开常识，
  价格/营业时间标「待核实」；上线前必须由商家/官方补全。
- 没有做向量数据库/embedding 服务；当前软匹配是纯标准库、可离线复现的轻量方案。
- 没有接生产 Rust 服务；`kb-trial/` 是独立试点，后续可由服务端读取同一份 Markdown。
- 图片只做了 Markdown 引用，没有做图片理解/以图搜图。
