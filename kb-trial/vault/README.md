# vault：给运营/商家填的知识库

用 Obsidian 直接打开这个 `vault/` 文件夹即可（Open folder as vault）。
一个条目一个 `.md`，不要建子文件夹套子文件夹；`_templates/` 和本 README 不会被检索。

## 放哪里

| 类型 | 目录 | 例子 |
|---|---|---|
| 商家 | `shops/` | 饭店、民宿、特产店 |
| 景点 | `attractions/` | 江郎山、龙游石窟、水亭门 |
| 传说 | `legends/` | 三小妖、烂柯山传说 |
| 常见问题 | `faq/` | 门票、交通、一日游、带娃 |

## 最小填写要求

- `id`：英文小写/数字/下划线/短横线，全库唯一，不要改。
- `title`：正式名称。
- `aliases`：游客可能说的口语名，能多写就多写。
- `tags`：软标签，例如 `适合约会`、`性价比高`、`适合带娃`、`适合拍照`、`雨天室内`。
- `area`：写到区县/街区，例如 `柯城区·水亭门`。
- `type`：只能是 `商家` / `景点` / `传说` / `FAQ`。
- `price` / `hours`：**没核实就留空**，不要猜；正文写「以官方公告为准」。
- `images`：只填仓库里真实存在的路径（如 `assets/dishes/shiliu.png`）；没有就 `[]`。
- `media`：多图 / 视频宣传位，JSON 数组，可留 `[]`。每项 `type`（image/video）、`path`（仓库真实路径）、`poster`（视频封面，视频必填）、`caption`（一句宣传语）、`role`（门头/环境/菜品/宣传片）。示例：
  `media: [{"type":"image","path":"assets/dishes/shiliu.png","caption":"胡柚礼盒","role":"菜品"},{"type":"video","path":"assets/media/demo-qingwei.mp4","poster":"assets/dishes/santouyizhang.png","caption":"样板宣传片（生成占位）","role":"宣传片"}]`
- `related`：其他条目的 `id`，没有就 `[]`。
- `verified`：`已核实` / `待核实` / `样板演示`，如实写。
- `summary`：一句话，游客能听懂。

## 正文建议

```markdown
## 一句话
用大白话说清楚这是什么。

## 事实
只写有据可查的：地址、价格、时间、招牌、历史。没有就写「未核实/以官方公告为准」。

## 适合场景
适合约会、带娃、拍照……没有就删掉。
```

## 新增条目

推荐用命令生成，避免 frontmatter 写错：

```bash
cd ..
python3 -I new_entry.py --id laowang --type 商家 --title "老王烤饼" --area "柯城区·水亭门"
```

生成后把 `price` / `hours` / `images` / `summary` / 正文补好，再自测：

```bash
python3 -I ask.py "老王烤饼" --top-k 5
```
