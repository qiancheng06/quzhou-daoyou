#!/bin/bash
# P0 验证：服务端首开播种 token = 三端内置演示 token（开箱即连）。
# 前置：CI 产物解包后的 server 目录（sanguai-server 可执行）。
set -u
B=http://127.0.0.1:8642
T='ci-sanguai-demo-0123456789abcdef'
echo "== 1. 空库首开（无 SANXIAOYAO_APP_TOKEN）后，用三端内置 token 探活 =="
curl -s -H "X-App-Token: $T" "$B/v1/ping"; echo
echo "== 2. 启动日志里的 token 来源行 =="
grep -o '应用 token 已就绪（来源：[^；]*' server.log | head -1
echo "== 3. 管理员改 token 后旧 token 失效、新 token 生效（保底不被破坏）=="
#（后台总览页改 token → curl 验证 401/200 —— GUI 操作，手工步骤）
