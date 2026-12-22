# 全项目总体评估报告（M0–M6）

评估基线：`main` = `9ca9a08b5f4fab6532d7b3bfb352caa3d73d1042`（工作区干净；子模块固定为 `humanoit@29ef3b4`、`ThreadFit@86bfe66`）。
评估日期：2026-12-22。评估性质：**只读核验**，不修改现有代码、测试、受 `SHA256SUMS.txt` 保护的文件、子模块或原工程；仅新增本报告。
评估环境：Linux 云主机（约 2 核 / 4GB、无硬件 GPU、无 Humanoit/Epic 授权资产）。**未在 BEAR Windows 真机或 macOS 重新执行验收**；真机结论引用仓库内已有实测报告，并明确区分于本次本地复跑。

## 证据等级图例

| 等级 | 含义 | 本报告中的写法 |
|---|---|---|
| **A · 代码已实现** | 源码、命令定义、构建产物存在且可编译 | 仅说明实现存在，不等于验收通过 |
| **B · 本地测试 / 模拟验证** | Linux 上实际跑过的单测、集成测试、CLI/SDK 模拟、verify.py、基准 | 可复现的本地证据 |
| **C · 真机 / 真实资产验收** | BEAR Windows + 真实 Humanoit/Edge/ThreadFit/GPU 的实测 | 引用已有报告；本次未复跑 |

> 结论原则：**A ≠ B ≠ C**。下文不把“代码已写”写成“验收通过”，也不把 Linux 程序化/软件渲染模拟写成原版保真通过。

---

## 1. 阶段完成度（对照 `docs/PLAN.md` §6/§7 与 `docs/TASKS.md`）

### 1.1 总览

| 阶段 | 计划任务数 | 已实现（A） | 本地 / 模拟验证（B） | 真机 / 真实资产（C） | 通过判定 | 对应提交 / 报告 |
|---|---:|---|---|---|---|---|
| **M0 原型封存与复现** | `TASKS.md` 无独立任务行；PLAN 1 个阶段交付 | 工程、素材、授权清单、原型、文档均在库 | `verify.py` PASS（371 条、0 不符）；`tests/baseline` 静态核对（20 图 0 不符） | BEAR 上 clone + 实际运行原版链（M1 期间）；但本机无授权资产，完整冷复跑依赖人工装资源 | **基本通过（有环境前提）** | `tests/baseline/REPORT.md`、`tests/baseline/baseline.json`、`SHA256SUMS.txt` |
| **M1 后台与观察窗口** | **11 项**（M1-01…M1-11） | 11/11 有代码或实验/报告交付 | protocol 34、host 41（含 assets 13）、CLI 11、CLI 模拟端到端 24/24（报告）、viewer 4、worker Node 11 | 真机链路到 `running`、`load_count=1`、修复后 3 冷启/10 热抓图/走跑跳有数据；但 **A3/A4/A5/A6 未完成，A1 部分、A2 未完全满足**；viewer 真实帧显示 `frames_shown=0` | **代码/本地大体完成；总验收未通过** | 合并提交 `626023e`/`43c9181`(01)、`f6fff6a`(02)、`d24a7ec`(03)、`6567e39`(04)、`52a483d`(05)、`67002e7`(06)、`60f43c0`/`1b61a80`(07 相关)、`da4bdce`/`4ef27b0`/`d80ec32`(08/09 预检)、`6de96ff`(10)、`4d44f87`(11)；报告 `m1-session.md`、`m1-viewer.md`、`m1-viewer-choice.md`、`m1-op-reuse.md`、`m1-acceptance-precheck.md`、`m1-status.md` |
| **M2 稳定与性能** | `TASKS.md` 1 个路线项（拆分 4 项代码能力） | 4/4：指标/落盘/CLI 查询、复用与增量缓存、有界队列/慢消费者、检查点恢复、viewer 重连埋点 | host `m2_` 4 项通过；workspace 回归全绿；`studio-bench` release 基准可复跑 | **0**：未在 BEAR 测 3 冷启计时、10 热抓图、窗口 2s/重连 3s/24–30 FPS、30 分钟稳定性；Windows RSS/虚拟内存/线程数返回 0 | **代码 + 本地模拟完成；PLAN “完成性能表测量”未达** | `609278d`；`docs/reports/m2-stability-perf.md`；后续性能优化见 `9ca9a08`、`docs/reports/performance-optimization.md` |
| **M3 自由编程** | `TASKS.md` 1 个路线项（拆分 5 项能力） | 5/5：统一命令层（CLI/MCP/SDK）、`*.geom.json` 几何/骨骼/材质、独立进程脚本、revision/冲突、剑演示 | geometry 3、revisions 1、script 3、commands 6（含 MCP 1）、Python SDK 6；CLI/MCP 演示与两候选合并/骨骼冲突测试通过 | **0**：几何仅作用于新格式 `*.geom.json`，未读写 `.humanoit` / 真实 Humanoid 骨骼、未接入真实 studiod 场景；MCP host 转发无真实 host 联调；脚本非 OS 用户隔离 | **演示条件本地通过；真实场景集成未达** | `d26ad3d`；`docs/reports/m3-free-programming.md` |
| **M4 反馈循环** | `TASKS.md` 1 个路线项（拆分 4 项能力） | 4/4：相机对齐 + 软件渲染、图像/网格 diff、网格相交检测、视觉评审接口/轮次回退 | validation 11、CLI `feedback.round` 端到端、视觉未配置 `not_executed` 断言通过 | **0**：未接真实视觉模型；软件光栅器无 PBR/阴影/抗锯齿，非原版外观；未与真实原画机位/角色资产做像素级对照 | **代码 + Linux 模拟完成；原画/真机保真验收未达** | `f1c58d1`；`docs/reports/m4-feedback-loop.md` |
| **M5 游戏角色** | `TASKS.md` 1 个路线项（拆分 6 项能力） | 6/6 框架：程序化角色/十指/动态骨骼/6 件服装、穿脱、双向接触、动作/体型压力报告 | characters 4、CLI `character.stress` / `ten_fingers` 端到端；3 体型 × 5 动作报告与最差帧 PNG | **0**：非真实人体/布料/头发/翼/尾资产；求解为几何投影启发式；jump/sit 仍有穿透残留；未在 BEAR/引擎渲染 | **框架本地完成；真实资产与“真实碰撞残留”验收未达** | `d94eb50`；`docs/reports/m5-game-characters.md` |
| **M6 通用创作** | `TASKS.md` 1 个路线项（拆分 4 项：注册、非人物件、流程、原生渲染研究） | 3/4 实现 + 1 项仅方案研究（原生渲染未实现） | creators 4、CLI `creation.pipeline` / `creation.generators` 端到端（lantern/chair） | **0**：未与真实美术资产/原画对照；未做原版保真对照，因此不具备迁移决定数据 | **非人物件本地流程完成；保真对照/迁移决策未达** | `49a3480`；`docs/reports/m6-general-creation.md` |

