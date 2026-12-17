#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""评测：软匹配 vs 纯关键词硬匹配。

    python3 -I eval.py
    python3 -I eval.py --k 5 --json eval/results.json

指标：
- hit@1：排第一的候选是否在期望集合里
- hit@k：前 k 个候选里是否至少有一个在期望集合里
- MRR@k：第一个命中的排名的倒数（没命中记 0）
- 零召回：前 k 个候选一个都不沾边（基线常见）
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any, Dict, List

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import kb  # noqa: E402


def load_questions(path: Path) -> List[Dict[str, Any]]:
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, list) or not data:
        raise SystemExit("questions.json 需要是非空数组")
    return data


def first_hit_rank(ids: List[str], expected: set[str], k: int) -> int:
    for i, eid in enumerate(ids[:k], 1):
        if eid in expected:
            return i
    return 0


def pct(x: float) -> str:
    return f"{x * 100:.0f}%"


def run(questions: List[Dict[str, Any]], entries, k: int) -> Dict[str, Any]:
    retriever = kb.Retriever(entries)
    valid = {e.eid for e in entries}
    rows: List[Dict[str, Any]] = []

    for q in questions:
        missing = [x for x in q["expected"] if x not in valid]
        if missing:
            raise SystemExit(f"{q['id']} 的 expected 含不存在的 id：{missing}")
        expected = set(q["expected"])
        soft = retriever.retrieve(q["question"], k=k)
        soft_ids = [c.entry.eid for c in soft]
        base = kb.baseline_rank(entries, q["question"], k=k)
        base_ids = [e.eid for e, _ in base]

        rows.append(
            {
                "id": q["id"],
                "subset": q.get("subset", "direct"),
                "question": q["question"],
                "expected": q["expected"],
                "soft_top": [
                    {
                        "id": c.entry.eid,
                        "title": c.entry.title,
                        "score": round(c.score, 4),
                        "reasons": c.reasons,
                    }
                    for c in soft
                ],
                "soft_ids": soft_ids,
                "soft_rank": first_hit_rank(soft_ids, expected, k),
                "baseline_top": [
                    {"id": e.eid, "title": e.title, "score": s} for e, s in base
                ],
                "baseline_ids": base_ids,
                "baseline_rank": first_hit_rank(base_ids, expected, k),
            }
        )

    def summarize(subset: str | None) -> Dict[str, Any]:
        rs = [r for r in rows if subset is None or r["subset"] == subset]
        n = len(rs)
        soft_h1 = sum(1 for r in rs if r["soft_rank"] == 1) / n
        soft_hk = sum(1 for r in rs if r["soft_rank"] > 0) / n
        base_h1 = sum(1 for r in rs if r["baseline_rank"] == 1) / n
        base_hk = sum(1 for r in rs if r["baseline_rank"] > 0) / n
        soft_mrr = sum((1.0 / r["soft_rank"]) if r["soft_rank"] else 0.0 for r in rs) / n
        base_mrr = sum((1.0 / r["baseline_rank"]) if r["baseline_rank"] else 0.0 for r in rs) / n
        return {
            "n": n,
            "soft_hit@1": soft_h1,
            "soft_hit@k": soft_hk,
            "soft_mrr@k": soft_mrr,
            "baseline_hit@1": base_h1,
            "baseline_hit@k": base_hk,
            "baseline_mrr@k": base_mrr,
            "soft_zero": sum(1 for r in rs if r["soft_rank"] == 0),
            "baseline_zero": sum(1 for r in rs if r["baseline_rank"] == 0),
        }

    return {
        "k": k,
        "entries": len(entries),
        "overall": summarize(None),
        "direct": summarize("direct"),
        "paraphrase": summarize("paraphrase"),
        "rows": rows,
    }


