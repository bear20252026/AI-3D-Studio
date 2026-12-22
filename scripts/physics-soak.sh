#!/bin/sh
# Phase 3 studio-physics 短版 soak / 基准封装。
# 用法：
#   SOAK_TICKS=1800 ./scripts/physics-soak.sh
# 默认 600 tick（60Hz 下约 10 秒）；MockSolver 路径，不含真实 ThreadFit 求解。
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_BUILD_JOBS=1
exec cargo run -p studio-physics --example soak --release
