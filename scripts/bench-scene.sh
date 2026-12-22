#!/usr/bin/env bash
# 可重复运行 studio-scene 加载基准（release，CARGO_BUILD_JOBS=1）。
#
# 用法:
#   scripts/bench-scene.sh [输入文件] [缓存目录] [JSON 输出]
# 默认:
#   输入     output/Lilia-Contact.humanoit
#   缓存目录 /tmp/studio-scene-bench-cache
#   JSON 输出 /tmp/studio-scene-bench.json
#
# 门限（Issue #13 Phase 1）: 冷加载 < 3000 ms，暖加载 < 500 ms，峰值 RSS < 1500 MB。
# 测量值以本机 Linux release 构建为准；不达标会在 JSON gates 中如实标注 false。

set -euo pipefail
cd "$(dirname "$0")/.."

export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_BUILD_JOBS=1

INPUT="${1:-output/Lilia-Contact.humanoit}"
CACHE_DIR="${2:-/tmp/studio-scene-bench-cache}"
JSON_OUT="${3:-/tmp/studio-scene-bench.json}"

rm -rf "$CACHE_DIR"
cargo build --release -p studio-scene
./target/release/studio-scene-bench \
    --input "$INPUT" \
    --cache-dir "$CACHE_DIR" \
    --iters 3 \
    --json-out "$JSON_OUT"