### 1.2 M1 逐任务核验（11 项）

| 任务 | 交付/证据 | 等级 | 判定与缺口 |
|---|---|---|---|
| M1-01 协议 | `crates/studio-protocol`，协议 16 + contracts 18 通过；错误码、指纹、幂等、事件样例 | A+B | 完成；无真实原版事件流长期兼容性数据 |
| M1-02 原型基线 | `tests/baseline` 静态核对、离线帧交接脚本、阻塞证据 | A+B | **部分**：静态核对完成；Linux 无法启动原版；真实同相机原版图/位移物理基准与波动范围未完整取得 |
| M1-03 本机资源 | asset check/consent/provision 模块、assets 13 测试；BEAR 写入真实授权记录并通过 open 确认门 | A+B+C(部分) | 代码/模拟完成；真实人工 TTY 确认入口与多场景资源拒绝未全面真机验证 |
| M1-04 无头运行 | `workers/humanoit`，Node 协议测试 11/11；BEAR 真实 worker/Edge/ThreadFit 进入 running，修复后 capture/motion 成功 | A+B+C(部分) | 真实链路打通；独立 worker 重复出图/新运行目录完整重放证据不足 |
| M1-05 Rust 后台 | `studio-host` 4 单测 + 24 集成（含 M2 4 项）+ assets 13；BEAR 真实会话/抓图/motion/stop | A+B+C(部分) | 核心通过；A3 关闭重连/30 分钟、A6 残留端口/GPU 未实测 |
| M1-06 Rust CLI | `studio-cli` 11 测试；模拟端到端 24/24（报告）；BEAR Windows 编译修复后被用于独立 CLI 抓图 | A+B+C(部分) | 五命令与安全重试本地通过；真机完整命令矩阵（含 stop/discovery/错误码）未逐项复测 |
| M1-07 双终端验收 | BEAR 复测：3 次冷启到 running；同会话顺序 front/back PNG、10/10 热抓图；motion ticks/contact/all_finite/位移/高度 | B+C(部分) | **未通过**：缺“两个独立终端严格同时并发”脚本证据；未抓取专门腾空帧 PNG；A4 与 02 基线图像 diff 未做 |
| M1-08 观察窗口 | egui/eframe 只读客户端、4 项模拟 IPC 测试、Xvfb 冒烟；BEAR 编译与 hello/subscribe/latest 快照 connect=4.47ms | A+B+C(部分) | **未通过真机验收**：真实帧事件 5 秒内 `frames_shown=0`；关闭后继续、3 次重连不新增进程、真实解码/显示指标未测 |
| M1-09 总验收 | `m1-acceptance-precheck.md`：A1–A6 预检表 + 修复后复测更新 | C(部分) | **未通过**：无最终 `m1-acceptance.md` 通过报告；A1/A2 部分，A3 未完成，A4 部分，A5 未完成，A6 部分；3 冷启/10 热抓图计时未按规范完整落盘 |
| M1-10 OP Studio 解耦 | 6 包编译/测试/依赖/独立调用取证；结论仅 `op-ai` 窄接口可考虑，其余不接入 | A+B | 评估交付完成；未实际引入依赖 |
| M1-11 Jian vs egui | 离线帧实验、eframe 开窗/退出/慢消费者；Jian 表面挂载失败，结论采用 egui | A+B | 评估交付完成（软件渲染环境，结论限于窗口开销对照） |

### 1.3 阶段证据要点（不含真机外推）

