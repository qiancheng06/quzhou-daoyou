#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""新建一条知识（老板/运营用，不需要懂代码）。

    python3 -I new_entry.py --id laowang --type 商家 --title "老王烤饼"
    python3 -I new_entry.py --id lanke2 --type 传说 --title "烂柯山新传说" --area "柯城区"

生成的文件已经带好 frontmatter 所有字段，用 Obsidian 或任意文本编辑器
把空字段填上即可。图片填仓库里真实存在的路径（如 assets/dishes/xxx.png），
没有图就留 []，不要编不存在的图片。
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
VAULT = HERE / "vault"
TYPE_DIR = {
    "商家": "shops",
    "景点": "attractions",
    "传说": "legends",
    "FAQ": "faq",
}

TEMPLATE = """---
id: {eid}
title: "{title}"
aliases: [{aliases}]
tags: [{tags}]
area: "{area}"
type: {typ}
subtype: ""
price: ""
hours: ""
images: []
related: []
verified: "待核实"
source: "运营手工录入"
summary: ""
---

## 一句话

（用一句大白话写清楚这是什么，游客能听懂。）

## 事实

（只写有据可查的内容：地址、价格、时间、招牌、历史。没有就写“未核实/以官方公告为准”，不要编。）

## 适合场景

（例如：适合约会、适合带娃、适合拍照。没有就删掉这一行。）
"""


def qlist(items: list[str]) -> str:
    return ", ".join(json.dumps(x, ensure_ascii=False) for x in items)


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description="新增一条 kb-trial 知识")
    ap.add_argument("--id", required=True, help="英文/数字 id，例如 laowang、jianglangshan2")
    ap.add_argument("--type", required=True, choices=list(TYPE_DIR), help="条目类型")
    ap.add_argument("--title", required=True, help="条目标题，例如 老王烤饼")
    ap.add_argument("--area", default="衢州市", help="区域，例如 柯城区·水亭门")
    ap.add_argument("--aliases", default="", help="别名，用逗号分隔；口语说法都可以放")
    ap.add_argument("--tags", default="", help="标签，用逗号分隔；例如 本地特色,性价比高")
    args = ap.parse_args(argv)

    eid = args.id.strip()
    if not re.fullmatch(r"[a-z0-9][a-z0-9_-]{1,60}", eid):
        print("id 只能用英文小写、数字、下划线、短横线（2-61 位）。", file=sys.stderr)
        return 2

    sub = TYPE_DIR[args.type]
    path = VAULT / sub / f"{eid}.md"
    if path.exists():
        print(f"已存在：{path}", file=sys.stderr)
        return 2

    aliases = [x.strip() for x in args.aliases.split(",") if x.strip()]
    tags = [x.strip() for x in args.tags.split(",") if x.strip()]
    content = TEMPLATE.format(
        eid=eid,
        title=args.title.replace('"', '\\"'),
        aliases=qlist(aliases),
        tags=qlist(tags),
        area=args.area.replace('"', '\\"'),
        typ=args.type,
    )
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")
    print(f"已创建：{path}")
    print("下一步：用编辑器把 price / hours / images / summary / 正文填好。")
    print(f"自测：python3 -I ask.py \"{args.title}\" --top-k 5")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
