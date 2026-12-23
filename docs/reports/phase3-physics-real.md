# Phase 3 · 真实物理门限补强（`studio-physics` real FFI）报告

状态：**Linux x86_64 本机真实 ThreadFit FFI 端到端跑通**——build.rs 编译原生共享库、Rust dlopen 加载、`fit_open` 打开真实 AC03 轮廓资产、逐帧 `fit_step` 并回读 `fit_xyz`/`fit_motion`/`fit_stats`；90 s idle 与 20 s 风载两轮真实 soak 全部有限值、零 NaN/Inf、零求解错误。Windows/macOS 原生编译本轮未实测（如实标注，见 §7、§9）。

分支：`rust-native/realphys`；基线：`main 4a59e54`；本报告随本阶段提交进入当前分支，**未 push `main`**。
配套报告：`phase3-studio-physics.md`（Phase 3 FFI 骨架与离线推演）。

## 1. 本轮目标与落地结果

| 目标 | 落地情况 |
|---|---|
| 真实走 ThreadFit FFI 求解路径，不再默认 MockSolver | `PhysicsRuntime::open` 加载原生库并打开真实实例；Mock 仅由测试/离线推演显式注入，不冒充上游 |
| 动态库不可得时明确报错/降级标志，写清实际跑的是哪条路径 | 新增 `SolverPath`（`native_threadfit` / `fallback_mock` / `native_unavailable`），`PhysicsRuntime::solver_path()` 可读；JSON 报告带 `path`/`native`/`description` 字段；不可用返回 `NativeUnavailable`，不回填占位几何 |
| 用真实 ThreadFit（vendor pin `67181f6`）构建动态库并让 Rust 加载 | build.rs 编译 `Flow.cpp`/`Surfaces.cpp`/`Crowd.cpp` → `libthreadfit_native.so`；dlopen + 20 个 `fit_*` 符号解析通过 |
| 验证真实布料求解帧，补 FPS / 零 NaN / 能量 / 稳定性数据 | 新增 `diagnostics.rs` 累加器；真实 soak 采集帧数、有限值计数、峰值速度、运动视图能量（均值/峰值）、位置边界、帧间位移、接触/自碰撞标量；结果落盘 JSON/日志 |
| 可执行 soak 示例/脚本，真实求解 60–120 s 并落盘 | 新示例 `examples/soak_real.rs` + 脚本 `scripts/physics-soak-real.sh`；本轮实跑 90 s idle + 20 s 风载 |
| Windows/macOS 原生库编译尽量支持，不声称未实测结果 | build.rs 保留 MSVC / clang++ 分支；本轮仅 Linux 实测，其余平台标注未验证 |

## 2. 求解路径标识与失败语义

`native.rs` 新增 `SolverPath`：

| 标签 | 含义 | 进入条件 |
|---|---|---|
| `native_threadfit` | 真实上游 C++ 求解器经 FFI 步进，记录已加载库文件名 | `NativeLibrary::load` 成功且 `fit_open` 返回句柄 |
| `fallback_mock` | 离线 `MockSolver` 推演（测试/基准专用，不冒充 ThreadFit） | 调用方经 `with_solver_and_path` 显式注入 |
| `native_unavailable` | 原生库缺失/加载失败/符号缺失/资产非法，未进入求解 | `open` 返回 `NativeUnavailable`/`InvalidProfile` 等错误 |

- `PhysicsRuntime::native_status()` 保留原有状态枚举；`solver_path()` 返回机器可读路径标签与人类可读描述。
- 失败不静默假数据：句柄为空、层号越界、计数不一致、帧含 NaN/Inf 均显式报错；失败步骤不发布假帧（既有测试 `scheduler_records_solver_error_without_fake_frame` 守护）。
- 示例 `soak_real.rs` 在库不可用或资产缺失时输出 `path=native_unavailable` JSON 并以非零退出码结束（库/资产问题退出 2，资产读取/解压问题退出 3）。

## 3. 关键修复：`fit_open` ABI 签名

排查中发现并修复一处 FFI 签名错配（该错配只在动态库路径暴露，静态直编不触发）：

