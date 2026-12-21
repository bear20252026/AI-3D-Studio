#!/usr/bin/env bash
# M1-10 (Issue #10) · 上游 OP Studio 六包逐包依赖 / 构建 / 测试实验驱动脚本。
#
# 在仓库外的上游检出目录运行（默认 ../../upstream/op-studio，相对本仓库 worktree）。
# 只写本实验目录 evidence/ 下的日志；不修改上游源码、不修改主工作区。
#
# 环境约束（见 docs/reports/m1-op-reuse.md 环境节）：
#   - 覆盖上游 rust-toolchain.toml 声明的 1.94，使用系统 stable 1.100.1
#     （RUSTUP_TOOLCHAIN=stable）；差异在报告中如实说明。
#   - CARGO_BUILD_JOBS=1，2 CPU / 约 3.9 GiB 内存，避免 OOM。
#
# 每包记录：
#   tree.txt          `cargo tree --locked -e normal` 全量输出
#   tree-summary.txt  直接依赖数 / 总节点数 / 重量级依赖摘录
#   build-first.log   首次构建输出 + 退出码 + 墙钟耗时
#   build-incremental.log  二次（增量）构建输出 + 退出码 + 墙钟耗时
#   test.log           `cargo test` 输出 + 退出码 + 测试通过/失败计数
#   artifacts.txt      产物路径与大小（rlib / bin）
set -u

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
UPSTREAM="${UPSTREAM_DIR:-$REPO_ROOT/../upstream/op-studio}"
EV="$REPO_ROOT/experiments/op-reuse/evidence/packages"

export PATH="$HOME/.cargo/bin:$PATH"
export RUSTUP_TOOLCHAIN=stable
export CARGO_BUILD_JOBS=1
export CARGO_TERM_COLOR=never
export CARGO_PROFILE_DEV_DEBUG=1

PKGS=(op-ai op-editor-core op-mcp op-orchestrator op-cli op-host-services)

cd "$UPSTREAM" || { echo "上游目录不存在: $UPSTREAM"; exit 2; }

echo "upstream: $(git rev-parse HEAD 2>/dev/null)"
echo "rustc: $(rustc --version 2>&1)"
echo "cargo: $(cargo --version 2>&1)"
echo "evidence: $EV"

for pkg in "${PKGS[@]}"; do
  out="$EV/$pkg"
  mkdir -p "$out"
  echo "==================== $pkg ====================" | tee "$out/summary.txt"

  # 1. 依赖树（normal deps，不含 dev-deps）
  : > "$out/tree.txt"
  if cargo tree --locked -p "$pkg" -e normal > "$out/tree.txt" 2>"$out/tree.err"; then
    tree_exit=0
  else
    tree_exit=$?
  fi
  total_nodes=$(grep -cE '^[a-zA-Z0-9]' "$out/tree.txt" || true)
  # 直接依赖：树中根包下一层（├── / └── 开头）
  direct=$(grep -cE '^[├└]── ' "$out/tree.txt" || true)
  {
    echo "tree_exit=$tree_exit"
    echo "total_normal_nodes=$total_nodes"
    echo "direct_deps=$direct"
    echo "--- direct dep names ---"
    grep -E '^[├└]── ' "$out/tree.txt" | sed -E 's/^[├└]── //'
    echo "--- notable heavy deps (wgpu/reqwest/tokio/rquickjs/wayland/objc/skia/krilla/ring/aws-lc/openssl/git2/image) ---"
    grep -E 'wgpu|naga|ash|reqwest|tokio|rquickjs|wayland|objc|skia|krilla|ring|aws-lc|openssl|git2|image|zbus|accesskit|parley|skrifa' "$out/tree.txt" | sort -u
  } > "$out/tree-summary.txt" 2>&1
  echo "tree exit=$tree_exit direct=$direct total=$total_nodes" | tee -a "$out/summary.txt"

  # 2. 首次构建
  t0=$(date +%s.%N)
  cargo build --locked -p "$pkg" > "$out/build-first.log" 2>&1
  build_first_exit=$?
  t1=$(date +%s.%N)
  first_secs=$(awk -v a="$t1" -v b="$t0" 'BEGIN{printf "%.2f", a-b}')
  {
    echo "build_first_exit=$build_first_exit"
    echo "build_first_wall_secs=$first_secs"
  } >> "$out/build-first.meta"
  echo "build-first exit=$build_first_exit ${first_secs}s" | tee -a "$out/summary.txt"

  # 3. 增量构建（仅在首次成功时有意义；失败也跑一次，记录是否仍报错）
  t0=$(date +%s.%N)
  cargo build --locked -p "$pkg" > "$out/build-incremental.log" 2>&1
  build_inc_exit=$?
  t1=$(date +%s.%N)
  inc_secs=$(awk -v a="$t1" -v b="$t0" 'BEGIN{printf "%.2f", a-b}')
  {
    echo "build_incremental_exit=$build_inc_exit"
    echo "build_incremental_wall_secs=$inc_secs"
  } >> "$out/build-incremental.meta"
  echo "build-incremental exit=$build_inc_exit ${inc_secs}s" | tee -a "$out/summary.txt"

  # 4. 测试
  cargo test --locked -p "$pkg" > "$out/test.log" 2>&1
  test_exit=$?
  pass=$(grep -E 'test result: ok' "$out/test.log" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+' | awk '{s+=$1} END{print s+0}')
  fail=$(grep -E 'test result:' "$out/test.log" | grep -oE '[0-9]+ failed' | grep -oE '[0-9]+' | awk '{s+=$1} END{print s+0}')
  {
    echo "test_exit=$test_exit"
    echo "tests_passed=$pass"
    echo "tests_failed=$fail"
  } >> "$out/test.meta"
  echo "test exit=$test_exit passed=$pass failed=$fail" | tee -a "$out/summary.txt"

  # 5. 产物路径与大小
  : > "$out/artifacts.txt"
  {
    echo "## rlib / bin under target/debug for $pkg"
    find target/debug/deps -maxdepth 1 \( -name "lib$(echo "$pkg" | tr - _)-*.rlib" -o -name "lib$(echo "$pkg" | tr - _)-*.rmeta" \) -printf '%s\t%p\n' 2>/dev/null | sort -nr
    if [ -f "target/debug/$(echo "$pkg" | sed 's/^op-//')" ]; then
      ls -l "target/debug/$(echo "$pkg" | sed 's/^op-//')"
    fi
    ls -l target/debug/op 2>/dev/null
    echo "## target/debug total size"
    du -sh target/debug 2>/dev/null
  } >> "$out/artifacts.txt" 2>&1
done

echo "ALL DONE"
