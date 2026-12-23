#!/bin/sh
# Phase 3 studio-physics 短版 soak / 基准封装（离线 MockSolver 路径）。
#
# 注意：本脚本走测试用 `MockSolver`，不含真实 ThreadFit 布料求解；仅验证专用
# 物理线程、三缓冲交接、热力图与 sleep 诊断在重复负载下的稳定性与延迟。
# 真实 FFI 路径的 soak 见 `scripts/physics-soak-real.sh`。
#
# 用法：
#   SOAK_TICKS=1800 ./scripts/physics-soak.sh
# 默认 600 tick（60Hz 下约 10 秒）。
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_BUILD_JOBS=1
exec cargo run -p studio-physics --example soak --release