- 上游 C ABI（`ThreadFit.h` / `Flow.cpp`）：
  `fit_open(const void* bytes, int size, int substeps, int override_passes, int steps_per_second)`——帧率参数为 **`int`**。
- 旧 `ffi.rs` 误把 `steps_per_second` 声明为 `f32`。x86_64 SysV 调用约定下，整型实参与浮点实参走不同寄存器；共享库被调用时 callee 从整型寄存器读到 `0`，触发 `rate<24` 守卫，`fit_open` 返回空句柄。
- 修复：`FnOpen` 末参改为 `c_int`；`native.rs` 传入 `config.steps_per_second.round() as c_int`。
- 定位过程：静态链接直编可正常打开实例、动态 dlopen 失败；在 `/tmp` 副本源码插桩打印入参，确认 `rate` 收到 `0.000000`，据此对齐头文件签名。

## 4. 真实资产与加载证据

- 子模块 pin：`vendor/ThreadFit` → `67181f62510d3e331943fadc99df3eb981a05f3b`（0.4.0-rc.6）。
- 示例轮廓：AC03 `profile` chunk（gzip 压缩 `.bin`），本地解压后 **5,703,588 字节**，SHA256 `7cfa8239e68ce344eab7619dc8c8310e79ac9883f2ac792769aa1c057d72862c`，与上游 `expected.json` 的 `resourceDigests.profile` 一致。
- 该资产为**独立示例资产，仅供本地研究**：未纳入 `studio-physics` crate 清单、未打包、未再分发；示例仅在本地存在时读取，路径可经 `TF_PROFILE` 覆盖。
- gzip 解压在示例内完成（`flate2`，仅 dev-dependency，库本体不依赖）；原始 `DRF3` 字节也可直传。
- 打开结果：`parts=3`，顶点 **53,448**（层 0/1/2 = 15,372 / 34,128 / 3,948），与上游 `driver.cjs` 的 `TRACK` 节点数一致。

## 5. 诊断指标口径

`diagnostics.rs::RunAccumulator` 逐帧采样并跨帧聚合：

| 指标 | 口径 |
|---|---|
| `frames` / `finite_frames` / `non_finite_total` | 已发布帧数；有限值帧数；NaN/Inf 计数（位置/运动/统计标量全覆盖） |
| `max_speed` | 帧内运动视图幅值上界（米/秒语义） |
| `kinetic_energy`（均值/峰值） | 单位质量运动视图能量 `0.5·Σ|v|²`；**用于长稳趋势观察，非严格物理动能**（上游 motion 视图语义为运动/速度视图） |
| `max_position` | 帧内位置幅值上界（米），位置发散判据 |
| `max_delta` | 与上一帧匹配顶点的最大位移（米），稳定性判据 |
| `contact_events` / `contact_depth` / `self_events` / `self_depth` | 上游 `fit_stats` 聚合标量（下标见 `config::stats_index`）；无逐顶点穿透深度（ABI 未暴露，不伪造） |
| `fps` | 已发布帧数 / 墙钟秒数 |

- `LayerFrame` 新增 `stats: Vec<f32>`（上游 `Stats` 32 浮点数组）；`NativeInstance::read_frame` 经 `fit_stats` 回读；`HeatmapReport` 从这些标量灌入接触/自碰撞汇总。
- 统计标量为空切片时按 0 处理，不伪造事件计数。

## 6. 实测数字（本机真实 FFI）

环境：Linux x86_64 沙箱（2 vCPU，4 GB 内存），Rust 1.100.1，g++ 11.4.0，`CARGO_BUILD_JOBS=1`，`--test-threads=1`；原生库为标量构建（`-DFIT_SCALAR`，未传 AVX2）。

### 6.1 90 s idle 真实 soak（release）

产物：`docs/reports/phase3-soak-real-90s.json`、`phase3-soak-real-90s.log`。

