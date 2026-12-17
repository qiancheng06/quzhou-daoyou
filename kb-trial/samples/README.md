# 端到端回答样例

这些文件都是 `ask.py --save` 的真实运行输出，不是手写。文件头会写模式，注意区分。

## 真实模型调用（6 条）

本机没有 `DEEPSEEK_API_KEY`，也没有 Ollama；真实调用走的是环境里的 Anthropic 兼容网关：

- provider：`gateway`
- model：`deepseek-v4.1-flash`
- 文件里标注：`模式：真实模型调用`

| 文件 | 问题 | 看点 |
|---|---|---|
| `model-hebian.md` | 衢州哪家吃饭有情调 | 推荐河边小灶，准确标注价格/地址缺失 |
| `model-daiwa.md` | 带娃去哪玩 | 组合水亭门 + 桃源七里，提示室内备选 |
| `model-yutian.md` | 外头落雨，有什么不淋雨的地方 | 组合龙游石窟/根宫佛国/孔庙，提示台阶湿滑 |
| `model-jianglangshan-ticket.md` | 江郎山门票多少钱 | 不报价，明确说资料库没写死 |
| `model-sanxiaoyao.md` | 三小妖是谁 | 组合三条传说，区分原文与推断 |
| `model-longyoushiku.md` | 龙游石窟是谁挖的 | 承认「没有公认答案」，不编开凿者 |

复现其中任意一条：

```bash
python3 -I ask.py "江郎山门票多少钱" --provider gateway --top-k 6
```

## 离线模板拼接（2 条）

不调用模型，用检索候选 + 模板拼接，**不是模型生成**，文件里标注：
`模式：离线模板拼接（非模型）`。

| 文件 | 问题 |
|---|---|
| `offline-hebian.md` | 衢州哪家吃饭有情调 |
| `offline-daiwa.md` | 带娃去哪玩 |

复现：

```bash
python3 -I ask.py "带娃去哪玩" --provider offline --top-k 6
```

两组的区别只在于最后生成回答的环节；前面的归一化、概念扩展、BM25 + 模糊 + 先验打分是同一套。
