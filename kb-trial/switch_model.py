#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""多平台模型切换：换 base_url + model，业务逻辑/知识库/提示词都不动。

常用：
    python3 -I switch_model.py                      # 查看当前；首次运行进入引导
    python3 -I switch_model.py --list               # 列出所有平台
    python3 -I switch_model.py deepseek             # 旧简写，仍然可用
    python3 -I switch_model.py --provider custom \\
        --set-base-url https://example.com/v1 --set-model my-model
    python3 -I switch_model.py --set-model deepseek-reasoner   # 临时覆盖当前平台
    python3 -I switch_model.py --clear-overrides    # 清掉本机临时覆盖

平台 profile 在 providers.toml；本机选择和临时覆盖写在 local.json（已 gitignore）。
API key 只从环境变量读，本脚本不接收、不保存、不打印 key。
"""

from __future__ import annotations

import argparse
import os
import sys
from pathlib import Path
from typing import Any, Dict, List, Optional

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import ai  # noqa: E402


def _profile_line(key: str, profile: Dict[str, Any], current: str, overrides: Dict[str, Any]) -> str:
    mark = "*" if key == current else " "
    name = profile.get("name") or key
    style = profile.get("api_style") or "openai"
    if style == "offline":
        detail = "不联网，模板拼接"
    else:
        base = profile.get("base_url") or "(待填 base_url)"
        model = profile.get("model") or "(待填 model)"
        key_env = profile.get("api_key_env") or ""
        detail = f"{base}  model={model}"
        if key_env:
            detail += f"  key=${key_env}"
        else:
            detail += "  无需 key"
    changed = "  [本机覆盖]" if overrides.get(key) else ""
    return f"{mark} {key:<9} {name} — {detail}{changed}"


def show_list(cfg: Dict[str, Any]) -> None:
    current = cfg["provider"]
    overrides = (cfg.get("local") or {}).get("overrides") or {}
    print(f"当前 provider：{current}")
    print("可选平台（* 为当前）：")
    for key in cfg["providers"]:
        print(_profile_line(key, _effective_profile(key, cfg), current, overrides))
    print("\n切换：python3 -I switch_model.py --provider <名字>")
    print("临时改地址/模型：--set-base-url <地址> --set-model <模型名>")


def _effective_profile(name: str, cfg: Dict[str, Any]) -> Dict[str, Any]:
    """展示用：profile + 本机覆盖 + 环境变量，不强制校验 key。"""
    profile = dict(cfg["providers"][name])
    ov = ((cfg.get("local") or {}).get("overrides") or {}).get(name) or {}
    for key in ("base_url", "model", "api_key_env"):
        if key in ov and ov[key] is not None:
            profile[key] = ov[key]
    base_env = profile.get("base_url_env")
    if base_env and os.environ.get(base_env):
        profile["base_url"] = os.environ[base_env]
    model_env = profile.get("model_env")
    if model_env and os.environ.get(model_env):
        profile["model"] = os.environ[model_env]
    return profile


def show_current(cfg: Dict[str, Any]) -> None:
    local = cfg.get("local") or {}
    name = cfg["provider"]
    profile = _effective_profile(name, cfg)
    print(f"当前 provider：{name}（{profile.get('name', name)}）")
    print(f"base_url：{profile.get('base_url') or '（未填）'}")
    print(f"model：{profile.get('model') or '（未填）'}")
    key_env = profile.get("api_key_env") or ""
    if key_env:
        state = "已设置" if os.environ.get(key_env) else "未设置"
        print(f"key 环境变量：{key_env}（{state}；脚本不读取值、不打印 key）")
    else:
        print("key：该平台无需 key")
    ov = (local.get("overrides") or {}).get(name)
    if ov:
        print(f"本机临时覆盖：{ov}")
    print("\n用 --list 看全部平台；用 --provider <名字> 切换。")


def _set_selection(name: str, cfg: Dict[str, Any], local: Dict[str, Any]) -> None:
    if name not in cfg["providers"]:
        raise ai.ProviderError(
            f"未知 provider：{name}；可选：{', '.join(cfg['providers'])}"
        )
    local["provider"] = name


def _validate_base_url(value: str) -> str:
    value = value.strip().rstrip("/")
    if not (value.startswith("http://") or value.startswith("https://")):
        raise ai.ProviderError("base_url 必须以 http:// 或 https:// 开头。")
    return value


def _prompt(text: str, default: str = "") -> str:
    hint = f"（默认 {default}）" if default else ""
    try:
        value = input(f"{text}{hint}：").strip()
    except (EOFError, KeyboardInterrupt):
        raise ai.ProviderError("已取消。") from None
    return value or default


def interactive_setup(cfg: Dict[str, Any], local: Dict[str, Any]) -> int:
    """首次使用引导：只问 baseURL / 模型名这类人话问题。"""
    print("首次使用：先选一个回答平台。知识库、提示词、输出格式都一样，只换传输层。")
    print("  1) DeepSeek 官方（推荐，需要 DEEPSEEK_API_KEY）")
    print("  2) 任意 OpenAI 兼容平台 / 中转 / 自建网关（自己填 baseURL 和模型名）")
    print("  3) Ollama 本地（需要先 ollama serve 并 pull 模型）")
    print("  4) 先不联网，用离线模板")
    choice = _prompt("请选择 1-4", "1")

    if choice == "4":
        _set_selection("offline", cfg, local)
        ai.save_local(local)
        print("已选择离线模板。随时可以运行本脚本切换。")
        return 0

    if choice == "3":
        base = _validate_base_url(
            _prompt("Ollama OpenAI 兼容地址", "http://127.0.0.1:11434/v1")
        )
        model = _prompt("模型名（ollama list 里看到的）", "qwen2.5:7b")
        local.setdefault("overrides", {})["ollama"] = {"base_url": base, "model": model}
        _set_selection("ollama", cfg, local)
        ai.save_local(local)
        print("已选择 Ollama。先确认 `ollama serve` 在跑、模型已 pull。")
        return 0

    if choice == "1":
        base = _validate_base_url(
            _prompt("DeepSeek baseURL", "https://api.deepseek.com")
        )
        model = _prompt("模型名", "deepseek-chat")
        local.setdefault("overrides", {})["deepseek"] = {"base_url": base, "model": model}
        _set_selection("deepseek", cfg, local)
        ai.save_local(local)
        if not os.environ.get("DEEPSEEK_API_KEY"):
            print("提醒：还没设置 DEEPSEEK_API_KEY。运行前在终端 export 一下（不要写进仓库）。")
        print("已选择 DeepSeek 官方。")
        return 0

    if choice == "2":
        base = _validate_base_url(
            _prompt("平台 baseURL（OpenAI 兼容，通常以 /v1 结尾）")
        )
        model = _prompt("模型名（平台文档里写的那个）")
        key_env = _prompt(
            "读 key 的环境变量名（不需要鉴权就留空）", "CUSTOM_API_KEY"
        ).strip()
        local.setdefault("overrides", {})["custom"] = {
            "base_url": base,
            "model": model,
            "api_key_env": key_env,
        }
        _set_selection("custom", cfg, local)
        ai.save_local(local)
        if key_env and not os.environ.get(key_env):
            print(f"提醒：还没设置 {key_env}。运行前 export 一下（不要写进仓库）。")
        print("已选择自定义 OpenAI 兼容平台。")
        return 0

    raise ai.ProviderError("只能选 1-4。")


def main(argv: Optional[List[str]] = None) -> int:
    ap = argparse.ArgumentParser(description="切换 kb-trial 的回答平台（只换传输层）")
    ap.add_argument("provider_name", nargs="?", help="要切换到的 provider（旧简写，如 deepseek）")
    ap.add_argument("--provider", default=None, help="要切换到的 provider 名字")
    ap.add_argument("--list", action="store_true", help="列出 providers.toml 里的全部平台")
    ap.add_argument("--show", action="store_true", help="只查看当前配置")
    ap.add_argument("--set-base-url", default=None, help="临时覆盖 baseURL（写入 local.json）")
    ap.add_argument("--set-model", default=None, help="临时覆盖模型名（写入 local.json）")
    ap.add_argument("--clear-overrides", action="store_true", help="清掉本机临时覆盖")
    ap.add_argument("--no-input", action="store_true", help="不要交互引导，只看当前状态")
    args = ap.parse_args(argv)

    try:
        cfg = ai.load_config()
        local = dict(cfg.get("local") or {})
        local.setdefault("overrides", {})

        target: Optional[str] = None
        if args.provider_name and args.provider and args.provider_name != args.provider:
            raise ai.ProviderError("位置参数和 --provider 给了两个不同的名字。")
        target = args.provider or args.provider_name

        if args.clear_overrides:
            name = target or cfg["provider"]
            local["overrides"].pop(name, None)
            ai.save_local(local)
            print(f"已清除 {name} 的本机临时覆盖。")
            if not (args.list or args.set_base_url or args.set_model):
                return 0

        if args.set_base_url or args.set_model:
            name = target or cfg["provider"]
            if name not in cfg["providers"]:
                raise ai.ProviderError(f"未知 provider：{name}")
            if cfg["providers"][name].get("api_style") == "offline":
                raise ai.ProviderError(
                    "offline 不能填 base_url/model；用 --provider custom 指定目标平台。"
                )
            ov = dict(local["overrides"].get(name) or {})
            if args.set_base_url:
                ov["base_url"] = _validate_base_url(args.set_base_url)
            if args.set_model:
                model = args.set_model.strip()
                if not model:
                    raise ai.ProviderError("--set-model 不能为空。")
                ov["model"] = model
            local["overrides"][name] = ov
            if target:
                _set_selection(name, cfg, local)
            ai.save_local(local)
            print(f"已写入 {name} 的临时覆盖（local.json，已 gitignore）：{ov}")
            cfg = ai.load_config()

        if target:
            old = cfg["provider"]
            _set_selection(target, cfg, local)
            ai.save_local(local)
            if old != target:
                print(f"已切换：{old} → {target}")

        cfg = ai.load_config()
        if args.list:
            show_list(cfg)
            return 0

        if not args.provider and not args.provider_name and not args.set_base_url and not args.set_model:
            local_exists = ai.LOCAL_PATH.exists()
            if not local_exists and not args.no_input:
                return interactive_setup(cfg, local)
            show_current(cfg)
            return 0

        show_current(cfg)
        return 0
    except ai.ProviderError as exc:
        print(f"错误：{exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