- **M2 代码能力**：`metrics` 指标（队列/任务/帧/进程/缓存/订阅/恢复）、`<run_root>/metrics/latest.json` 原子落盘、`DigestCache`、慢消费者 `try_send` 丢弃计数、检查点恢复 generation+1 均由 `m2_` 测试覆盖；但 `process_metrics` 在非 Linux 返回 0，`studio-viewer` 仅埋点与模拟测试。
- **M3 演示**：`demo.sword_lifecycle` 生成 96 顶点/48 三角形剑、绑定 `bone:hand_r`、保存重载、提交候选 `rev-1`、回退 `main`；两候选不同对象依次提交与“同骨骼 hand_r 冲突被拒并保留候选”通过；**全部基于 `*.geom.json` 临时目录与本地 revision 文件，不是原版场景**。
- **M4 演示**：`cand-bad` 斗篷 y=0.8 持续重叠 3 帧被几何检测拒绝并 `rolled_back`（保留候选），`cand-good` 接受；视觉评审固定输出 `status=not_executed` + 原因，与几何 `geometry_detection.status=executed` 分开；软件渲染 13 张 PNG。
- **M5 演示**：Slim/Standard/Heavy 三体型；`spin` 求解后残留归零，但 `jump` / `sit` 求解后仍有残留（报告表：jump 12–23 相交三角、sit 11–23 相交三角，深度 0.28–0.82），属于如实暴露的未解决残留。
- **M6 演示**：`lantern`（186 顶点/82 三角形）与 `chair` 全流程生成→校验→写盘→重载→候选→回退→3 视角渲染/diff→报告；原生渲染（wgpu/Blender/浏览器截帧）仅方案对比，无实测数据。

---

## 2. 本次实证核验（实际复跑与统计）

### 2.1 实际执行的命令与结果（当前 `main` = `9ca9a08`）

| 检查 | 命令 | 实际结果 |
|---|---|---|
| 快照/资源校验 | `python3 scripts/verify.py` | `Snapshot: 371 records, 0 mismatches`；`Lilia: 24 layers, 5 embedded references`；**PASS**（exit 0） |
| 全 workspace（除 viewer） | `CARGO_BUILD_JOBS=1 cargo test --workspace --exclude studio-viewer -- --test-threads=1` | **118 passed, 0 failed**（27 个 test result 行；exit 0） |
| viewer 单独串行 | `CARGO_BUILD_JOBS=1 cargo test -p studio-viewer --test viewer -- --test-threads=1` | **4 passed, 0 failed** |
| Python SDK | `python3 -m unittest discover -s sdk/python/tests -v` | **Ran 6 tests, OK** |
| Worker Node 协议 | `node --test tests/worker/protocol.test.mjs` | **11 pass, 0 fail** |
| 全 target 编译检查 | `CARGO_BUILD_JOBS=1 cargo check --workspace --all-targets` | **0 error**；6 条独立 warning 诊断（详见 2.3） |
| 基准抽跑 | `./target/release/studio-bench --out /tmp/assessment-bench-full.json` | 27 项基准均产出样本（见 2.4）；未写入仓库 |
| 子模块核对 | `git submodule status` | `29ef3b4… humanoit`、`86bfe66… vendor/ThreadFit`，未变 |

未在本次复跑：BEAR 真机全部命令、`tests/cli/run_cli_tests.py`（报告记录为 24/24 模拟端到端）、`cargo clippy` 全量（clippy 0.1.100 可用，但本次采用 `cargo check`）。

### 2.2 代码量、测试与标记统计

- `git ls-files`：**891** 个跟踪文件；Rust 文件 **84** 个、**20,136** 行；Python SDK（含测试）**288** 行（`ai3d_studio` 204 + tests 84）；`workers/` tracked 文件 1,604 行。
- TODO/FIXME/`unimplemented!`/`todo!()`/`XXX`（跟踪的 `.rs/.py/.js/.mjs/.ts`）：**0** 处；`NotImplemented` 0 处。
- 命令定义：`crates/studio-commands/commands.json` 共 **32** 条命令，名称唯一 32；transport = local 24 / host 8；`mutating=true` 19 条。
- 实际测试用例：Rust 122（不含 viewer 118 + viewer 4）；Python 6；Node worker 协议 11。报告另记录 CLI 模拟端到端 24/24（本次未重跑）。

各 crate/组件规模与测试（LOC 含内联测试；测试数为本次实际通过用例或标注来源）：

| 组件 | Rust/Python LOC | 本次测试/证据 |
|---|---:|---|
| `studio-protocol` | 2,304 | 16 单测 + 18 contracts = 34 |
| `studio-host` | 5,340 | 4 单测 + 24 integration + 13 assets = 41 |
| `studio-cli` | 1,923 | 11 单测；报告有 24/24 模拟端到端 |
| `studio-viewer` | 1,472 | 4 integration |
| `studio-geometry` | 468 | 3 |
| `studio-revisions` | 773 | 1 |
| `studio-script` | 353 | 3 |
| `studio-commands` | 857（含 `commands.json` 之外的 Rust） | 5 单测 + 1 MCP = 6 |
| `studio-validation` | 1,906 | 11 |
| `studio-characters` | 710 | 4 |
| `studio-creators` | 571 | 4 |
| `studio-bench` | 520 | 0（基准可执行） |
| Python SDK | 288 | 6 unittest |
| `workers/humanoit` + Node 测试 | 1,604 | 11 worker protocol tests |

