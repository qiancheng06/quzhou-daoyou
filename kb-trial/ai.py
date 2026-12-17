#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""kb-trial AI 推断层。

职责：
1. 把软匹配 top-k 候选（含原文事实）塞进一个固定 prompt；
2. 让模型判断相关性、允许推断/换说法/组合多条；
3. 强制区分「原文事实」和「合理推断」，价格/时间/地址没有就明说；
4. 一个 provider 开关切换 DeepSeek / Ollama / 本地 Anthropic 兼容网关 / 离线模板。

不依赖任何第三方 SDK，只用 urllib，clone 下来就能跑。
"""

from __future__ import annotations

import json
import os
import re
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence

from kb import Candidate, offline_answer

ROOT = Path(__file__).resolve().parent
CONFIG_PATH = ROOT / "config.json"
PROMPT_PATH = ROOT / "prompts" / "guide_answer.md"

DEFAULT_CONFIG: Dict[str, Any] = {
    "provider": "offline",
    "top_k": 6,
    "deepseek": {
        "base_url": "https://api.deepseek.com",
        "model": "deepseek-chat",
        "api_key_env": "DEEPSEEK_API_KEY",
        "timeout_sec": 60,
    },
    "ollama": {
        "base_url": "http://127.0.0.1:11434",
        "model": "qwen2.5:7b",
        "timeout_sec": 120,
    },
    "gateway": {
        "base_url_env": "ANTHROPIC_BASE_URL",
        "api_key_env": "ANTHROPIC_API_KEY",
        "model_env": "ANTHROPIC_MODEL",
        "model": "deepseek-v4.1-flash",
        "timeout_sec": 90,
    },
}


def load_config(path: Optional[Path] = None) -> Dict[str, Any]:
    p = Path(path) if path else CONFIG_PATH
    cfg = json.loads(json.dumps(DEFAULT_CONFIG))  # deep copy
    if p.exists():
        user = json.loads(p.read_text(encoding="utf-8"))
        for k, v in user.items():
            if isinstance(v, dict) and isinstance(cfg.get(k), dict):
                cfg[k].update(v)
            else:
                cfg[k] = v
    return cfg


def save_config(cfg: Dict[str, Any], path: Optional[Path] = None) -> None:
    p = Path(path) if path else CONFIG_PATH
    p.write_text(json.dumps(cfg, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


# ---------------------------------------------------------------------------
# Prompt
# ---------------------------------------------------------------------------
def load_prompt() -> str:
    return PROMPT_PATH.read_text(encoding="utf-8")


def split_prompt(text: str) -> tuple[str, str]:
    """模板用 ---SYSTEM--- / ---USER--- 分隔。"""
    if "---USER---" in text:
        system_part, user_part = text.split("---USER---", 1)
    else:
        system_part, user_part = text, "{question}\n{candidates}"
    system = system_part.replace("---SYSTEM---", "").strip()
    return system, user_part.strip()


def candidate_payload(c: Candidate, body_limit: int = 1400) -> Dict[str, Any]:
    e = c.entry
    body = e.body.strip()
    if len(body) > body_limit:
        body = body[:body_limit] + "……（正文已截断）"
    return {
        "id": e.eid,
        "title": e.title,
        "type": e.typ,
        "subtype": e.subtype,
        "area": e.area,
        "tags": e.tags,
        "price": e.price,
        "hours": e.hours,
        "images": e.images,
        "media": e.media,
        "summary": e.summary,
        "verified": e.verified,
        "body": body,
        "retrieval_score": round(c.score, 3),
        "retrieval_reasons": c.reasons,
    }


def build_prompt(question: str, candidates: Sequence[Candidate], top_k: int = 6) -> tuple[str, str]:
    system, user_tpl = split_prompt(load_prompt())
    payload = [candidate_payload(c) for c in candidates[:top_k]]
    candidate_json = json.dumps(payload, ensure_ascii=False, indent=2)
    user = user_tpl.replace("{question}", question).replace("{candidates}", candidate_json)
    return system, user


# ---------------------------------------------------------------------------
# Provider 调用
# ---------------------------------------------------------------------------
def _post_json(url: str, headers: Dict[str, str], payload: Dict[str, Any], timeout: int) -> Dict[str, Any]:
    req = urllib.request.Request(
        url,
        data=json.dumps(payload, ensure_ascii=False).encode("utf-8"),
        headers={"Content-Type": "application/json", **headers},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        raw = resp.read().decode("utf-8", "replace")
    return json.loads(raw)


def _openai_chat(base_url: str, api_key: str, model: str, system: str, user: str, timeout: int) -> str:
    base = base_url.rstrip("/")
    if base.endswith("/v1"):
        url = base + "/chat/completions"
    else:
        url = base + "/chat/completions"
    payload = {
        "model": model,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user},
        ],
        "temperature": 0.3,
        "max_tokens": 1600,
        "response_format": {"type": "json_object"},
    }
    data = _post_json(url, {"Authorization": f"Bearer {api_key}"}, payload, timeout)
    return data["choices"][0]["message"]["content"]


def _ollama_chat(base_url: str, model: str, system: str, user: str, timeout: int) -> str:
    url = base_url.rstrip("/") + "/api/chat"
    payload = {
        "model": model,
        "stream": False,
        "format": "json",
        "options": {"temperature": 0.3},
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user},
        ],
    }
    data = _post_json(url, {}, payload, timeout)
    return data["message"]["content"]


def _anthropic_url(base_url: str) -> str:
    base = base_url.rstrip("/")
    if base.endswith("/v1"):
        return base + "/messages"
    return base + "/v1/messages"


def _anthropic_chat(base_url: str, api_key: str, model: str, system: str, user: str, timeout: int) -> str:
    payload = {
        "model": model,
        "max_tokens": 1600,
        "temperature": 0.3,
        "system": system,
        "messages": [{"role": "user", "content": user}],
    }
    headers = {
        "x-api-key": api_key,
        "anthropic-version": "2023-06-01",
    }
    data = _post_json(_anthropic_url(base_url), headers, payload, timeout)
    texts = [b.get("text", "") for b in data.get("content", []) if b.get("type") == "text"]
    if not texts:
        raise RuntimeError("网关返回里没有 text block")
    return "\n".join(texts)


def call_model(system: str, user: str, provider: str, cfg: Dict[str, Any]) -> str:
    provider = (provider or cfg.get("provider") or "offline").lower()
    if provider == "deepseek":
        c = cfg["deepseek"]
        key = os.environ.get(c.get("api_key_env", "DEEPSEEK_API_KEY"), "")
        if not key:
            raise RuntimeError(
                f"没有找到 {c.get('api_key_env', 'DEEPSEEK_API_KEY')}。"
                f"先 export {c.get('api_key_env', 'DEEPSEEK_API_KEY')}=sk-... 再试。"
            )
        base = os.environ.get("DEEPSEEK_BASE_URL", c["base_url"])
        model = os.environ.get("DEEPSEEK_MODEL", c["model"])
        return _openai_chat(base, key, model, system, user, int(c.get("timeout_sec", 60)))
    if provider == "ollama":
        c = cfg["ollama"]
        base = os.environ.get("OLLAMA_BASE_URL", c["base_url"])
        model = os.environ.get("OLLAMA_MODEL", c["model"])
        return _ollama_chat(base, model, system, user, int(c.get("timeout_sec", 120)))
    if provider == "gateway":
        c = cfg["gateway"]
        base = os.environ.get(c.get("base_url_env", "ANTHROPIC_BASE_URL"), "")
        key = os.environ.get(c.get("api_key_env", "ANTHROPIC_API_KEY"), "")
        model = os.environ.get(c.get("model_env", "ANTHROPIC_MODEL"), c.get("model", "deepseek-v4.1-flash"))
        if not base or not key:
            raise RuntimeError(
                f"网关需要环境变量 {c.get('base_url_env')} 和 {c.get('api_key_env')}。"
            )
        return _anthropic_chat(base, key, model, system, user, int(c.get("timeout_sec", 90)))
    if provider == "offline":
        raise RuntimeError("offline 模式不调用模型")
    raise RuntimeError(f"未知 provider: {provider}（可选 offline/deepseek/ollama/gateway）")


# ---------------------------------------------------------------------------
# 解析 & 兜底
# ---------------------------------------------------------------------------
def parse_model_json(text: str) -> Dict[str, Any]:
    s = (text or "").strip()
    s = re.sub(r"^```(?:json)?\s*", "", s, flags=re.I)
    s = re.sub(r"\s*```$", "", s)
    try:
        data = json.loads(s)
    except Exception:
        start, end = s.find("{"), s.rfind("}")
        if start < 0 or end <= start:
            raise ValueError("模型没有返回 JSON")
        data = json.loads(s[start : end + 1])
    if not isinstance(data, dict):
        raise ValueError("模型返回的不是 JSON 对象")
    out = {
        "answer": str(data.get("answer", "")).strip(),
        "facts": data.get("facts", []) or [],
        "inferences": data.get("inferences", []) or [],
        "missing": data.get("missing", []) or [],
        "used_entries": data.get("used_entries", []) or [],
        "confidence": str(data.get("confidence", "medium")),
    }
    if not out["answer"]:
        raise ValueError("模型 JSON 里 answer 为空")
    # 轻量清洗，保证渲染不炸
    for key in ("facts", "inferences"):
        cleaned = []
        for item in out[key]:
            if isinstance(item, dict):
                cleaned.append({str(k): str(v) for k, v in item.items()})
            else:
                cleaned.append({"claim": str(item)})
        out[key] = cleaned
    out["missing"] = [str(x) for x in out["missing"]]
    out["used_entries"] = [str(x) for x in out["used_entries"]]
    return out


def answer(
    question: str,
    candidates: Sequence[Candidate],
    cfg: Optional[Dict[str, Any]] = None,
    provider: Optional[str] = None,
) -> Dict[str, Any]:
    cfg = cfg or load_config()
    provider = (provider or cfg.get("provider") or "offline").lower()
    system, user = build_prompt(question, candidates, int(cfg.get("top_k", 6)))

    if provider == "offline":
        result = offline_answer(question, candidates)
        result["provider"] = "offline"
        result["model"] = "template"
        result["prompt_system"] = system
        result["prompt_user"] = user
        return result

    try:
        raw = call_model(system, user, provider, cfg)
        result = parse_model_json(raw)
        result["mode"] = "model"
        result["provider"] = provider
        result["model"] = _model_name(provider, cfg)
        result["raw"] = raw
        result["offline"] = False
        result["prompt_system"] = system
        result["prompt_user"] = user
        return result
    except Exception as exc:  # 真实调用失败时明确回退，绝不冒充模型
        result = offline_answer(question, candidates)
        result["provider"] = provider
        result["model"] = _model_name(provider, cfg)
        result["model_error"] = f"{type(exc).__name__}: {exc}"
        result["prompt_system"] = system
        result["prompt_user"] = user
        return result


def _model_name(provider: str, cfg: Dict[str, Any]) -> str:
    if provider == "deepseek":
        return os.environ.get("DEEPSEEK_MODEL", cfg["deepseek"].get("model", "deepseek-chat"))
    if provider == "ollama":
        return os.environ.get("OLLAMA_MODEL", cfg["ollama"].get("model", "qwen2.5:7b"))
    if provider == "gateway":
        return os.environ.get("ANTHROPIC_MODEL", cfg["gateway"].get("model", "deepseek-v4.1-flash"))
    return "template"


# ---------------------------------------------------------------------------
# 渲染
# ---------------------------------------------------------------------------
def render_result(result: Dict[str, Any], candidates: Sequence[Candidate]) -> str:
    lines: List[str] = []
    lines.append("【回答】")
    lines.append(result.get("answer", "").strip())
    lines.append("")

    facts = result.get("facts") or []
    if facts:
        lines.append("【原文事实】（来自知识库明确写出的内容）")
        for f in facts:
            claim = f.get("claim", "")
            src = f.get("source") or f.get("entry") or "知识库"
            lines.append(f"- {claim}（来源：{src}）")
        lines.append("")

    infs = result.get("inferences") or []
    if infs:
        lines.append("【合理推断】（不是原文事实，但能由标签/正文推出来）")
        for f in infs:
            claim = f.get("claim", "")
            basis = f.get("basis", "")
            if basis:
                lines.append(f"- {claim}（依据：{basis}）")
            else:
                lines.append(f"- {claim}")
        lines.append("")

    missing = result.get("missing") or []
    if missing:
        lines.append("【资料里没写的】")
        lines.append("- " + "、".join(missing) + "；没有就不编，以官方/店家当天公告为准。")
        lines.append("")

    used = result.get("used_entries") or []
    if used:
        by_id = {c.entry.eid: c.entry.title for c in candidates}
        names = [by_id.get(x, x) for x in used]
        lines.append("【本次用到的条目】")
        lines.append("- " + "、".join(names))
        lines.append("")

    mode = result.get("mode", "offline-template")
    if mode == "model":
        lines.append(f"【模式】真实模型调用：{result.get('provider')} / {result.get('model')}")
    else:
        lines.append("【模式】离线模板拼接（非模型生成）")
        if result.get("model_error"):
            lines.append(f"【模型调用失败】{result['model_error']}")
    return "\n".join(lines).rstrip() + "\n"


def candidate_table(candidates: Sequence[Candidate]) -> str:
    lines = ["| # | 分数 | 条目 | 类型 | 命中理由 |", "|---:|---:|---|---|---|"]
    for i, c in enumerate(candidates, 1):
        reason = "；".join(c.reasons[:4]).replace("|", "\\|")
        lines.append(f"| {i} | {c.score:.3f} | {c.entry.title} (`{c.entry.eid}`) | {c.entry.typ} | {reason} |")
    return "\n".join(lines)
