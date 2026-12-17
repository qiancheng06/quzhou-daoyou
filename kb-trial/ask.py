#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""命令行问答：软匹配召回 → AI 推断回答。

用法：
    python3 -I ask.py "衢州哪家吃饭有情调"
    python3 -I ask.py "带娃去哪玩" --top-k 8 --provider gateway
    python3 -I ask.py "江郎山门票多少钱" --save samples/jianglangshan.md
"""

from __future__ import annotations

import argparse
import json
import sys
from datetime import datetime
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import ai  # noqa: E402
from kb import Retriever, load_vault  # noqa: E402

REPO = HERE.parent


def localize_images(text: str, mode: str) -> str:
    """把知识库里的 assets/... 相对路径换成本机可点/可渲染的路径。"""
    if mode == "terminal":
        prefix = str(REPO) + "/"
        return text.replace("](assets/", f"]({prefix}assets/")
    if mode == "saved":
        return text.replace("](assets/", "](../../assets/")
    return text


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description="衢州导游 · 软匹配 + AI 推断 demo")
    ap.add_argument("question", help="游客问题，口语化即可")
    ap.add_argument("--top-k", type=int, default=None, help="召回候选数，默认读 providers.toml")
    ap.add_argument(
        "--provider",
        default=None,
        help="临时覆盖平台（providers.toml 里的名字，如 deepseek/openai/ollama/custom）",
    )
    ap.add_argument("--json", action="store_true", help="输出完整 JSON（含候选和 prompt）")
    ap.add_argument("--save", default=None, help="把本次结果存成 Markdown（用于留证据）")
    ap.add_argument("--quiet", action="store_true", help="只输出回答，不打印候选表")
    args = ap.parse_args(argv)

    cfg = ai.load_config()
    provider = (args.provider or cfg.get("provider") or "offline").lower()
    if provider not in cfg["providers"]:
        print(
            f"未知 provider：{provider}；可选：{', '.join(cfg['providers'])}\n"
            "用 python3 -I switch_model.py --list 查看平台配置。",
            file=sys.stderr,
        )
        return 2
    top_k = args.top_k or int(cfg.get("top_k", 6))

    entries = load_vault()
    if not entries:
        print("没有读到任何知识条目，检查 kb-trial/vault/ 是否存在。", file=sys.stderr)
        return 2
    retriever = Retriever(entries)
    candidates = retriever.retrieve(args.question, k=top_k)
    result = ai.answer(args.question, candidates, cfg=cfg, provider=provider)
    table = ai.candidate_table(candidates)
    rendered = ai.render_result(result, candidates)

    if args.json:
        out = {
            "question": args.question,
            "provider": provider,
            "top_k": top_k,
            "candidates": [c.as_dict() for c in candidates],
            "result": result,
            "rendered": rendered,
        }
        print(json.dumps(out, ensure_ascii=False, indent=2))
    else:
        if not args.quiet:
            print(f"问题：{args.question}")
            print(f"入口：{provider} / top_k={top_k} / 知识条目={len(entries)}")
            print()
            print("【软匹配候选】（不设硬门槛，全部带出来给 AI 判断）")
            print(table)
            print()
        print(localize_images(rendered, "terminal"))

    if args.save:
        save_path = Path(args.save)
        if not save_path.is_absolute():
            save_path = HERE / save_path
        save_path.parent.mkdir(parents=True, exist_ok=True)
        mode_label = "真实模型调用" if result.get("mode") == "model" else "离线模板拼接（非模型）"
        blocks = [
            f"# 问答样例：{args.question}",
            "",
            f"- 时间：{datetime.now().astimezone().isoformat(timespec='seconds')}",
            f"- 模式：{mode_label}",
            f"- provider：{result.get('provider')}",
            f"- model：{result.get('model')}",
            f"- top_k：{top_k}",
            "",
            "## 软匹配候选",
            "",
            table,
            "",
            "## 输出",
            "",
            localize_images(rendered, "saved"),
        ]
        if result.get("model_error"):
            blocks += ["", "## 模型调用错误", "", "```", str(result["model_error"]), "```"]
        if result.get("mode") == "model" and result.get("raw"):
            blocks += ["", "## 模型原始 JSON", "", "```json", result["raw"], "```"]
        blocks += [
            "",
            "## 复现命令",
            "",
            "```bash",
            f'cd kb-trial && python3 -I ask.py "{args.question}" --provider {provider}',
            "```",
            "",
        ]
        save_path.write_text("\n".join(blocks), encoding="utf-8")
        print(f"\n已保存：{save_path}", file=sys.stderr)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
