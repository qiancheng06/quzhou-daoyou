#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""kb-trial AI 推断层（多平台可切换）。

职责：
1. 把软匹配 top-k 候选（含原文事实）塞进一个固定 prompt；
2. 让模型判断相关性、允许推断/换说法/组合多条；
3. 强制区分「原文事实」和「合理推断」，价格/时间/地址没有就明说；
4. 传输层统一：任何 OpenAI 兼容平台（DeepSeek / OpenAI / Ollama / 中转 / 自建）
   都只靠 providers.toml 里的 base_url + model + api_key_env 决定；
   人设、提示词、检索、输出格式全部与平台无关。

配置：
    providers.toml  多平台 profile（随仓库提交）
    local.json      本机当前选择 + 临时覆盖（已 gitignore）
    DEEPSEEK_API_KEY 等  只从环境变量读 key，绝不写进仓库

不依赖任何第三方 SDK，只用标准库，clone 下来就能跑。
"""

from __future__ import annotations

import json
import os
import re
import time
import tomllib
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence, Tuple

from kb import Candidate, offline_answer

ROOT = Path(__file__).resolve().parent
PROVIDERS_PATH = ROOT / "providers.toml"
LOCAL_PATH = ROOT / "local.json"
PROMPT_PATH = ROOT / "prompts" / "guide_answer.md"

DEFAULT_TOP_K = 6
DEFAULT_TIMEOUT_SEC = 60
SUPPORTED_STYLES = ("openai", "anthropic", "offline")


class ProviderError(RuntimeError):
    """配置/调用失败；消息里绝不带 API key。"""


class ProviderHTTPError(ProviderError):
    def __init__(self, status: int, body: str):
        self.status = status
        self.body = body
        super().__init__(f"HTTP {status}: {body[:500]}")


# ---------------------------------------------------------------------------
# 配置：providers.toml + local.json
# ---------------------------------------------------------------------------
def load_provider_registry(path: Optional[Path] = None) -> Dict[str, Any]:
    p = Path(path) if path else PROVIDERS_PATH
    if not p.exists():
        raise ProviderError(f"没有找到 {p.name}；它是多平台配置入口，不能删。")
    try:
        with p.open("rb") as fh:
            data = tomllib.load(fh)
    except tomllib.TOMLDecodeError as exc:
        raise ProviderError(f"{p.name} 格式错误：{exc}") from exc
    profiles = data.get("providers")
    if not isinstance(profiles, dict) or not profiles:
        raise ProviderError(f"{p.name} 里没有任何 [providers.xxx] 配置。")
    data["profiles"] = profiles
    return data


def load_local(path: Optional[Path] = None) -> Dict[str, Any]:
    """本机状态：当前 provider + 每套 profile 的临时覆盖。

    返回 {"provider": str|None, "overrides": {profile: {...}}}
    """
    p = Path(path) if path else LOCAL_PATH
    if not p.exists():
        return {"provider": None, "overrides": {}}
    try:
        data = json.loads(p.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise ProviderError(f"{p.name} 读不出来：{exc}") from exc
    if not isinstance(data, dict):
        raise ProviderError(f"{p.name} 应该是一个 JSON 对象。")
    overrides = data.get("overrides")
    if not isinstance(overrides, dict):
        overrides = {}
    provider = data.get("provider")
    return {
        "provider": provider if isinstance(provider, str) and provider else None,
        "overrides": {str(k): v for k, v in overrides.items() if isinstance(v, dict)},
    }


def save_local(state: Dict[str, Any], path: Optional[Path] = None) -> None:
    p = Path(path) if path else LOCAL_PATH
    clean = {
        "provider": state.get("provider"),
        "overrides": state.get("overrides") or {},
    }
    p.write_text(json.dumps(clean, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def load_config(
    providers_path: Optional[Path] = None,
    local_path: Optional[Path] = None,
) -> Dict[str, Any]:
    registry = load_provider_registry(providers_path)
    local = load_local(local_path)
    profiles = registry["profiles"]
    selected = local.get("provider") or registry.get("default") or "offline"
    if selected not in profiles:
        selected = registry.get("default") if registry.get("default") in profiles else "offline"
    return {
        "provider": selected,
        "top_k": int(registry.get("top_k", DEFAULT_TOP_K)),
        "providers": profiles,
        "local": local,
        "default": registry.get("default", "offline"),
    }


def resolve_provider(
    name: str,
    cfg: Dict[str, Any],
    env: Optional[Dict[str, str]] = None,
) -> Dict[str, Any]:
    """把 profile + local 覆盖 + 环境变量合并成一次调用用的最终配置。

    优先级（高 → 低）：进程环境变量 > local.json 临时覆盖 > providers.toml。
    这样 CI/临时测试可以只 export 变量，不动任何文件。
    """
    env = os.environ if env is None else env
    profiles = cfg.get("providers") or {}
    if name not in profiles:
        raise ProviderError(
            f"未知 provider：{name}；可选：{', '.join(sorted(profiles)) or '无'}"
        )
    profile = dict(profiles[name])
    profile["key"] = name

    overrides = ((cfg.get("local") or {}).get("overrides") or {}).get(name) or {}
    for key in ("base_url", "model", "api_key_env", "temperature", "timeout_sec", "max_tokens"):
        if key in overrides and overrides[key] is not None:
            profile[key] = overrides[key]

    base_env = profile.get("base_url_env")
    if base_env and env.get(base_env):
        profile["base_url"] = env[base_env]
    model_env = profile.get("model_env")
    if model_env and env.get(model_env):
        profile["model"] = env[model_env]

    profile["api_style"] = str(profile.get("api_style") or "openai").lower()
    if profile["api_style"] not in SUPPORTED_STYLES:
        raise ProviderError(
            f"{name} 的 api_style={profile['api_style']} 不支持；"
            f"可选：{' / '.join(SUPPORTED_STYLES)}"
        )
    profile["base_url"] = str(profile.get("base_url") or "").strip()
    profile["model"] = str(profile.get("model") or "").strip()
    profile["api_key_env"] = str(profile.get("api_key_env") or "")
    profile["api_key"] = env.get(profile["api_key_env"], "") if profile["api_key_env"] else ""

    if profile["api_style"] != "offline":
        if not profile["base_url"]:
            raise ProviderError(
                f"{name} 没有 base_url。用 switch_model.py --set-base-url <地址> 填，"
                "或改 providers.toml。"
            )
        if not profile["model"]:
            raise ProviderError(
                f"{name} 没有 model。用 switch_model.py --set-model <模型名> 填，"
                "或改 providers.toml。"
            )
        wants_key = bool(profile.get("requires_key", True)) and bool(profile["api_key_env"])
        if wants_key and not profile["api_key"]:
            raise ProviderError(
                f"没有读到环境变量 {profile['api_key_env']}。"
                f"先 export {profile['api_key_env']}=... 再试；key 不要写进仓库。"
            )
    return profile


# ---------------------------------------------------------------------------
# Prompt
# ---------------------------------------------------------------------------
def load_prompt() -> str:
    return PROMPT_PATH.read_text(encoding="utf-8")


def split_prompt(text: str) -> Tuple[str, str]:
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


def build_prompt(question: str, candidates: Sequence[Candidate], top_k: int = 6) -> Tuple[str, str]:
    system, user_tpl = split_prompt(load_prompt())
    payload = [candidate_payload(c) for c in candidates[:top_k]]
    candidate_json = json.dumps(payload, ensure_ascii=False, indent=2)
    user = user_tpl.replace("{question}", question).replace("{candidates}", candidate_json)
    return system, user


# ---------------------------------------------------------------------------
# HTTP：统一 OpenAI 兼容层 + 旧 Anthropic 网关
# ---------------------------------------------------------------------------
def _openai_url(base_url: str) -> str:
    base = base_url.rstrip("/")
    if base.endswith("/chat/completions"):
        return base
    if base.endswith("/v1"):
        return base + "/chat/completions"
    return base + "/v1/chat/completions"


def _anthropic_url(base_url: str) -> str:
    base = base_url.rstrip("/")
    if base.endswith("/v1"):
        return base + "/messages"
    return base + "/v1/messages"


def _request_json(
    url: str,
    headers: Dict[str, str],
    payload: Dict[str, Any],
    timeout: int,
) -> Tuple[Dict[str, Any], int, int]:
    """返回 (json, status, elapsed_ms)。错误消息里绝不回显请求头。"""
    req = urllib.request.Request(
        url,
        data=json.dumps(payload, ensure_ascii=False).encode("utf-8"),
        headers={"Content-Type": "application/json", **headers},
        method="POST",
    )
    start = time.monotonic()
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            status = resp.status
            raw = resp.read().decode("utf-8", "replace")
    except urllib.error.HTTPError as exc:
        body = exc.read().decode("utf-8", "replace")
        raise ProviderHTTPError(exc.code, body) from None
    except urllib.error.URLError as exc:
        raise ProviderError(f"连不上 {url}：{exc.reason}") from None
    except TimeoutError:
        raise ProviderError(f"请求 {url} 超时（{timeout}s）") from None
    elapsed_ms = int((time.monotonic() - start) * 1000)
    try:
        data = json.loads(raw)
    except json.JSONDecodeError:
        raise ProviderError(f"平台返回的不是 JSON：{raw[:300]}") from None
    if not isinstance(data, dict):
        raise ProviderError("平台返回的 JSON 不是对象。")
    return data, status, elapsed_ms


def _openai_chat(
    profile: Dict[str, Any],
    system: str,
    user: str,
    timeout: int,
) -> Tuple[str, Dict[str, Any]]:
    headers: Dict[str, str] = {}
    if profile.get("api_key"):
        headers["Authorization"] = f"Bearer {profile['api_key']}"
    payload: Dict[str, Any] = {
        "model": profile["model"],
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user},
        ],
        "temperature": float(profile.get("temperature", 0.3)),
        "max_tokens": int(profile.get("max_tokens", 1600)),
    }
    want_json = bool(profile.get("json_mode", True))
    if want_json:
        payload["response_format"] = {"type": "json_object"}

    url = _openai_url(profile["base_url"])
    dropped_json_mode = False
    try:
        data, status, elapsed_ms = _request_json(url, headers, payload, timeout)
    except ProviderHTTPError as exc:
        # 个别中转不认 response_format；只在这种情况下摘掉重试一次。
        if want_json and exc.status == 400 and "response_format" in exc.body:
            payload.pop("response_format", None)
            data, status, elapsed_ms = _request_json(url, headers, payload, timeout)
            dropped_json_mode = True
        else:
            raise

    try:
        content = data["choices"][0]["message"]["content"]
    except (KeyError, IndexError, TypeError):
        raise ProviderError(f"平台返回里没有 choices[0].message.content：{str(data)[:300]}") from None
    if isinstance(content, list):  # 少数平台的 content 是分段数组
        content = "".join(
            str(part.get("text", "")) if isinstance(part, dict) else str(part)
            for part in content
        )
    if not isinstance(content, str) or not content.strip():
        raise ProviderError("平台返回了空内容。")
    meta = {
        "http_status": status,
        "elapsed_ms": elapsed_ms,
        "api_model": data.get("model") or profile["model"],
        "usage": data.get("usage"),
    }
    if dropped_json_mode:
        meta["note"] = "平台不支持 response_format，已自动去掉后重试"
    return content, meta


def _anthropic_chat(
    profile: Dict[str, Any],
    system: str,
    user: str,
    timeout: int,
) -> Tuple[str, Dict[str, Any]]:
    payload = {
        "model": profile["model"],
        "max_tokens": int(profile.get("max_tokens", 1600)),
        "temperature": float(profile.get("temperature", 0.3)),
        "system": system,
        "messages": [{"role": "user", "content": user}],
    }
    headers = {
        "x-api-key": profile.get("api_key", ""),
        "anthropic-version": "2023-06-01",
    }
    data, status, elapsed_ms = _request_json(
        _anthropic_url(profile["base_url"]), headers, payload, timeout
    )
    texts = [b.get("text", "") for b in data.get("content", []) if b.get("type") == "text"]
    if not texts:
        raise ProviderError("网关返回里没有 text block。")
    meta = {
        "http_status": status,
        "elapsed_ms": elapsed_ms,
        "api_model": data.get("model") or profile["model"],
        "usage": data.get("usage"),
    }
    return "\n".join(texts), meta


def call_model(
    system: str,
    user: str,
    provider: str,
    cfg: Dict[str, Any],
) -> Tuple[str, Dict[str, Any]]:
    profile = resolve_provider(provider, cfg)
    style = profile["api_style"]
    timeout = int(profile.get("timeout_sec", DEFAULT_TIMEOUT_SEC))
    if style == "offline":
        raise ProviderError("offline 模式不调用模型")
    if style == "openai":
        return _openai_chat(profile, system, user, timeout)
    if style == "anthropic":
        return _anthropic_chat(profile, system, user, timeout)
    raise ProviderError(f"未知 api_style：{style}")


# ---------------------------------------------------------------------------
# 解析 & 兜底
# ---------------------------------------------------------------------------
def _clean_cards(raw_cards: Any) -> List[Dict[str, Any]]:
    """保留模型给的卡片字段（供渲染/校验），只做最小类型收敛，不偷偷补值。"""
    cards: List[Dict[str, Any]] = []
    if not isinstance(raw_cards, list):
        return cards
    for item in raw_cards:
        if not isinstance(item, dict):
            continue
        images = item.get("images")
        if not isinstance(images, list):
            images = []
        media = item.get("media")
        if not isinstance(media, list):
            media = []
        cards.append(
            {
                "id": str(item.get("id", "")),
                "title": str(item.get("title", "")),
                "type": str(item.get("type", "")),
                "area": str(item.get("area", "")),
                "summary": str(item.get("summary", "")),
                "price": str(item.get("price", "")),
                "hours": str(item.get("hours", "")),
                "images": [str(x) for x in images if str(x).strip()],
                "media": [
                    {
                        "type": str(m.get("type", "")),
                        "path": str(m.get("path", "")),
                        "poster": str(m.get("poster", "")),
                        "caption": str(m.get("caption", "")),
                        "role": str(m.get("role", "")),
                    }
                    for m in media
                    if isinstance(m, dict)
                ],
            }
        )
    return cards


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
        "cards": _clean_cards(data.get("cards", [])),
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
    system, user = build_prompt(question, candidates, int(cfg.get("top_k", DEFAULT_TOP_K)))

    if provider == "offline":
        result = offline_answer(question, candidates)
        result["provider"] = "offline"
        result["model"] = "template"
        result["prompt_system"] = system
        result["prompt_user"] = user
        return result

    try:
        raw, meta = call_model(system, user, provider, cfg)
        result = parse_model_json(raw)
        result["mode"] = "model"
        result["provider"] = provider
        result["provider_name"] = (cfg.get("providers") or {}).get(provider, {}).get("name", provider)
        result["model"] = meta.get("api_model") or _model_name(provider, cfg)
        result["raw"] = raw
        result["offline"] = False
        result["prompt_system"] = system
        result["prompt_user"] = user
        result["elapsed_ms"] = meta.get("elapsed_ms")
        result["http_status"] = meta.get("http_status")
        result["usage"] = meta.get("usage")
        if meta.get("note"):
            result["note"] = meta["note"]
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
    try:
        return str(resolve_provider(provider, cfg).get("model") or provider)
    except ProviderError:
        return provider


# ---------------------------------------------------------------------------
# 渲染
# ---------------------------------------------------------------------------
def _card_media_line(card: Dict[str, Any]) -> str:
    bits: List[str] = []
    images = card.get("images") or []
    media = card.get("media") or []
    if images:
        bits.append(f"图片 {len(images)} 张")
    if media:
        n_img = sum(1 for m in media if m.get("type") == "image")
        n_vid = sum(1 for m in media if m.get("type") == "video")
        parts = []
        if n_img:
            parts.append(f"{n_img} 图")
        if n_vid:
            parts.append(f"{n_vid} 视频")
        bits.append("素材 " + "+".join(parts))
    return "、".join(bits)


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

    cards = result.get("cards") or []
    if cards:
        lines.append("【推荐卡片】")
        for card in cards:
            title = card.get("title") or card.get("id") or "未命名"
            head = f"- {title}"
            if card.get("type"):
                head += f"（{card['type']}）"
            if card.get("area"):
                head += f"，{card['area']}"
            extra = _card_media_line(card)
            if extra:
                head += f"；{extra}"
            lines.append(head)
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
        if result.get("http_status"):
            lines.append(f"【HTTP】{result['http_status']} / {result.get('elapsed_ms', '?')} ms")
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
