#!/bin/bash
# P1 验证：客服口令——首开横幅 + 管理员重置接口。
# 前置：CI 产物 sanguai-server；SANXIAOYAO_ADMIN_PASSWORD 已设或后台改过密。
set -u
B=http://127.0.0.1:8642
T='ci-sanguai-demo-0123456789abcdef'
echo "== 1. 首开控制台横幅（含 kefu / 随机口令）=="
grep -A7 '首次启动：客服登录信息' server.log | head -9
echo "== 2. 管理员重置客服口令（立即生效）=="
ADMIN_TOKEN=$(curl -s -H "Content-Type: application/json" -H "X-App-Token: $T" \
  -d '{"username":"admin","password":"<ADMIN_PWD>"}' "$B/v1/admin/login" | python3 -c 'import json,sys;print(json.load(sys.stdin)["token"])')
curl -s -X POST -H "X-Admin-Token: $ADMIN_TOKEN" -H "X-App-Token: $T" \
  -H "Content-Type: application/json" -d '{}' "$B/v1/admin/support-password"; echo
echo "== 3. 用返回的新口令登录客服 =="
# NEW_PWD 填上一步响应里的 new_password
curl -s -H "Content-Type: application/json" -H "X-App-Token: $T" \
  -d '{"username":"kefu","password":"<NEW_PWD>"}' "$B/v1/support/login"; echo
