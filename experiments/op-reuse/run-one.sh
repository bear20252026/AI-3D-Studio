#!/usr/bin/env bash
# M1-10 单包实验：tree / build(first) / build(incremental) / test / artifacts。
# 用法: bash run-one.sh <pkg>
# 与 run-upstream-experiments.sh 同一证据目录布局；便于在受限环境里逐包重跑。
set -u

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
UPSTREAM="${UPSTREAM_DIR:-$REPO_ROOT/../upstream/op-studio}"
EV="$REPO_ROOT/experiments/op-reuse/evidence/packages"
pkg="${1:?pkg required}"

export PATH="$HOME/.cargo/bin:$PATH"
export RUSTUP_TOOLCHAIN=stable
export CARGO_BUILD_JOBS=1
export CARGO_TERM_COLOR=never

cd "$UPSTREAM" || exit 2
out="$EV/$pkg"
mkdir -p "$out"

echo "==================== $pkg ====================" | tee "$out/summary.txt"

# 1. 依赖树（normal）
: > "$out/tree.txt"
cargo tree --locked -p "$pkg" -e normal > "$out/tree.txt" 2>"$out/tree.err"
tree_exit=$?
total_nodes=$(grep -cE '^(│?[ ]*[├└]── |[a-zA-Z0-9])' "$out/tree.txt" || true)
direct=$(grep -cE '^[├└]── ' "$out/tree.txt" || true)
{
  echo "tree_exit=$tree_exit"
  echo "total_normal_nodes=$total_nodes"
  echo "direct_deps=$direct"
  echo "--- direct dep names ---"
  grep -E '^[├└]── ' "$out/tree.txt" | sed -E 's/^[├└]── //'
  echo "--- notable heavy deps ---"
  grep -E 'wgpu|naga|ash|reqwest|tokio|rquickjs|wayland|objc|skia|krilla|ring|aws-lc|openssl|git2|image|zbus|accesskit|parley|skrifa|wgpu-hal|gpu' "$out/tree.txt" | sort -u
} > "$out/tree-summary.txt" 2>&1
echo "tree exit=$tree_exit direct=$direct total=$total_nodes" | tee -a "$out/summary.txt"

# 2. 首次构建
t0=$(date +%s.%N)
cargo build --locked -p "$pkg" > "$out/build-first.log" 2>&1
build_first_exit=$?
t1=$(date +%s.%N)
first_secs=$(awk -v a="$t1" -v b="$t0" 'BEGIN{printf "%.2f", a-b}')
{ echo "build_first_exit=$build_first_exit"; echo "build_first_wall_secs=$first_secs"; } > "$out/build-first.meta"
echo "build-first exit=$build_first_exit ${first_secs}s" | tee -a "$out/summary.txt"

# 3. 增量构建
t0=$(date +%s.%N)
cargo build --locked -p "$pkg" > "$out/build-incremental.log" 2>&1
build_inc_exit=$?
t1=$(date +%s.%N)
inc_secs=$(awk -v a="$t1" -v b="$t0" 'BEGIN{printf "%.2f", a-b}')
{ echo "build_incremental_exit=$build_inc_exit"; echo "build_incremental_wall_secs=$inc_secs"; } > "$out/build-incremental.meta"
echo "build-incremental exit=$build_inc_exit ${inc_secs}s" | tee -a "$out/summary.txt"

# 4. 测试
cargo test --locked -p "$pkg" > "$out/test.log" 2>&1
test_exit=$?
pass=$(grep -E 'test result: ok' "$out/test.log" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+' | awk '{s+=$1} END{print s+0}')
fail=$(grep -E 'test result:' "$out/test.log" | grep -oE '[0-9]+ failed' | grep -oE '[0-9]+' | awk '{s+=$1} END{print s+0}')
{ echo "test_exit=$test_exit"; echo "tests_passed=$pass"; echo "tests_failed=$fail"; } > "$out/test.meta"
echo "test exit=$test_exit passed=$pass failed=$fail" | tee -a "$out/summary.txt"

# 5. 产物
: > "$out/artifacts.txt"
{
  echo "## root rlib / bin"
  find target/debug -maxdepth 1 -name '*.rlib' -printf '%s\t%p\n' 2>/dev/null | sort -nr
  find target/debug -maxdepth 1 -type f -executable -printf '%s\t%p\n' 2>/dev/null | sort -nr
  echo "## target/debug total"
  du -sh target/debug 2>/dev/null
} >> "$out/artifacts.txt" 2>&1

echo "DONE $pkg"
