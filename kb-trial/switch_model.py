#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""一条命令切换模型：只改 config.json 里的 provider 一处。

    python3 -I switch_model.py offline
    python3 -I switch_model.py deepseek
    python3 -I switch_model.py ollama
    python3 -I switch_model.py gateway
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import ai  # noqa: E402

VALID = ("offline", "deepseek", "ollama", "gateway")

HELP = {
    "offline": "不联网，用检索结果 + 模板拼回答；适合先验证知识库。",
    "deepseek": "调用 DeepSeek 官方/兼容 HTTP 接口；需要 export DEEPSEEK_API_KEY=sk-...",
    "ollama": "调用本机 Ollama；先确认 ollama serve 已启动，且模型已 pull。",
    "gateway": "调用项目环境里的 Anthropic 兼容网关；需要 ANTHROPIC_BASE_URL / ANTHROPIC_API_KEY。",
}


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description="切换 kb-trial 的回答模型")
    ap.add_argument("provider", nargs="?", choices=VALID, help="要切换到的 provider")
    ap.add_argument("--show", action="store_true", help="只查看当前配置")
    args = ap.parse_args(argv)

    cfg = ai.load_config()
    if args.show or not args.provider:
        print(f"当前 provider：{cfg.get('provider')}")
        print("可选：")
        for k in VALID:
            print(f"  - {k}: {HELP[k]}")
        return 0

    old = cfg.get("provider")
    cfg["provider"] = args.provider
    ai.save_config(cfg)
    print(f"已切换：{old} → {args.provider}")
    print(f"说明：{HELP[args.provider]}")
    print("只改了 config.json 的 provider 这一处；其他配置没动。")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