def render_markdown(result: Dict[str, Any]) -> str:
    k = result["k"]
    o, d, p = result["overall"], result["direct"], result["paraphrase"]
    lines: List[str] = []
    lines.append("# 软匹配 vs 纯关键词基线（真实运行结果）")
    lines.append("")
    lines.append(f"- 知识条目：{result['entries']} 条")
    lines.append(f"- 问题数：{o['n']} 条（直接问法 {d['n']} 条，改写/口语 {p['n']} 条）")
    lines.append(f"- 指标口径：hit@{k} 表示前 {k} 个候选里至少有一个期望条目；MRR@{k} 表示第一个命中排名的倒数。")
    lines.append("- 基线：`kb.baseline_rank`，必须完整包含标题/别名/标签才算命中，即旧式关键词硬匹配。")
    lines.append("")
    lines.append("## 汇总对比")
    lines.append("")
    lines.append(f"| 指标 | 软匹配 | 纯关键词基线 | 差值 |")
    lines.append("|---|---:|---:|---:|")
    rows = [
        ("hit@1", o["soft_hit@1"], o["baseline_hit@1"]),
        (f"hit@{k}", o["soft_hit@k"], o["baseline_hit@k"]),
        (f"MRR@{k}", o["soft_mrr@k"], o["baseline_mrr@k"]),
    ]
    for name, a, b in rows:
        lines.append(f"| {name} | {pct(a)} | {pct(b)} | {pct(a - b)} |")
    lines.append(f"| 零召回问题数 | {o['soft_zero']} | {o['baseline_zero']} | - |")
    lines.append("")
    lines.append("### 改写/口语子集")
    lines.append("")
    lines.append(f"| 指标 | 软匹配 | 纯关键词基线 | 差值 |")
    lines.append("|---|---:|---:|---:|")
    for name, key in [("hit@1", "hit@1"), (f"hit@{k}", f"hit@{k}"), (f"MRR@{k}", f"mrr@{k}")]:
        if key == f"hit@{k}":
            a, b = p["soft_hit@k"], p["baseline_hit@k"]
        elif key == f"mrr@{k}":
            a, b = p["soft_mrr@k"], p["baseline_mrr@k"]
        else:
            a, b = p["soft_hit@1"], p["baseline_hit@1"]
        lines.append(f"| {name} | {pct(a)} | {pct(b)} | {pct(a - b)} |")
    lines.append(f"| 零召回问题数 | {p['soft_zero']} | {p['baseline_zero']} | - |")
    lines.append("")
    lines.append("## 逐题明细")
    lines.append("")
    lines.append("| # | 类型 | 问题 | 软匹配 Top1（分数） | 软 hit@k | 基线 Top1（命中词） | 基线 hit@k |")
    lines.append("|---|---|---|---|---|---|---|")
    for r in result["rows"]:
        soft = r["soft_top"][0]
        soft_s = f"{soft['title']} (`{soft['id']}`, {soft['score']:.3f})" if soft else "-"
        base = r["baseline_top"][0] if r["baseline_top"] else None
        base_s = f"{base['title']} (`{base['id']}`, {base['score']})" if base else "（无命中）"
        lines.append(
            f"| {r['id']} | {'直接' if r['subset'] == 'direct' else '改写'} | {r['question']} | "
            f"{soft_s} | {'✅' if r['soft_rank'] else '❌'} | {base_s} | {'✅' if r['baseline_rank'] else '❌'} |"
        )
    lines.append("")
    lines.append("## 结论")
    lines.append("")
    lines.append(
        f"- 软匹配整体 hit@{k} 为 {pct(o['soft_hit@k'])}，基线为 {pct(o['baseline_hit@k'])}；"
        f"改写子集软匹配 {pct(p['soft_hit@k'])}，基线 {pct(p['baseline_hit@k'])}。"
    )
    lines.append(
        f"- 基线在 {o['baseline_zero']} 条问题上完全召回不到候选（零召回），"
        f"软匹配为 {o['soft_zero']} 条：软匹配不设硬门槛，始终把弱相关候选交给 AI 判断。"
    )
    lines.append(
        "- 基线命中时也可能只命中泛标签（如「景点」），软匹配看的是概念、正文和模糊相似度；"
        "逐题 `reasons` 可在 `results.json` 里查。"
    )
    return "\n".join(lines) + "\n"


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description="评测软匹配 vs 关键词基线")
    ap.add_argument("--k", type=int, default=5)
    ap.add_argument("--questions", default=str(HERE / "eval" / "questions.json"))
    ap.add_argument("--json", default=str(HERE / "eval" / "results.json"))
    ap.add_argument("--md", default=str(HERE / "eval" / "results.md"))
    args = ap.parse_args(argv)

    entries = kb.load_vault()
    if not entries:
        print("没有读到知识条目，先检查 kb-trial/vault/。", file=sys.stderr)
        return 2
    questions = load_questions(Path(args.questions))
    result = run(questions, entries, args.k)

    out_json = Path(args.json)
    out_md = Path(args.md)
    out_json.parent.mkdir(parents=True, exist_ok=True)
    out_md.parent.mkdir(parents=True, exist_ok=True)
    out_json.write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding="utf-8")
    md = render_markdown(result)
    out_md.write_text(md, encoding="utf-8")

    print(md)
    print(f"已写入：{out_json}")
    print(f"已写入：{out_md}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