### 2.3 `cargo check` 警告（6 条独立诊断，无 error）

| 位置 | 警告 | 影响 |
|---|---|---|
| `crates/studio-characters/src/lib.rs:14:51` | unused import `translate_object` | 性能优化改为原地平移后遗留，无功能影响 |
| `crates/studio-creators/src/lib.rs:9:23` | unused import `PathBuf` | 清理项 |
| `crates/studio-creators/src/lib.rs:369:39` | `invalid_candidate_error` 赋值后未读 | 可能掩盖意图：错误被记录但未用于断言/返回？建议核实 |
| `crates/studio-viewer/src/app.rs:188:5` | 字段 `show_metrics_panel`、`shown_skipped_last` 未读 | 指标面板/跳过计数未在 UI 使用，埋点未闭环 |
| `crates/studio-bench/src/main.rs:6:17` | unused import `Path` | 清理项 |
| `crates/studio-bench/src/main.rs:480:9` | 变量无需 `mut` | 清理项 |

（cargo 输出的 “generated N warnings” 为按 target/重复汇总，不是额外诊断。）没有 CI workflow 文件；没有全量 clippy/格式化门禁证据。

### 2.4 基准复跑（release，本机 median ms/op）

下表为 `9ca9a08` 本次复跑 vs 性能报告中的“优化前基线 / 报告最终值”（单位 ms/op median；`*` 两项优化前值取自 step2 首次加入时）。**同代码在不同次运行之间出现显著波动**（见后文说明）。

| 基准 | 优化前基线 | 性能报告最终 | 本次复跑 | 本次 vs 基线 |
|---|---:|---:|---:|---:|
| protocol.encode_decode_fingerprint | 0.007131 | 0.007081 | 0.005223 | -26.8%* |
| protocol.response_success_serialize | 0.005077 | 0.005048 | 0.002937 | -42.1%* |
| host.service_new | 0.477354 | 0.455211 | 0.442193 | -7.4%* |
| host.hello_dispatch | 0.021953 | 0.021828 | 0.011388 | -48.1%* |
| host.idempotent_replay | 0.009795 | 0.009755 | 0.005527 | -43.6%* |
| host.metrics_snapshot_persist | 0.128593* | 0.094647 | 0.096253 | -25.1% |
| host.checkpoint_atomic_write | 0.060245* | 0.052859 | 0.046712 | -22.5% |
| cli.startup_version | 7.330 | 6.785 | 5.423 | -26.0%* |
| cli.local_tool_dispatch | 7.503 | 7.362 | 5.544 | -26.1%* |
| geometry.validate_60_objects | 0.036655 | 0.038187 | 0.032177 | -12.2%* |
| geometry.write_atomic_read_60_objects | 4.054907 | 2.139792 | 2.269472 | **-44.0%** |
| geometry.serialize_vec_pretty | 1.464 | 1.406 | 1.363 | -6.9%* |
| geometry.deserialize_slice | 1.552 | 1.485 | 1.686 | +8.6%* |
| revisions.check_conflicts_5_edits_60_objects | 0.005479 | 0.005303 | 0.003202 | -41.6%* |
| revisions.fork_edit_commit_60_objects | 5.263 | 5.136 | 3.703 | -29.6%* |
| revisions.state_clone_60_objects | 0.449 | 0.447 | 0.529 | +17.8%* |
| script.python_trivial | 39.890 | 39.027 | 37.499 | -6.0%* |
| script.timeout_150ms | 153.352 | 152.101 | 159.446 | +4.0%* |
| validation.render_png_512x512 | 0.507 | 0.462 | 0.585 | +15.4%* |
| validation.diff_images_512x512_with_png | 1.687 | 1.525 | 1.818 | +7.8%* |
| validation.mesh_detect_intersect_1152tri | 95.876 | 11.429 | 10.324 | **-89.2%** |
| validation.mesh_detect_aabb_miss_1152tri | 0.017426 | 0.004286 | 0.002436 | **-86.0%** |
| characters.simulate_sit_heavy_8frames | 1.797 | 0.969 | 1.044 | **-41.9%** |
| characters.simulate_walk_heavy_6frames | 1.081 | 0.589 | 0.680 | **-37.1%** |
| creators.lantern_pipeline | 14.303 | 10.636 | 11.207 | **-21.6%** |
| creators.generate_validate_lantern | 0.009224 | 0.009485 | 0.007224 | -21.7%* |
| python_sdk.registry_and_validate | 1.118 | 0.839 | 0.919 | -17.8%* |

\* 标 `*` 的行为代码路径未改或小值受调度/CPU 频率/缓存状态影响，不能把变化归因于优化。本次复跑与报告最终值之间，未改代码的协议/host/CLI 项差异可达 20–40%，说明**小值项百分比不可作强证据**；但大幅算法类收益（网格相交约 10 倍、几何原子写约 1.8 倍、角色模拟约 1.5–1.7 倍、创作管线约 1.2 倍）在两次运行中方向一致，可以成立。另有 `validation.mesh_detect_intersect` 在 quick 模式一次仅 2.26ms 的记录，波动更大，需多次/固定频率复测。

