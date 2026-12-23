# Phase 3 · Native ThreadFit FFI（`studio-physics`）报告

状态：**Linux 本机原生求解器核心编译通过、共享库动态加载与符号解析通过、单线程/三缓冲/热力图/sleep 诊断 Rust 封装与单测通过；真实资产端到端、Windows/macOS 原生编译、30 分钟长稳未实测（如实标注）**。
分支：`rust-native/physics`；基线 `7fdc1ef`；本报告随 Phase 3 提交进入当前分支，未 push `main`。

> 后续补强见 [`phase3-physics-real.md`](./phase3-physics-real.md)：真实 ThreadFit FFI 端到端打开 AC03 轮廓、90 s/20 s 真实 soak 与 FPS/NaN/能量/稳定性数据，以及 `fit_open` ABI 签名与 MSVC `/c` 构建修复。

## 1. ThreadFit 子模块 pin 与许可证

| 项 | 值 |
|---|---|
| 子模块路径 | `vendor/ThreadFit` |
| 旧 pin | `86bfe66fdc68c14f5b1c242f3240ece11d40c523` |
| 新 pin | `67181f62510d3e331943fadc99df3eb981a05f3b` |
| 上游版本 | 0.4.0-rc.6（提交信息：*Add opt-in per-part sleep and Unity GPU stretch reuse (0.4.0-rc.6)*） |
| 代码许可证 | MIT（`vendor/ThreadFit/LICENSE`，Copyright (c) 2026 ThreadFit contributors） |
| 第三方 | `THIRD-PARTY.txt`：Emscripten emmalloc（MIT）、Zig 0.13/WASI libc 等运行时支持；编译器、Python、浏览器、Node、Playwright 不随包分发 |
| AC03 示例资产 | `examples/ac03/sample/`（约 169 MB）：服装、贴图、体模、动作参考、碰撞数据及渲染图为**独立示例资产**，仅供本地研究（见 `examples/ac03/sample/SAMPLE.md`）；再分发/商用/再许可需单独授权 |

**AC03 排除措施（本阶段实际执行）**：

- 原生构建只编译 `ThreadFit/runtime/src/` 下的 `Flow.cpp`、`Surfaces.cpp`、`Crowd.cpp`；不读取、不拷贝、不打包 `examples/ac03/sample/` 任何 `.bin/.gif/.html/.json` 资产。
- `studio-physics` crate 清单（`crates/studio-physics/Cargo.toml`）不含任何示例资产目录；构建产物仅为编译后的原生共享库。
- 未把 AC03 尺寸、轨迹或网格数写入宿主代码（遵循上游 `ThreadFit/AGENTS.md` 与 `docs/PORT.md` 约束）。

子模块初始化/pin 只在本 worktree 内完成；主 worktree（`AI-3D-Studio`）的子模块状态未改动（ThreadFit 仍为 `86bfe66`，humanoit 仍为 `29ef3b4`，未初始化）。

## 2. 上游源码与构建分析

### 2.1 上游构建现状（Windows-only）

- `ThreadFit/build.py`：开头即校验 `os.name == 'nt'` 且 64 位，定位 MSVC `vcvars64.bat`，缺 VS C++ 工具直接退出。
- `ThreadFit/runtime/build-accelerated.cmd` / `build-crowd.cmd`：`cl.exe`，`/std:c++17 /EHsc /MT /O2 /fp:precise /arch:AVX2 /GL`，产出 `Accelerated.dll` / `ThreadFit.dll` / `Priority.dll` / `Crowd.dll`。
- `ThreadFit/optional/build.cmd`：MSVC + `opengl32.lib`，可选 OpenGL 上传/绘制辅助，普通接入不需要。
- 结论：上游官方构建路径只支持 Windows x64 + MSVC + AVX2；Linux/macOS 无官方构建脚本。

### 2.2 源码可移植性评估

通读 `ThreadFit/runtime/src/`（`ThreadFit.h`、`Dynamics.h`、`Flow.cpp` 956 行、`Surfaces.cpp` 293 行、`Crowd.cpp` 184 行及 `*.inl`）后确认：