| 指标 | 值 |
|---|---|
| 求解路径 | `native_threadfit`（`libthreadfit_native.so`） |
| 已发布帧 / 有限值帧 | 8,751 / 8,751 |
| 非有限值计数 / 求解错误 | 0 / 0 |
| 墙钟时长 | 90.0027 s |
| 平均 FPS | 97.230 |
| 峰值运动速度 | 0.001089 |
| 能量均值 / 峰值 | 0.000317 / 0.000317 |
| 位置幅值上界 | 1.377232 m |
| 帧间最大位移 | 0.000000 m |
| 接触事件 / 最大接触深度 | 0 / 0.000000 |
| 自碰撞事件 / 最大自碰撞深度 | 0 / 0.000000 |
| 提交延迟 P50/P95/max | 0.0131 / 0.0241 / 4.5422 ms |
| 帧发布延迟 P50/P95/max | 8.9450 / 15.5094 / 53.6477 ms |

### 6.2 20 s 风载真实 soak（release，`TF_SOAK_WIND=2.0` m/s）

产物：`docs/reports/phase3-soak-real-wind-20s.json`。

| 指标 | 值 |
|---|---|
| 求解路径 | `native_threadfit` |
| 已发布帧 / 有限值帧 | 1,471 / 1,471 |
| 非有限值计数 / 求解错误 | 0 / 0 |
| 墙钟时长 | 20.0030 s |
| 平均 FPS | 73.539 |
| 峰值运动速度 | 0.002220 |
| 能量均值 / 峰值 | 0.008166 / 0.011661 |
| 位置幅值上界 | 1.377232 m |
| 帧间最大位移 | 0.000344 m |
| 接触事件 / 最大接触深度 | 36,755 / 0.000088 |
| 自碰撞事件 / 最大自碰撞深度 | 84 / 0.000067 |
| 提交延迟 P50/P95/max | 0.0155 / 0.0457 / 2.3030 ms |
| 帧发布延迟 P50/P95/max | 12.9326 / 18.1920 / 38.2493 ms |

**读数说明**：idle 轮未接动作/姿态回放，布料保持参考姿态，运动与接触标量接近基线；风载轮施加 2.0 m/s 风源后，运动能量、接触/自碰撞事件上升，位置边界不发散、帧间位移保持毫米级，两轮全程无 NaN/Inf。延迟含专用物理线程唤醒与三缓冲交接开销；max 值受调度抖动影响，多次运行有波动。

### 6.3 离线 Mock 推演（对照，非真实求解）

`scripts/physics-soak.sh` → `examples/soak.rs` 仍为 `MockSolver` 路径，只验证调度/交接/通道稳定性，**不含真实布料求解**：

| 运行 | ticks | 有限值 | 耗时 s | 提交 P50/P95/max ms | 发布 P50/P95/max ms |
|---|---|---|---|---|---|
| debug 600 | 600 | true | 0.0145 | 0.0015 / 0.0532 / 1.6703 | 0.0016 / 0.0022 / 0.2746 |
| release 1800 | 1,800 | true | 0.0404 | 0.0014 / 0.0044 / 2.6334 | 0.0017 / 0.0019 / 2.4018 |

## 7. 构建矩阵与复现命令

| 平台 | 编译器 | 优化/SIMD | 产物 | 本机实测 |
|---|---|---|---|---|
| Linux x86_64 | g++ 11.4.0 | `-O2 -fPIC -DFIT_SCALAR`，标量 | `libthreadfit_native.so` | **编译 + 链接 + dlopen + 符号解析 + 真实求解通过** |
| macOS (Apple Silicon / x86_64) | clang++（`CXX` 可覆盖） | `-O2 -fPIC -DFIT_SCALAR`，标量；不硬编码 AVX2/NEON | `libthreadfit_native.dylib` | 未编译（无 macOS 环境） |
| Windows x86_64 | MSVC `cl.exe` | `/std:c++17 /O2 /EHsc /MT /arch:AVX2`，AVX2 | `threadfit_native.dll` | 未编译（无 MSVC/BEAR 环境，本轮由 Windows 端复核产物） |

Windows 构建脚本修复记录：MSVC 编译每个源文件必须带 `/c`（仅编译为 `.obj`、不链接）；缺少时 `cl.exe` 会把每个 `.cpp` 当可执行程序链接，报 `LNK1561 必须定义入口点`。`run()` 错误信息现已合并 stdout+stderr（MSVC 诊断走 stdout，GCC/Clang 走 stderr），避免失败时只拿到空 stderr。