---

## 3. 架构与质量评估

### 3.1 Crate 划分与边界

- 12 个 workspace crate 职责总体清晰：`studio-protocol`（协议类型/校验/指纹）→ `studio-host`（常驻服务、会话、worker、队列、检查点）→ `studio-cli`；`studio-viewer` 独立只读；M3 拆成 `studio-geometry`、`studio-revisions`、`studio-script`、`studio-commands`（含 `studio-mcp` 二进制）；M4–M6 分别为 `studio-validation`、`studio-characters`、`studio-creators`；`studio-bench` 仅基准。
- 依赖方向合理：协议不依赖 host；M3–M6 业务能力不反向依赖 CLI/viewer；`studio-commands` 作为统一分发聚合各能力 crate，`studio-commands.json` 以 `include_str!` 内嵌。需要注意：统一命令 crate 通过直接依赖 geometry/revisions/script/validation/characters/creators 形成较宽的聚合面，当前规模可接受，但后续若接入真实场景适配层，需防止它变成业务巨石。
- 架构落差：PLAN §2 的“常驻服务统一持有工程、任务、版本库并同步到原版场景”尚未闭环——host 的会话/worker 运行路径与 M3–M6 的本地工具链是两条并行路径；revision 存储未与 studiod 场景内存/增量刷新联动，`*.geom.json` 也不是原版 `.humanoit` 场景格式。

### 3.2 协议 / 命令唯一来源一致性

- 正面证据：`commands.json` 32 条唯一命令，Rust `registry()`、CLI `studio commands`、MCP `tools/list`、Python SDK `commands` 共用；现有测试 `test_cli_commands_matches_sdk_definition`、`test_sdk_loads_same_commands_json_as_rust`、`test_required_command_surface`、`mcp` 集成检查工具数与 registry 等均通过。
- 局限：唯一来源只覆盖命令元数据与本地命令分发；host 侧方法（8 条）与本地命令（24 条）是两种执行域，CLI/MCP/SDK 对 host 的传输实现并不统一——CLI 支持 Windows 命名管道，**MCP `host_call` 仅 Unix socket，Windows 返回 `unsupported_platform`**（`studio-commands/src/lib.rs:553`）；Python SDK 协议客户端仅 Unix domain socket（`client.py:61`），Windows 上不能直接作为 host 客户端。MCP 与真实 studiod 的端到端调用也未测试。

### 3.3 错误处理与原子写

- 正面：几何 `write_atomic`（临时文件 + rename）、revision `RevisionManager`（create_new 文件锁 + 临时文件 + rename + `write_log`）、host 指标/检查点（临时文件 + rename）、检查点恢复带 `stale_reason`、错误统一 `ErrorBody{code,message,details}`、命令层结构化错误与退出码。
- 风险/不足：
  - 原子写路径普遍**没有 `fsync` 文件与父目录**，只保证并发可见性/替换原子性，不保证掉电持久性；
  - revision `with_store` 在业务返回 `Err` 时仍尝试保存候选冲突状态但忽略保存错误；文件锁基于 mtime 60 秒回收，临界区虽为毫秒级，但在慢 FUSE/挂起进程下存在误回收风险；
  - `RevisionStore` 只校验 schema_version，不校验几何 payload；几何校验需调用方显式执行（M6 非法候选通过验证层拒绝，属设计分层，但单独用 revision 命令可写入无效对象）；
  - 错误码与诊断在 M1 BEAR 报告中有真实故障记录（capture fault 快速失败、worker crash/generation 隔离已有测试），但真实端口占用/GPU 上下文丢失仍只有模拟单测。

### 3.4 并发与锁

- host：`Mutex<Ledger>`、`Mutex<DigestCache>`、`Mutex<HashMap recovery>`、`RwLock<HashMap sessions>`、`Mutex<SessionState>`、Tokio 有界 `mpsc`、订阅 `try_send` 丢弃慢消费者；M2 测试覆盖队列拒绝、峰值深度、慢消费者不阻塞、检查点恢复。没有发现明确的无界队列实现；订阅邮箱为最新值语义。
- 风险：`persist_checkpoint` 在 async 事件处理中同步调用文件原子写（`server.rs:992/1032`），慢盘时可能阻塞事件循环/请求处理；多个 `std::sync::Mutex` 未持有跨 `await` 的证据未系统审计；缺少并发压力/模糊测试（多客户端、崩溃窗口、锁竞争、长时运行）。revision 是跨进程文件锁，单写端串行化清晰，但依赖本地文件系统语义，未在 Windows/BEAR 验证。

### 3.5 数据校验与测试覆盖薄弱点