- C ABI 头 `ThreadFit.h` 为纯 C 声明；`Flow.cpp` 顶部的导出宏已按 `__wasm__` / `_WIN32` / 其他三分支处理，非 Windows 走 `__attribute__((visibility("default")))`。
- 标准库依赖：`stdlib.h`、`string.h`、`<algorithm>`、`<vector>`、`<cmath>`、`<atomic>`、`<thread>`、`<mutex>`、`<condition_variable>`、`<chrono>` 等，无 Win32 专用头文件。
- SIMD 分三条路径（`Dynamics.h`）：
  - AVX2 batch：`__AVX2__`/`_M_AVX2` → `Project8.inl` + `immintrin.h`；
  - WASM SIMD128：`__wasm_simd128__` → `Simd128.inl` + `Project4.inl`；
  - 标量回退：未定义上述宏时编译标量路径；`FIT_SCALAR` 可强制标量。
- 未发现 NEON 路径；Apple Silicon 只能走标量回退（见 §5 限制）。

### 2.3 抽取边界（不伪称完整 ThreadFit）

本阶段抽取并编译的是上游**运行时求解器核心**三件套：

| 源文件 | 角色 |
|---|---|
| `Flow.cpp` | 主求解器：轮廓打开、姿态/支撑面提交、步进、胶囊碰撞、风、惯性、参考体、局部 sleep、统计、绘制适配器入口（`fit_*` 主 ABI） |
| `Surfaces.cpp` | 单向定向层间投影（有界收尾/诊断，非双向脉冲或 CCD） |
| `Crowd.cpp` | CPU 调度器：批量角色/优先级队列（`FIT_TEAM_BUILD`） |

**未纳入本阶段构建**：WASM 裁剪实验室（`ThreadFit/cut/`，含 `Cut.wasm`）、可选 OpenGL 辅助（`optional/Fast.cpp`）、Unity C#/compute 脚本、Python 打包/烹制管线（`threadfit_materials`、`threadfit_wardrobe`）、inspection 脚本与浏览器演示。这些不是“被编译失败剔除”，而是超出 Phase 3 FFI 边界；本报告不宣称交付完整 ThreadFit 产品。

## 3. 跨平台 FFI 构建实现

构建脚本：`crates/studio-physics/build.rs`（不依赖 `cc` crate，直接调用平台 C++ 编译器，便于在无 MSVC 环境显式降级）。

### 3.1 构建矩阵

| 平台 | 编译器 | 标准/优化 | SIMD 策略 | 产物 | 本机实测 |
|---|---|---|---|---|---|
| Linux x86_64 | g++ 11.4.0 | `-std=c++17 -O2 -fPIC -DFIT_SCALAR` | 标量（未传 `-mavx2`） | `libthreadfit_native.so` | **编译 + 链接 + dlopen + 符号解析通过** |
| macOS (Apple Silicon / x86_64) | clang++（`CXX` 可覆盖） | `-std=c++17 -O2 -fPIC -DFIT_SCALAR` | 标量；**不硬编码 AVX2**，未传 NEON 开关 | `libthreadfit_native.dylib` | 未编译（无 macOS 环境） |
| Windows x86_64 | MSVC `cl.exe` | `/std:c++17 /O2 /EHsc /MT /arch:AVX2` | AVX2（与上游 `build-crowd.cmd` 一致） | `threadfit_native.dll` | 未编译（无 MSVC/BEAR 环境） |

### 3.2 本机 Linux 构建证据

- 编译对象：`Flow.cpp`、`Surfaces.cpp`、`Crowd.cpp` → 共享库；动态依赖仅 `libstdc++.so.6`、`libm.so.6`、`libgcc_s.so.1`、`libc.so.6`（`ldd` 确认，无 OpenGL/Win32 依赖）。
- 导出符号：**72 个导出 T 符号，其中 `fit_*` ABI 69 个**；含本阶段封装所需的 `fit_open`、`fit_parts`、`fit_count`、`fit_step`、`fit_step_winds`、`fit_pose`、`fit_xyz`、`fit_motion`、`fit_stats`、`fit_local_sleep`、`fit_sleeping`、`fit_inertia`、`fit_set_root_velocity`、`fit_discontinuity`、`fit_reference_body`、`fit_reference_measure`、`fit_set_incidence`、`fit_close`、`fit_reset`。
- 产物位置（Cargo `OUT_DIR`，构建时写入 `TF_NATIVE_DIR` 环境变量供运行时定位）：
  `target/debug/build/studio-physics/<hash>/out/libthreadfit_native.so`。
