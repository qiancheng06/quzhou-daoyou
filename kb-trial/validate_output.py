#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""校验模型返回是否符合约定 JSON schema（与平台无关）。

支持三种输入：
1. 模型直接返回的 JSON；
2. OpenAI 兼容接口的原始响应（自动取 choices[0].message.content）；
3. ask.py --json 的完整输出（自动取 result.raw；没有 raw 就用 result）。

用法：
    python3 -I validate_output.py sample.json
    python3 -I ask.py "哪家有情调" --provider deepseek --json > /tmp/out.json
    python3 -I validate_output.py /tmp/out.json
    python3 -I validate_output.py sample.json --check-paths

校验项：
- answer / facts / inferences / missing / used_entries / confidence 必填且类型正确；
- cards 可选；出现时校验 id/title/type、images 字符串数组、media 的 type/path/poster/role；
- 视频必须有 poster；
- --check-paths 时额外检查图片/视频/封面路径在仓库里真实存在。

不合格会逐条指出字段路径，退出码 1；通过退出码 0。
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

ROOT = Path(__file__).resolve().parent
REPO = ROOT.parent
CARD_TYPES = ("商家", "景点", "传说", "FAQ")
MEDIA_TYPES = ("image", "video")
MEDIA_ROLES = ("门头", "环境", "菜品", "宣传片")
CONFIDENCE = ("high", "medium", "low")


def _parse_json(text: str) -> Any:
    s = text.strip()
    if s.startswith("```"):
        s = s.split("\n", 1)[1] if "\n" in s else s
        s = s.rsplit("```", 1)[0]
    return json.loads(s)


def extract_payload(obj: Any) -> Any:
    """从三种输入形态里取出真正的模型 JSON。"""
    if not isinstance(obj, dict):
        return obj
    if "choices" in obj:
        try:
            content = obj["choices"][0]["message"]["content"]
        except (KeyError, IndexError, TypeError):
            raise ValueError("OpenAI 响应里没有 choices[0].message.content")
        return _parse_json(content) if isinstance(content, str) else content
    if isinstance(obj.get("result"), dict):
        result = obj["result"]
        raw = result.get("raw")
        if isinstance(raw, str) and raw.strip():
            return _parse_json(raw)
        return result
    return obj