- 校验覆盖较好：协议校验、几何文档校验（顶点/索引/法线/UV/权重/材质/骨骼/有限值）、脚本路径/网络/子进程/内存/超时策略、视觉评审未知对象过滤、碰撞/渲染输出有限性断言。
- 薄弱点：
  - **真机/真实资产测试缺失**：M2–M6 全部只有 Linux 模拟/程序化数据；M1 BEAR 测试依赖手工资源/本地补丁历史，未自动化成可重复验收脚本。
  - **跨平台测试缺失**：无 Windows CI 测试（只有零散 BEAR 手工报告）；macOS 未测；Python SDK 测试只验证命令定义与 CLI local tool，未测真实 Unix socket 客户端与 host 交互，也无 Windows 客户端。
  - **安全/边界测试薄弱**：脚本隔离仅 3 个测试（越界读/网络/子进程、内存/超时），无逃逸对抗、符号链接/竞态、CPython 扩展绕过或 OS 级沙箱测试；revision 仅 1 个单测 + 命令层测试，无多进程并发/崩溃锁恢复/大文档压力测试。
  - **UI/性能埋点闭环不足**：viewer 4 个模拟测试，真实帧显示未验证；`show_metrics_panel`/`shown_skipped_last` 未读警告提示 UI 指标未接线。
  - **视觉评审无真实服务**：仅 trait + 静态 stub，未配置时严格 `not_executed`（正面设计），但无法评估实际视觉定位质量。
  - **基准噪声**：基准为单次运行 median/P95，无 CI 回归阈值、无多次重复/CPU 锁定；小值项波动大；bench 自身 0 单测。

### 3.6 文档一致性检查（报告声称 vs 代码/当前状态）

- **已如实披露的局限**（正面）：M1 预检明确“总验收未通过”；M2 明确真机性能未测；M3 明确 `.geom.json`、MCP Windows 不支持、脚本非 OS 隔离、revision 未接 studiod；M4 明确软件渲染不等价原版、未接视觉模型；M5 明确程序化盒体与穿透残留；M6 明确原生渲染仅研究。这些与源码/测试现状基本一致。
- **存在漂移/陈旧表述**：
  1. `docs/PLAN.md` 顶部仍写“状态 · 待实现的架构设计”“下文的 Rust 服务、统一 CLI、MCP、SDK、桌面窗口及自动评估均为开发计划”，但 M1–M6 代码/测试/报告已大量落地；
  2. `README.md` 仍写“Rust 常驻核心及独立桌面窗口仍待验证或开发”，而 `studio-host`/`studio-viewer` 已存在并有 Linux 测试与 BEAR 部分实测；`docs/OP-STUDIO.md` 仍写“独立编译、接入和性能结论均待实验”，与 M1-10/M1-11 已有报告不符（报告完成后未回写导读）；
  3. `docs/TASKS.md` 的 M2–M6 仍为未勾选 checklist，这是受 `SHA256SUMS.txt` 保护（`b287e53e… docs/TASKS.md`）导致不能直接更新，属于**治理性文档漂移**：需通过更新校验清单的流程同步，而不是任务未做；
  4. `docs/reports/m1-status.md` 是 2026-12-21 历史快照（写 M1-05 进行中、M1-07/08/09 未开始），之后已有提交但文件仍保留旧状态，容易被误读；`m1-session.md` 标题写“A2/A4 未通过”，末尾更新又说“A2 基本通过”，阅读时需以更新时间段落为准；
  5. 阶段报告的命令数 25(M3)→28(M4)→30(M5)→32(M6) 是累积快照，单看早期报告会与当前 `commands.json` 不一致；
  6. `docs/reports/performance-optimization.md` 的小值基准数值复跑波动 20–40%，报告虽已声明噪声限制，但表格中部分“变化百分比”容易被误读为稳定收益；建议报告只对大幅算法项标注收益，小值项注明不可归因；
  7. `m2-stability-perf.md` 称 `cargo check -p studio-viewer` 仅既有 dead_code 警告；当前全 workspace check 另有 characters/creators/bench 的 5 条警告（后续性能优化/新 crate 引入，未回写 M2 报告）。
- 受保护文件一致性：`docs/TASKS.md` 等未改动，`verify.py` PASS；**新增本报告不触碰任何 SHA256SUMS 记录**。

---

## 4. 风险与差距（按领域，含 P0/P1/P2 与建议）

