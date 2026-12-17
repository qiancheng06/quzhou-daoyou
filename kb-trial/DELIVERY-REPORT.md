# 交付报告：衢州导游试用知识库（kb-trial）

日期：2026-12-17
目录：`kb-trial/`
提交：功能/知识/评测提交见下方「提交记录」，报告补填提交在其后。

---

## 一句话结论

A~F 六项均已落地并真实跑过：46 条 Obsidian Markdown 知识、软匹配检索（无硬门槛）、
带防编造约束的模型层、36 题真实评测（软匹配 100% vs 关键词基线 58%）、
6 条真实模型样例 + 2 条离线样例、新手 README 与自检测试。
**未验证项**：DeepSeek 官方 API 因本机没有 `DEEPSEEK_API_KEY` 未实测；Ollama 因本机未安装未实测；
真实模型样例走的是环境内 Anthropic 兼容网关（`deepseek-v4.1-flash`），不是 `deepseek-chat`。

---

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

实现文件：`ai.py`、`prompts/guide_answer.md`、`config.json`、`switch_model.py`

| 要求 | 结果 | 证据 |
|---|---|---|
| 一个 prompt 模板给 top-k 原文事实 | ✅ | `prompts/guide_answer.md`，候选含正文/标签/价格/时间/图片/分数/理由 |
| 让模型判断相关性、换说法、组合 | ✅ | 系统规则第 2、3 条 |
| 强制区分原文事实 / 合理推断 | ✅ | JSON 分 `facts` / `inferences`，推断必须写 `basis` |
| 价格/时间/地址缺失必须明说 | ✅ | 硬规则第 2 条，缺失写入 `missing` |
| 不许编造 | ✅ | 规则第 1、5 条；样例中江郎山票价、龙游石窟开凿者均拒绝编造 |
| DeepSeek HTTP | ✅ 代码支持 / ⚠️ 未实测 | `config.json` 读 `DEEPSEEK_API_KEY`；本机无此变量 |
| Ollama 本地 | ✅ 代码支持 / ⚠️ 未实测 | `http://127.0.0.1:11434` + `qwen2.5:7b`；本机未安装 |
| 切换只改一处 | ✅ | `python3 -I switch_model.py deepseek|ollama|gateway|offline`，只改 `provider` |
| 临时覆盖不写配置 | ✅ | `ask.py --provider ...` |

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

同时包含：文件布局、DeepSeek/Ollama/网关环境变量、知识条目字段说明、
常见失败（401、超时、Ollama 未启动、网关空响应、图片路径错、条目搜不到）处理表。
`vault/README.md` 给运营/商家看；`vault/_templates/entry.md` 是模板，加载时自动跳过。

## F. 交付、构建与清理

| 要求 | 结果 |
|---|---|
| 全部改动在 `kb-trial/` | ✅ `git status` 仅显示 `kb-trial/` |
| 提交并 push main | ✅ 见「提交记录」 |
| 不影响 Rust 构建 | ✅ 未修改 Cargo/源码/资源；未运行 `cargo build --release` |
| 构建验证走 GitHub Actions | ✅ 遵守；本次无 Rust 改动，无需本地构建 |
| v0.8.0 店铺名/招牌菜图/推广位兼容 | ✅ 未改相关代码；⚠️ 也**尚未接入** Rust 服务，属并列试点 |
| 清理临时产物 | ✅ 已删 `kb-build/`、`__pycache__`、`/tmp/eval_out.txt` |
| 磁盘占用 | `kb-trial/` 约 **484K**；根盘 40G 已用 27G、可用 14G（67%） |

自检命令与结果：

```bash
cd kb-trial
python3 -I -m unittest discover -s tests -v
# Ran 10 tests ... OK
```

覆盖：条目数/类型、frontmatter 完整、id 唯一、related 有效、图片真实存在、
36 题全部 hit@5、≥10 条改写题基线零召回、无关键词也返回候选、离线不编价格、无关问题如实说不知道。

---

## 提交记录

- 功能/知识/评测提交：`e59e02c0c52f90092e9bd692ed59a9c01a0f8669`（`e59e02c`，新增 `kb-trial/` 全部内容）
- 报告补填提交：本条（HEAD），仅补本报告的提交号
- 远端：`origin/main`（`https://github.com/monikalnbo/quzhou-daoyou.git`）

## 未完成 / 受限项（如实列出）

1. **DeepSeek 官方 API 未实测**：本机没有 `DEEPSEEK_API_KEY`。代码路径已实现，
   填 key 后 `switch_model.py deepseek` 即可；未验证真实响应。
2. **Ollama 未实测**：本机没有 Ollama 服务/模型。代码路径已实现，未验证真实响应。
3. **真实样例不是 `deepseek-chat`**：走环境网关 `deepseek-v4.1-flash`，与 DeepSeek 官方接口
   同属 OpenAI/Anthropic 兼容调用，但模型和网关不同，不能宣称已验证官方 DeepSeek。
4. **未接生产 Rust 服务**：`kb-trial/` 是独立 Python 试点；v0.8.0 能力未被修改，
   但也没有把新检索接入 Rust 端。需要下一步做接口/数据同步。
5. **没有向量检索**：当前是标准库 BM25 + 概念 + 模糊，优点是离线可复现、零依赖；
   语义泛化不如 embedding，后续可加。
6. **部分内容是样板**：4 条商家为演示数据；真实品牌的价格/营业时间未核实。
   上线前必须由商家/官方补全。
7. **图片只做 Markdown 引用**：未做图片理解、以图搜图、客户端渲染适配测试。