- 子模块源码缺失或任一源文件缺失时，build.rs 不报错退出，而是置 `TF_NATIVE_BUILD=missing`；Rust 侧据此上报“原生库不可用”，不伪造库。

### 3.3 构建/复现命令

```sh
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_BUILD_JOBS=1
cargo build -p studio-physics          # 触发 build.rs 编译原生共享库
cargo test -p studio-physics -- --test-threads=1
```

## 4. Rust 安全封装（`crates/studio-physics`）

约 1.57k 行 Rust（含示例），模块划分：

| 模块 | 职责 |
|---|---|
| `ffi.rs` | C ABI 类型与符号声明：`FitPoint`/`FitPlane`/`FitCapsule`/`FitWind` repr(C) 布局；20 个函数指针签名；`Symbols` 从 `libloading::Library` 一次性解析，任一缺失即失败 |
| `native.rs` | `NativeLibrary`（dlopen/LoadLibrary，候选路径：构建 OUT_DIR → 可执行文件旁 → 系统路径）；`NativeInstance` 句柄封装；`Solver` 抽象 trait（便于测试注入离线模拟实例） |
| `scheduler.rs` | 专用物理线程 + 命令通道 + 三缓冲环发布；`PhysicsRuntime` 对外入口 |
| `ring.rs` | SPSC 三缓冲顶点环；帧序号单调递增；帧/层顶点有限值不变量校验 |
| `heatmap.rs` | 速度幅值归一化热力图 + 层级接触/自碰撞标量汇总接口 |
| `config.rs` | `PhysicsConfig`、`StepInput`（上游 `input[10]` 布局）、`fit_stats` 下标表 |
| `error.rs` | `PhysicsError`：原生不可用/资产非法/参数非法/空指针/已关闭/非有限值/通道断开 |
| `mock.rs` | 离线 `MockSolver`：仅测试与 soak 推演用，**不冒充 ThreadFit** |
| `examples/soak.rs` | 短版 soak/基准：命令提交与帧发布延迟 P50/P95/max、有限值检查、sleep 诊断 |

### 4.1 单专用物理线程

- 每个 `PhysicsRuntime` 启动一个命名线程 `studio-physics`；上游 `Fit*` 句柄只在该线程内访问，符合上游“一个句柄一个所有者线程”约定。
- 调用方通过有界同步通道（容量 16）提交：`Step`、`Pose`、`LocalSleep`、`Reset`、`Discontinuity`、`Sleeping`（请求/应答）、`Shutdown`。
- 实例/库生命周期：`PhysicsRuntime` 持有 `NativeLibrary` 直到析构，保证函数指针期间共享库保持加载；Drop 发送 `Shutdown` 并 join 线程，句柄在 `NativeInstance` Drop 时调用 `fit_close`。

### 4.2 三缓冲顶点交接（读取路径零互斥）

- `TripleRing` 三个槽位：生产者（物理线程）写入下一空闲槽并原子发布 `head` 与单调序号；消费者（渲染/调用方）只读最新已发布槽并拷贝。
- 三槽位保证：生产者覆写空闲槽时不会踩到消费者正在读取的槽；读取路径**不持互斥锁、不与物理线程争用**。
- 顺序：原子 `Release` 发布槽位/序号，消费者 `Acquire` 读取。
- 契约：单生产者、单消费者（SPSC），`unsafe impl Sync` 并在注释中写明约束。

### 4.3 失败语义（不静默假数据）