| 严重级别 | 领域 / 风险 | 证据与影响 | 建议下一步 |
|---|---|---|---|
| **P0** | **M1 总验收未通过（BEAR A1–A6）** | 预检与复测：A1 缺严格双终端并发；A2 缺专门腾空帧 PNG 与落地记录完整配对；A3 关闭重连 3 次 + 30 分钟未测；A4 未做与 02 基线图像 diff；A5 Petite/端口/GPU 故障未测；A6 残留端口/GPU/新目录重放未复测；viewer 真实帧 `frames_shown=0`、关窗重连未测。M1 是所有后续阶段的前置。 | 先在 BEAR 做一次性完整 M1-09 验收脚本：同会话并发两 CLI、motion 中抓腾空帧、正/背图与 `tests/baseline` 做 diff、3 次重连 + 30 分钟内存/进程、Petite 与故障注入、stop 后端口/进程/新目录重放；产出 `docs/reports/m1-acceptance.md`。 |
| **P0** | **M3–M6 未接入原版工程/场景与真实资产** | 几何是 `*.geom.json`；revision 是独立文件库，未驱动 studiod/worker 场景刷新；无 `.humanoit` 几何适配层/真实 Humanoid 骨骼读写，未写回原版（按 PLAN 原工程只读、扩展另存，但必须能映射到场景）；M4 软件渲染非原版；M5 盒体角色；M6 未做保真对照。当前“端到端”只对模拟数据成立。 | 明确并实现 Scene/Geometry Adapter 契约：从原版 worker/场景读取对象/骨骼/蒙皮并在候选 commit 时热更新场景；定义扩展数据存储边界，保证 `.humanoit` 只读；用真实霜翎资产重跑剑绑定、冲突合并、反馈轮次和创作管线。 |
| **P0** | **M2 性能预算与稳定性验收未做** | PLAN §6 目标（窗口 2s、重连 3s、实时 24–30 FPS、30 分钟长稳、窗口关闭继续）全部无真机数据；Windows 进程指标为 0；只有微观基准与 Linux 模拟。 | 在 BEAR 上建立可重复性能采集：冷启阶段计时、viewer connect/first_frame/fps/内存、断连重连、30 分钟 soak、关闭窗口任务继续；把 `studio-bench` 作为固定工作流，多次运行取 P50/P95，避免小值项误判。 |
| **P1** | **脚本隔离安全边界不足** | `studio-script` 仅独立进程 + CPython audit hook + Linux rlimit，仍以当前 OS 用户运行（`os_user_separated=false`），无 seccomp/cgroup/网络命名空间/低权限用户；Windows 无 rlimit。对任意 AI 自定义脚本存在逃逸/资源滥用风险；这是 M3 明确未完成的 OS 级隔离。 | 生产前将 runner 放入独立低权限用户/容器（seccomp/nsjail/bubblewrap），增加文件系统只读挂载、网络命名空间、cgroup 内存/CPU、Windows Job Object/AppContainer 策略；补对抗性安全测试与权限声明。 |
| **P1** | **跨平台交付缺口（Windows MCP/Python SDK）** | M1 目标平台是 Windows x64；CLI 支持命名管道，但 `studio-commands` 的 MCP `host_call` 在非 Unix 返回 `unsupported_platform`，Python SDK `client.py` 只支持 Unix socket；Windows 上 MCP/Python 不能直接控制 studiod。 | 统一端点传输层（Windows named pipe + Unix socket），为 MCP `host_call` 与 Python client 补 Windows 实现及 Windows 集成测试；在 BEAR 上验证 MCP `tools/list`/`tools/call` 与 Python SDK 对真实 host 调用。 |
| **P1** | **M4 视觉评审与原版保真缺位** | 无真实视觉模型接入；渲染为软件光栅器（无 PBR/阴影/抗锯齿）；相机对齐只在 `CameraSpec` 数值层，未对原画像素/关键点/遮挡做真实对齐；反馈轮次拒绝/回退仅程序化斗篷数据。 | 接入可注入视觉评审服务（禁止未执行算通过），在 BEAR 原版画面上做同机位/同光照/同分辨率对照与 diff；建立原画对齐容差与真实失败帧案例。 |
| **P1** | **M5 真实碰撞残留与物理保真** | 当前是几何投影启发式，非 ThreadFit 布料/动态骨骼求解；jump/sit 求解后仍残留相交三角形/深度（报告 12–23 三角形、深度 0.28–0.82）；角色为盒体+手指，未验证真实多层服装/十指动作/换装。 | 将检测器接到真实游戏/ThreadFit 最终网格与多体型/换装资产；按 PLAN §5 记录蒙皮后/模拟后/后处理状态，加入 CCD/自碰撞剔除/体积保持；明确残留验收阈值，而非只看求解前后对比。 |
| **P1** | **M6 原版保真对照与原生渲染决策缺失** | 原生/GPU/Blender 方案无实测；程序化 lantern/chair 无贴图/平滑/骨骼，未与原画或原版渲染比对；“是否迁移”的决定无证据。 | 先完成原版 WebGL 参考基线，再在带 GPU 机器对比 wgpu 离屏/Blender 与软件渲染的 P50/P95、内存、像素/感知 diff；在此之前维持原版渲染路径。 |
| **P2** | **Revision 并发/持久化健壮性** | 每次操作 load/save 全量 JSON；无 fsync；陈旧锁按 mtime 60s 回收；无多进程并发/崩溃恢复/大文档压力测试；冲突后需手动 rollback/re-fork（无自动 rebase，设计已说明）；payload 无几何校验。 | 增补多进程并发写、锁竞争、断电式崩溃模拟、超大文档基准；评估 SQLite/增量日志（PLAN 提到 SQLite 索引+二进制存储）与 WAL 可行性；对 payload 提供可选预校验钩子。 |
| **P2** | **构建/测试工作流与代码健康** | `cargo check` 6 条独立 warning（含 creators 未使用赋值、viewer 未接线指标字段）；无 CI workflow；4GB 云主机 viewer 链接需 `CARGO_BUILD_JOBS=1`，debug viewer 473 MiB/报告；冷构建耗时不明确；bench 小值噪声大。 | 增加 CI（check/test/clippy/fmt/verify/bench smoke，Linux 为主 + Windows job）；清理 6 条 warning 并修 creators 错误变量意图；固定基准运行协议（多次采样/CI 阈值）；记录冷构建基线。 |
| **P2** | **文档漂移与验收记录治理** | PLAN/README/OP-STUDIO 仍称架构“待实现/待实验”，TASKS M2–M6 未勾选（受 SHA 保护），m1-status 历史快照，阶段报告命令数累积；缺少最终 `m1-acceptance.md`。 | 在允许更新校验清单的流程中同步 TASKS/PLAN 状态；将 README 开发阶段描述改为“代码已实现、真机验收进行中”；归档历史快照标注日期；建立报告“状态与限制”模板并定期核对。 |

