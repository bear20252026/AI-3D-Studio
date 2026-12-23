#!/usr/bin/env bash
# Phase 3 studio-physics 真实 ThreadFit FFI soak / 基准封装。
#
# 与 `physics-soak.sh`（离线 MockSolver 推演）不同，本脚本走 build.rs 编译出的
# 原生共享库，对真实轮廓资产反复 `fit_step` 并回读求解帧，采集 FPS / 零 NaN /
# 能量 / 稳定性 / 接触与自碰撞标量。结果 JSON 与日志落盘到 docs/reports/。
#
# 用法：
#   TF_SOAK_SECONDS=90 ./scripts/physics-soak-real.sh
#   TF_PROFILE=/abs/path/profile.bin TF_SOAK_TICKS=1800 ./scripts/physics-soak-real.sh
#   TF_SLEEP_STEPS=8 ./scripts/physics-soak-real.sh
#
# 阻塞语义：原生库不可用或轮廓资产缺失时，示例以非零退出码结束，JSON/日志中
# 写明实际路径与阻塞原因；不回填占位几何或假帧。
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_BUILD_JOBS=1

: "${TF_SOAK_SECONDS:=90}"
export TF_SOAK_SECONDS

OUT_DIR="docs/reports"
mkdir -p "$OUT_DIR"
JSON="$OUT_DIR/phase3-soak-real-${TF_SOAK_SECONDS}s.json"
LOG="$OUT_DIR/phase3-soak-real-${TF_SOAK_SECONDS}s.log"

echo "[physics-soak-real] TF_SOAK_SECONDS=${TF_SOAK_SECONDS} TF_PROFILE=${TF_PROFILE:-<vendored AC03 sample>}" | tee "$LOG"

# 串行编译/运行；4GB 内存下不并发 cargo。
set +e
cargo run -p studio-physics --example soak_real --release 2>>"$LOG" | tee "$JSON"
RC=${PIPESTATUS[0]:-0}
set -e

echo "[physics-soak-real] exit=${RC} json=${JSON} log=${LOG}" | tee -a "$LOG"
exit "$RC"