- 原生库缺失/加载失败/符号缺失：`PhysicsRuntime::open` 返回 `NativeUnavailable`；不回填占位网格。
- `fit_open` 返回空句柄：`InvalidProfile`；层号越界、姿态/支撑面点数不一致：`InvalidArgument`。
- 解算帧含 NaN/Inf：`NonFiniteOutput`，该帧不发布；步骤失败只记录到 `last_error`，不补发假帧（有测试 `scheduler_records_solver_error_without_fake_frame` 守护）。
- 空轮廓资产直接报错（测试 `open_rejects_empty_profile_without_panic`）。

### 4.4 逐片 CPU sleep（0.4.0-rc.6 新特性）

上游源码与 `docs/LOCAL_SLEEP.en.md` 核对结果：

- C 入口：`fit_local_sleep(handle, quiet_steps)`、`fit_sleeping(handle, part)`；`quiet_steps=0` 关闭并释放快照，`2..=36000` 为稳定 tick 数启用；快照每控制点 36 字节。
- 休眠证书：零实测速度 + 重复字节一致的位移/速度，且输入稳定；三 tick 守卫清空加速度/插值历史；姿态、支撑面、碰撞体、风、力、根运动、跳变、表面策略变化均使复用失效；子层在支撑活跃时保持清醒。
- 封装：`PhysicsConfig.sleep_quiet_steps`（默认 0 关闭）；`PhysicsRuntime::set_local_sleep(quiet)`、`sleeping(layer) -> Option<bool>`（1 跳过/0 清醒/-1 无效）。
- 评估结论：FFI 路径已按上游签名接通；**未在真实资产上验证休眠唤醒/跳过行为**——仓库未随附 `compile_outfit` 产出的 `.bytes` 物理资产，无法在本机打开真实实例（见 §7）。

### 4.5 碰撞热力图接口

- `HeatmapReport`：逐层 `LayerHeatmap`（顶点速度幅值、归一化热度 0..=1、最大速度）+ 全帧最大速度 + 接触事件/最大接触深度/自碰撞事件/自碰撞深度标量位。
- 当前实现：逐顶点热度来自 motion 视图幅值；层级接触/自碰撞标量位已预留接口，**尚未从 `fit_stats` 逐帧灌入**（见 §7 未完成项）。上游 ABI 未暴露逐顶点穿透深度，故不伪造逐顶点深度热力图。

## 5. 测试 / 基准 / soak 数字

环境：Linux 云主机（2 vCPU，4 GB 内存），Rust 1.100.1，g++ 11.4.0，`CARGO_BUILD_JOBS=1`，`--test-threads=1`。

### 5.1 单元 / 工作区测试

- `cargo test -p studio-physics -- --test-threads=1`：**7 passed, 0 failed**。
  - `ring_publishes_latest_frame_with_monotonic_seq`：序号单调、最新帧可读；
  - `ring_rejects_non_finite_frame`：NaN/Inf 帧被不变量拒绝；
  - `heatmap_normalizes_speed_to_unit_range`：热度落在 [0,1]，最大速度单元归一化为 1；
  - `scheduler_roundtrip_publishes_frames_and_reports_sleep`：命令往返、帧发布、sleep 状态查询；
  - `scheduler_records_solver_error_without_fake_frame`：失败不发布假帧；
  - `native_library_loads_when_built`：构建产物存在时 dlopen + 符号解析成功（实测加载到 OUT_DIR 内 `.so`）；
  - `open_rejects_empty_profile_without_panic`：空资产显式报错。
- `cargo test --workspace --exclude studio-viewer -- --test-threads=1`：**138 passed, 0 failed**（33 个测试二进制，含既有 crate 全部回归通过）。
- `python3 scripts/verify.py`：**PASS** —— 371 条 SHA256 记录 0  mismatch；`Lilia-Contact.humanoit` 24 层、5 张内嵌引用校验通过。

### 5.2 soak / 基准（MockSolver 路径）

脚本：`scripts/physics-soak.sh`（`SOAK_TICKS` 控制 tick 数，`SOAK_SLEEP_STEPS` 配置 sleep）。结果落盘：

- `docs/reports/phase3-soak-debug-600.json`
- `docs/reports/phase3-soak-release-1800.json`