复现命令：

```sh
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_BUILD_JOBS=1
cargo build -p studio-physics                       # 触发 build.rs 编译原生共享库
cargo test -p studio-physics -- --test-threads=1
TF_SOAK_SECONDS=90 ./scripts/physics-soak-real.sh   # 真实 FFI soak，JSON/日志落 docs/reports/
```

## 8. 本地验证结果

- `cargo fmt --all`：通过。
- `cargo check -p studio-physics --all-targets`：通过。
- `cargo clippy --workspace --exclude studio-viewer --all-targets -- -D warnings`：通过（0 warning）。
- `cargo test -p studio-physics -- --test-threads=1`：**9 passed, 0 failed**（含诊断累加器、stats 热力图读回、环单调序号、非有限值拒绝、调度错误不假帧、原生库加载、空资产拒绝等）。
- `cargo test --workspace --exclude studio-viewer -- --test-threads=1`：**166 passed, 0 failed**（41 个测试二进制，串行 `--test-threads=1`；含各 crate 既有回归）。

## 9. 未完成项 / 限制（如实）

1. **无动作/姿态回放**：仓库未移植 AC03 的 `actor`/`track` chunk 解码与 WASM avatar 适配器（`ac_open`/`ac_track`）；本轮未接 `fit_pose` 驱动点，求解在参考姿态 idle。真实穿着变形、贴合碰撞、睡眠唤醒/跳过行为未在真实资产上验证。
2. **Windows / macOS 原生编译未本机实测**：build.rs 给出 MSVC 与 clang++ 分支；macOS ARM 走标量回退（上游无 NEON 路径），性能与正确性未测。Windows 最终产物由 Windows 端复核。
3. **长稳有限**：本轮为 90 s idle + 20 s 风载；30 分钟长稳、内存增长、sleep 快照复用收益未测。
4. **SIMD**：本机 Linux 为标量构建；上游 AVX2 batch 与 WASM SIMD128 路径未在本轮编译验证。
5. **渲染适配器未接**：`fit_draw_open/read` 等绘制/LOD/UV 接口未封装；交接只到控制/显示顶点位置、运动视图与统计标量。
6. **接触深度为聚合标量**：上游 ABI 未暴露逐顶点穿透深度，热力图不含逐顶点深度。
7. **示例资产边界**：AC03 样本仅供本地研究，未随 crate 清单/分发；再分发/商用/再许可需单独授权。

## 10. 交付清单

- 源码：`crates/studio-physics/src/`
  - `ffi.rs`：修正 `fit_open` 帧率参数为 `c_int`。
  - `native.rs`：`SolverPath`、`STATS_LEN`、`fit_stats` 回读、句柄封装。
  - `ring.rs`：`LayerFrame.stats` 与非有限值不变量扩展。
  - `diagnostics.rs`（新）：逐帧采样与长稳累加统计。
  - `heatmap.rs`：接触/自碰撞标量从 `fit_stats` 灌入。
  - `scheduler.rs`：求解路径存储与 `solver_path()`。
  - `mock.rs` / `lib.rs`：适配新帧结构与测试。
- 示例：`examples/soak_real.rs`（真实 FFI soak；可选 `TF_SOAK_WIND` 风源）。
- 脚本：`scripts/physics-soak-real.sh`（真实路径）；`scripts/physics-soak.sh`（Mock 对照，注释标明路径）。
- 构建：`crates/studio-physics/build.rs`（MSVC `/c` 修复；stdout+stderr 合并错误）。
- 报告：本文件；对照 `phase3-studio-physics.md`。
- 数据：`docs/reports/phase3-soak-real-90s.json`、`phase3-soak-real-90s.log`、`phase3-soak-real-wind-20s.json`。
- 清单/锁：根 `Cargo.toml` members 已含 `crates/studio-physics`；`Cargo.lock` 仅新增 `flate2` dev-dependency 条目（无新增传递 crate）。