---

## 5. 总体结论

### 5.1 完成度评估（透明量表，非测试通过率）

采用评估量表：**代码实现 30% + 本地测试/模拟 30% + 真机/真实资产验收 40%**，对 M0–M6 等权平均；打分为评估者依据第 1–3 节证据给出的相对估值，不是精确工程测量：

| 阶段 | 代码 | 本地 | 真机/真实 | 加权估值 | 判定 |
|---|---:|---:|---:|---:|---|
| M0 | 95% | 100% | 65% | **85%** | 基本通过（依赖本机资源安装） |
| M1 | 95% | 90% | 45% | **74%** | 代码/本地基本完成，总验收未通过 |
| M2 | 85% | 85% | 15% | **57%** | 代码完成，性能预算验收未做 |
| M3 | 85% | 90% | 25% | **63%** | 本地演示通过，真实场景/OS 隔离未达 |
| M4 | 85% | 90% | 20% | **61%** | 本地反馈闭环通过，真实视觉/保真未达 |
| M5 | 75% | 85% | 10% | **52%** | 程序化框架通过，真实资产/物理未达 |
| M6 | 85% | 85% | 15% | **57%** | 本地非人物案例完成，保真/迁移未达 |
| **综合** | **86%** | **89%** | **28%** | **约 64%** | **代码与本地验证为主，验收证据薄弱** |

> 结论摘要：**代码主体实现度约 85%，PLAN §7 全部通过条件下的项目完成度约 64%（可概括为“代码基本完成、本地模拟验证较充分、真机/真实资产验收未闭环”）**。只有 M0 可判定基本通过；**M1 未通过总验收，M2–M6 均未达到 PLAN 的完整通过条件**（M3/M4/M6 的本地演示条件部分满足，但不得当作真实场景验收）。

### 5.2 距离 PLAN 全部通过条件的差距清单（按建议推进顺序）

1. **P0 — 完成 BEAR 真机 M1-09**（A1–A6 + viewer 真实帧/重连）：补并发双 CLI、腾空帧、A4 图像 diff、3 重连 + 30 分钟、Petite/故障注入、stop 残留与新目录重放；输出最终验收报告。**这是所有后续真机工作的前提。**
2. **P0 — 在 BEAR 完成 M2 性能表测量**：窗口 2s/重连 3s/24–30 FPS/30 分钟/关闭窗口继续，补 Windows 进程内存采集；形成可重复测量与未达目标说明。
3. **P0/P1 — 打通原版场景适配与版本联动**：实现 `.humanoit` 只读读取/对象骨骼映射/扩展数据存储、revision commit 到 studiod 场景增量更新；用真实霜翎资产重跑剑绑定→保存重载→回退与多候选合并/同骨骼冲突。
4. **P1 — 补齐安全与跨平台**：OS 级脚本沙箱（低权限用户/cgroup/seccomp/容器 + Windows 策略）；统一 CLI/MCP/Python 的 Windows named pipe 传输并做真实 host 集成测试。
5. **P1 — 补齐 M4/M5/M6 真实保真**：接入视觉服务、原画/原版像素对照；真实人体与 ThreadFit 多层服装动作压力 + 残差阈值；非人物件原版保真对照与原生渲染候选实测后再决定迁移。
6. **P2 — 工程硬化与文档同步**：清 6 条编译警告、补 CI、基准固定频率/多次重复、revision 并发崩溃压力与 fsync/锁评估、同步 PLAN/README/TASKS/阶段报告状态。

---

## 6. 评估局限（如实声明）

- 本次在 Linux 云主机执行，**未在 BEAR Windows 真机或 macOS 重新跑任何真实原版/GPU/资源加载**；所有真机结论来自仓库内已有报告，可能不包含报告之后未入库的真机环境变化。
- 本机缺少 Humanoit/Epic 授权资产、浏览器与硬件 GPU，无法独立复现原版渲染、真实人体/服装/布料或 A1–A6；`verify.py` 只验证仓库快照与打包工程结构，不等价于可运行原版。
- 未接入真实视觉模型服务（`STUDIO_VISUAL_REVIEW_ENDPOINT` 即便设置也明确返回 `not_executed`），因此无法评估视觉评审质量。
- 未做全量 `cargo clippy`、格式化、冷构建/测试工作流计时、Windows 编译测试、macOS 测试；基线/性能复跑为单次运行，受 2 核共享云主机调度与 CPU 频率影响，小值基准波动显著。
- 完成度百分比是**基于本报告证据的评估量表估值**，不是自动化指标；阶段“通过”以 PLAN §7/§6 明确条件为准，不能以本地测试全绿替代真机/真实资产验收。
- 本次仅新增本报告文件，未修改任何现有代码、测试、受 SHA256SUMS 保护文件、子模块或原工程。