| 运行 | ticks | 已发布 | 有限值 | 耗时 s | 提交 P50/P95/max ms | 帧发布 P50/P95/max ms | sleep 状态 |
|---|---|---|---|---|---|---|---|
| debug 600 | 600 | 600 | true | 0.0145 | 0.0015 / 0.0532 / 1.6703 | 0.0016 / 0.0022 / 0.2746 | [0, 1] |
| release 1800 | 1800 | 1800 | true | 0.0404 | 0.0014 / 0.0044 / 2.6334 | 0.0017 / 0.0019 / 2.4018 | [0, 1] |

（延迟为命令通道提交与三缓冲帧发布开销，**不含真实布料求解**；MockSolver 不做物理计算。max 值受调度抖动影响，多次运行有波动。）

### 5.3 30 分钟长稳

- 本机只跑了短版（600 / 1800 tick）；**30 分钟 soak 未在本机执行，更未在 BEAR Windows 真机实测**。
- 真实 ThreadFit 求解的 CPU/帧时间、P95、sleep 收益需接真实 `.bytes` 资产后按上游 `inspection/bench_sleep.py` 方式在目标平台复测。

## 6. 受保护文件与范围约束

- 未修改 `SHA256SUMS.txt`、`docs/TASKS.md`、`output/Lilia-Contact.humanoit` 及其他受校验保护文件（`verify.py` PASS 佐证）。
- 未修改主 worktree；未 push `main`；humanoit 子模块未初始化、未改动。
- `workers/humanoit`：本阶段**未纳入 live path**，未改动其任何文件；它在本仓库仍属既有离线参考 worker（Node 协议测试链路）。把它接入/替换为原生物理 live path 不属于 Phase 3 范围，留待后续阶段评估。

## 7. 未完成项 / 限制（如实）

1. **真实资产端到端未验证**：仓库未随附上游 `compile_outfit` 产出的物理资产（`.bytes`），本机无法 `fit_open` 真实实例；原生步进、姿态提交、碰撞、sleep 唤醒/跳过的真实求解行为未跑通。FFI 签名与句柄生命周期已按上游头文件接通，但缺真实轮廓回放验证。
2. **Windows / macOS 原生编译未实测**：build.rs 给出 MSVC 与 clang++ 分支，但无环境编译/链接/加载验证；macOS ARM 走标量回退（上游无 NEON 路径），性能与正确性未测。
3. **30 分钟长稳未做**：短版 soak 仅覆盖调度/交接/通道稳定性；真实布料求解长稳、内存增长、sleep 快照复用收益未测。
4. **热力图标量未灌入**：`fit_stats` 的接触事件/深度/自碰撞统计尚未经 `Solver` trait 接入 `HeatmapReport`；逐顶点接触深度上游 ABI 未提供。
5. **未纳入的上游模块**：裁剪实验室 WASM、OpenGL 辅助、Unity 集成、Python 烹制/材质/衣柜管线、inspection 脚本均未在本阶段构建或封装。
6. **渲染适配器未接**：`fit_draw_open/read` 等绘制/LOD/UV 接口未封装；当前交接只到控制/显示顶点位置与运动视图。
7. **SIMD 路径**：本机 Linux 为标量构建；上游 AVX2 batch 与 WASM SIMD128 路径未在本阶段编译验证。

## 8. 交付清单

- 子模块 gitlink：`vendor/ThreadFit` → `67181f62510d3e331943fadc99df3eb981a05f3b`
- 新 crate：`crates/studio-physics/`（`Cargo.toml`、`build.rs`、`src/` 9 个模块、`examples/soak.rs`）
- 脚本：`scripts/physics-soak.sh`
- 报告：`docs/reports/phase3-studio-physics.md`（本文件）
- soak 结果：`docs/reports/phase3-soak-debug-600.json`、`docs/reports/phase3-soak-release-1800.json`
- 工作区清单注册：根 `Cargo.toml` members 新增 `crates/studio-physics`；`Cargo.lock` 同步新增本 crate 条目（`libloading 0.8.9` 已在锁文件中）。
