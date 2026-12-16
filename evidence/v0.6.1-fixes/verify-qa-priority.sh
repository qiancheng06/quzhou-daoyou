#!/bin/bash
# P2 验证：新增专门词条压过旧泛化词条（以 techang 胡柚为例）。
set -u
B=http://127.0.0.1:8642
T='ci-sanguai-demo-0123456789abcdef'
M="X-Merchant-Token: <TECHANG_MERCHANT_TOKEN>"
echo "== 商家加新词条：胡柚怎么保存 =="
curl -s -H "X-App-Token: $T" -H "$M" -H "Content-Type: application/json" \
  -d '{"q":"胡柚怎么保存？","a":"阴凉通风处存放，避免暴晒。","k":["胡柚保存","胡柚怎么保存"]}' \
  "$B/v1/shops/techang/qa"; echo
echo "== 游客提问（应命中新词条，而非旧的泛化胡柚条目）==="
curl -s -H "X-App-Token: $T" -H "Content-Type: application/json" \
  -d '{"context":"visitor","message":"胡柚怎么保存","device_id":"qa-probe-1"}' "$B/v1/chat"; echo