def validate_payload(data: Any, check_paths: bool = False) -> Tuple[List[str], List[str]]:
    errors: List[str] = []
    warnings: List[str] = []

    if not isinstance(data, dict):
        return ["$ 顶层必须是 JSON 对象"], warnings

    answer = data.get("answer")
    if not isinstance(answer, str) or not answer.strip():
        errors.append("answer 必填，且必须是非空字符串")

    for key in ("facts", "inferences"):
        value = data.get(key)
        if not isinstance(value, list):
            errors.append(f"{key} 必须是数组（不能是字符串/对象）")
            continue
        for i, item in enumerate(value):
            path = f"{key}[{i}]"
            if not isinstance(item, dict):
                errors.append(f"{path} 必须是对象，例如 {{\"claim\": \"...\"}}")
                continue
            claim = item.get("claim")
            if not isinstance(claim, str) or not claim.strip():
                errors.append(f"{path}.claim 必填，且必须是非空字符串")
            if key == "facts" and not str(item.get("source") or item.get("entry") or "").strip():
                warnings.append(f"{path}.source 建议填写候选条目 id，方便追溯")
            if key == "inferences" and not str(item.get("basis") or "").strip():
                warnings.append(f"{path}.basis 建议填写推断依据")

    missing = data.get("missing")
    if not isinstance(missing, list):
        errors.append("missing 必须是数组（没有就 []）")
    else:
        for i, item in enumerate(missing):
            if not isinstance(item, str) or not item.strip():
                errors.append(f"missing[{i}] 必须是非空字符串")

    used = data.get("used_entries")
    if not isinstance(used, list):
        errors.append("used_entries 必须是数组（没有就 []）")
    else:
        for i, item in enumerate(used):
            if not isinstance(item, str) or not item.strip():
                errors.append(f"used_entries[{i}] 必须是非空字符串")

    confidence = data.get("confidence")
    if confidence not in CONFIDENCE:
        errors.append(f"confidence 必须是 {' / '.join(CONFIDENCE)} 之一，当前是 {confidence!r}")

    cards = data.get("cards", [])
    if cards is None:
        cards = []
    if not isinstance(cards, list):
        errors.append("cards 必须是数组（没有明确推荐就给 []）")
        cards = []
    for ci, card in enumerate(cards):
        cp = f"cards[{ci}]"
        if not isinstance(card, dict):
            errors.append(f"{cp} 必须是对象")
            continue
        for field in ("id", "title", "type"):
            val = card.get(field)
            if not isinstance(val, str) or not val.strip():
                errors.append(f"{cp}.{field} 必填，且必须是非空字符串")
        ctype = card.get("type")
        if isinstance(ctype, str) and ctype and ctype not in CARD_TYPES:
            errors.append(f"{cp}.type 必须是 {' / '.join(CARD_TYPES)} 之一，当前是 {ctype!r}")
        for field in ("area", "summary", "price", "hours"):
            val = card.get(field, "")
            if not isinstance(val, str):
                errors.append(f"{cp}.{field} 必须是字符串（未知就空字符串）")

        images = card.get("images", [])
        if not isinstance(images, list):
            errors.append(f"{cp}.images 必须是路径字符串数组")
            images = []
        for ii, path in enumerate(images):
            if not isinstance(path, str) or not path.strip():
                errors.append(f"{cp}.images[{ii}] 必须是非空路径字符串")
            elif check_paths:
                _check_path(f"{cp}.images[{ii}]", path, errors)

        media = card.get("media", [])
        if not isinstance(media, list):
            errors.append(f"{cp}.media 必须是数组（没有就 []）")
            media = []
        seen_video = False
        for mi, item in enumerate(media):
            mp = f"{cp}.media[{mi}]"
            if not isinstance(item, dict):
                errors.append(f"{mp} 必须是对象，例如 {{\"type\":\"image\",\"path\":\"assets/...\"}}")
                continue
            kind = item.get("type")
            if kind not in MEDIA_TYPES:
                errors.append(f"{mp}.type 必须是 image / video，当前是 {kind!r}")
            path = item.get("path")
            if not isinstance(path, str) or not path.strip():
                errors.append(f"{mp}.path 必填，且必须是非空路径字符串")
            elif check_paths:
                _check_path(f"{mp}.path", path, errors)
            poster = item.get("poster", "")
            if kind == "video":
                seen_video = True
                if not isinstance(poster, str) or not poster.strip():
                    errors.append(f"{mp}.poster 视频必须有封面（poster 不能为空）")
                elif check_paths:
                    _check_path(f"{mp}.poster", poster, errors)
            for field in ("caption", "role"):
                val = item.get(field, "")
                if not isinstance(val, str):
                    errors.append(f"{mp}.{field} 必须是字符串")
            role = item.get("role", "")
            if isinstance(role, str) and role and role not in MEDIA_ROLES:
                warnings.append(
                    f"{mp}.role 建议用 {' / '.join(MEDIA_ROLES)} 之一，当前是 {role!r}"
                )
        if seen_video and not any(
            isinstance(m, dict) and m.get("type") == "image" for m in media
        ) and not images:
            warnings.append(f"{cp} 只有视频没有图片，客户端可能没有列表封面可用")

    return errors, warnings


def _check_path(label: str, raw: str, errors: List[str]) -> None:
    p = (REPO / raw).resolve()
    try:
        p.relative_to(REPO.resolve())
    except ValueError:
        errors.append(f"{label} 路径越出仓库：{raw!r}")
        return
    if not p.is_file():
        errors.append(f"{label} 路径不存在：{raw}")


def main(argv: Optional[List[str]] = None) -> int:
    ap = argparse.ArgumentParser(description="校验模型返回的 JSON schema")
    ap.add_argument("file", nargs="?", default="-", help="JSON 文件；- 表示 stdin")
    ap.add_argument("--check-paths", action="store_true", help="额外检查图片/视频/封面路径真实存在")
    ap.add_argument("--quiet", action="store_true", help="只输出错误，不输出通过提示")
    args = ap.parse_args(argv)

    try:
        text = sys.stdin.read() if args.file == "-" else Path(args.file).read_text(encoding="utf-8")
    except OSError as exc:
        print(f"[FAIL] 读不到 {args.file}：{exc}", file=sys.stderr)
        return 2
    try:
        obj = _parse_json(text)
    except json.JSONDecodeError as exc:
        print(f"[FAIL] JSON 解析失败：{exc}")
        return 1
    try:
        data = extract_payload(obj)
    except (ValueError, json.JSONDecodeError) as exc:
        print(f"[FAIL] 提取模型 JSON 失败：{exc}")
        return 1

    errors, warnings = validate_payload(data, check_paths=args.check_paths)
    for w in warnings:
        print(f"[WARN] {w}")
    if errors:
        for e in errors:
            print(f"[FAIL] {e}")
        print(f"\n不合格：{len(errors)} 项错误。")
        return 1
    if not args.quiet:
        mode = "（含路径存在性检查）" if args.check_paths else ""
        print(f"[OK] 输出符合约定 schema{mode}；warnings={len(warnings)}。")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
