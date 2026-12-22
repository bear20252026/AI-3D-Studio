# 全仓库性能优化报告

状态：**已完成基线量化、单一热点替换与回归验证；全 workspace 测试、Python SDK 单测与 `scripts/verify.py` 均通过。**
基线提交：`a5bae5a`（优化前 `main`）；工作分支：`perf/optimization`。

## 方法与复跑方式

- 新增 workspace 成员 `crates/studio-bench`（二进制 `studio-bench`），固定输入、无随机数，默认 release 配置运行；每个基准记录 median / P95 / mean / min / max（单位 ms/op），统计 `n` 次迭代；渲染/差分类基准 11 次、相交类 5 次、CLI 15 次/检查点与指标 100 次/协议与 host 明细 1000 次。
- 复跑命令：
  ```bash
  CARGO_BUILD_JOBS=1 cargo build --release -p studio-bench -p studio-cli
  ./target/release/studio-bench --out /tmp/perf-final.json
  ```
  CLI 基准依赖 `target/release/studio`；未构建时该基准会返回 0 样本并在 note 中说明，不会伪造数字。
- 原始结果文件：优化前 `/tmp/perf-baseline.json`；中间检查 `/tmp/perf-step1.json`、`/tmp/perf-step2.json`；最终 `/tmp/perf-final.json`（本次交付）。比较原则遵循 `docs/PLAN.md` §6：先量化、一次只换一个实现、未通过保真/性能检查的路径保留原实现。
- 环境：Linux 云主机，约 2 核 / 4GB 内存，**无 GPU**；单次运行的中位数对比存在系统噪声，小值项（协议、host 明细、冲突检查）与未改代码的项（CLI、Python SDK 等）的百分比不应视为优化收益。

## 基线 vs 优化后

> 下表全部为 median ms/op（越小越好）；“变化”为 `(优化后-优化前)/优化前`。`host.metrics_snapshot_persist` 与 `host.checkpoint_atomic_write` 两项基准是在优化 step2 时补充加入的，优化前值取 `/tmp/perf-step2.json` 中紧凑序列化前的同一份基准实现。
>
> 实际应用了代码优化且可归因的基准：`geometry.write_atomic_read_60_objects`、`validation.mesh_detect_intersect_1152tri`、`validation.mesh_detect_aabb_miss_1152tri`、`characters.simulate_sit_heavy_8frames`、`characters.simulate_walk_heavy_6frames`、`creators.lantern_pipeline`（链路中几何写入/校验/k=variant 序列化/碰撞检测受益）、`host.metrics_snapshot_persist`、`host.checkpoint_atomic_write`。其余行代码路径未改或收益在噪声内，如实列出供对照。

### 协议编解码

| 基准（median ms/op） | 优化前 median | 优化后 median | 变化 | 优化前 P95 | 优化后 P95 |
|---|---:|---:|---:|---:|---:|
| `protocol.encode_decode_fingerprint` | 0.007131 | 0.007081 | -0.7% | 0.009845 | 0.009865 |
| `protocol.response_success_serialize` | 0.005077 | 0.005048 | -0.6% | 0.005709 | 0.006790 |

### host 请求/指标/检查点

| 基准（median ms/op） | 优化前 median | 优化后 median | 变化 | 优化前 P95 | 优化后 P95 |
|---|---:|---:|---:|---:|---:|
| `host.service_new` | 0.477 | 0.455 | -4.6% | 0.694 | 0.593 |
| `host.hello_dispatch` | 0.021953 | 0.021828 | -0.6% | 0.032308 | 0.031337 |
| `host.idempotent_replay` | 0.009795 | 0.009755 | -0.4% | 0.012789 | 0.010135 |
| `host.metrics_snapshot_persist` | 0.129 | 0.094647 | -26.4% | 0.203 | 0.160 |
| `host.checkpoint_atomic_write` | 0.060245 | 0.052859 | -12.3% | 0.176 | 0.103 |

### CLI 启动与命令分发

| 基准（median ms/op） | 优化前 median | 优化后 median | 变化 | 优化前 P95 | 优化后 P95 |
|---|---:|---:|---:|---:|---:|
| `cli.startup_version` | 7.330 | 6.785 | -7.4% | 9.018 | 8.580 |
| `cli.local_tool_dispatch` | 7.503 | 7.362 | -1.9% | 7.780 | 12.171 |

### studio-geometry 读写与校验

| 基准（median ms/op） | 优化前 median | 优化后 median | 变化 | 优化前 P95 | 优化后 P95 |
|---|---:|---:|---:|---:|---:|
| `geometry.validate_60_objects` | 0.036655 | 0.038187 | +4.2% | 0.045047 | 0.056074 |
| `geometry.write_atomic_read_60_objects` | 4.055 | 2.140 | -47.2% | 4.402 | 2.557 |
| `geometry.serialize_vec_pretty` | 1.464 | 1.406 | -4.0% | 1.567 | 1.709 |
| `geometry.deserialize_slice` | 1.552 | 1.485 | -4.4% | 1.726 | 1.582 |

### studio-revisions 克隆/写入/冲突

| 基准（median ms/op） | 优化前 median | 优化后 median | 变化 | 优化前 P95 | 优化后 P95 |
|---|---:|---:|---:|---:|---:|
| `revisions.check_conflicts_5_edits_60_objects` | 0.005479 | 0.005303 | -3.2% | 0.007552 | 0.005448 |
| `revisions.fork_edit_commit_60_objects` | 5.263 | 5.136 | -2.4% | 7.715 | 5.743 |
| `revisions.state_clone_60_objects` | 0.449 | 0.447 | -0.4% | 0.476 | 0.459 |

### studio-script 进程与超时

| 基准（median ms/op） | 优化前 median | 优化后 median | 变化 | 优化前 P95 | 优化后 P95 |
|---|---:|---:|---:|---:|---:|
| `script.python_trivial` | 39.890 | 39.027 | -2.2% | 55.980 | 46.974 |
| `script.timeout_150ms` | 153.352 | 152.101 | -0.8% | 153.352 | 152.101 |

### studio-validation 渲染/差分/网格相交

| 基准（median ms/op） | 优化前 median | 优化后 median | 变化 | 优化前 P95 | 优化后 P95 |
|---|---:|---:|---:|---:|---:|
| `validation.render_png_512x512` | 0.507 | 0.462 | -8.8% | 0.531 | 0.525 |
| `validation.diff_images_512x512_with_png` | 1.687 | 1.525 | -9.6% | 2.544 | 1.559 |
| `validation.mesh_detect_intersect_1152tri` | 95.876 | 11.429 | -88.1% | 97.077 | 11.446 |
| `validation.mesh_detect_aabb_miss_1152tri` | 0.017426 | 0.004286 | -75.4% | 0.024757 | 0.004407 |

### studio-characters 接触求解与序列碰撞

| 基准（median ms/op） | 优化前 median | 优化后 median | 变化 | 优化前 P95 | 优化后 P95 |
|---|---:|---:|---:|---:|---:|
| `characters.simulate_sit_heavy_8frames` | 1.797 | 0.969 | -46.1% | 1.801 | 0.972 |
| `characters.simulate_walk_heavy_6frames` | 1.081 | 0.589 | -45.5% | 1.199 | 0.601 |

### studio-creators 管线

| 基准（median ms/op） | 优化前 median | 优化后 median | 变化 | 优化前 P95 | 优化后 P95 |
|---|---:|---:|---:|---:|---:|
| `creators.lantern_pipeline` | 14.303 | 10.636 | -25.6% | 15.262 | 11.522 |
| `creators.generate_validate_lantern` | 0.009224 | 0.009485 | +2.8% | 0.009534 | 0.009965 |

### Python SDK

| 基准（median ms/op） | 优化前 median | 优化后 median | 变化 | 优化前 P95 | 优化后 P95 |
|---|---:|---:|---:|---:|---:|
| `python_sdk.registry_and_validate` | 1.118 | 0.839 | -24.9% | 1.203 | 1.233 |


关键收益摘要：
- 网格相交检测（1152 三角形 × 1152 三角形，实质相交）**95.876 → 11.429 ms/op（-88.1%）**；AABB 不重叠快速路径 **0.0174 → 0.00429 ms/op（-75.4%）**（原始顶点 AABB 前置拒绝，避免构建三角形元数据与小集合分配）。
- 几何文档 60 对象原子写入+重载 **4.055 → 2.140 ms/op（-47.2%）**（原子落盘使用紧凑 JSON，读取语义不变、JSON 内容等价）。
- 角色 Heavy 全装备 `sit` 8 帧 **1.797 → 0.969 ms/op（-46.1%）**，`walk` 6 帧 **1.081 → 0.589 ms/op（-45.5%）**（接触求解原地平移 + 网格 AABB 剪枝的前置拒绝共同受益）。
- 创作管线 `lantern` **14.303 → 10.636 ms/op（-25.6%）**（管线内部的几何校验集合化、紧凑写盘、revision 序列化与网格检测共同受益）。
- host 指标快照构建+落盘 **0.1286 → 0.0946 ms/op（-26.4%）**；会话检查点原子写入 **0.0602 → 0.0529 ms/op（-12.2%）**（均为改为紧凑 JSON；落盘 JSON 仍可被原有解析路径读取）。

## 已实施改动点

1. **`crates/studio-validation/src/mesh.rs` — 网格相交空间剪枝与内存分配削减**
   - 新增 `TriMeta` 与 `build_tri_meta`；`detect_pair` 先对两对象原始顶点做整体 AABB 早退（不重叠直接返回空结果，无元数据/集合分配）；重叠后按最优扫掠轴（`score = min(ea,eb)*2+ea+eb`）对 B 三角形按 min 排序，沿 A 的 min 顺序维护活动区间，仅对 AABB 重叠（EPS `1e-4`）的三角形对执行精确 `triangles_intersect`。
   - `plane_cross_depth` 不再逐三角形分配 `Vec<f32>`，直接计算三个顶点平面距离；相交标记由 `BTreeSet` 改为 `Vec<bool>`；受影响顶点由标记遍历后排序去重，删除旧嵌套重复循环。
   - 新增 `translate_object_in_place`，`translate_object` 内部复用。
   - 保真测试：新增 `tri_acceleration_matches_bruteforce`，对 10×10 相交/不相交网格与朴素全对检测逐项比较 `triangle_pairs`、`intersecting_triangles`、`affected_vertices_a/b`、`max_penetration_depth` 完全一致；原有 10 个 validation 测试保持通过。
2. **`crates/studio-characters/src/lib.rs` — 接触求解避免对象深拷贝**
   - `solve_contacts` 中每次接触推出将 `objects[i] = translate_object(...)`（克隆整个 `GeometryObject`）替换为 `translate_object_in_place(&mut objects[i], ...)`；顶点/法线/蒙皮结果与原函数一致。
3. **`crates/studio-geometry/src/lib.rs` — 紧凑写盘与校验集合化**
   - `write_atomic` 的 `serde_json::to_vec_pretty` 改为 `serde_json::to_vec`（仍为合法 JSON，字段/数值等价，原有 roundtrip 测试通过）。
   - `validate` 预构建 `material_ids` / `bone_ids` 两个 `HashSet<&str>`，替换逐对象的材料/骨骼线性扫描；错误文案与校验流程保持。
4. **`crates/studio-revisions/src/lib.rs` — 紧凑持久化与冲突检查减少克隆**
   - `RevisionManager::save` 改用紧凑 `serde_json::to_vec(store)`。
   - `check_conflicts` 三处先比较 `Option<&str>`，仅在确实有冲突时 `.map(str::to_string)` 克隆，避免无冲突路径字符串分配；错误信息保持一致。
5. **`crates/studio-host/src/host/metrics.rs` — 指标与检查点紧凑序列化**
   - 指标快照持久化与检查点 `atomic_write_json` 改用 `serde_json::to_vec`（读取方按 JSON 解析，契约不变）。
6. **`crates/studio-bench` — 可复跑基准套件**
   - 覆盖 protocol、host（service_new / hello 分发 / 幂等回放 / 指标快照持久化 / 检查点写入）、CLI、geometry、revisions、script、validation（渲染 PNG、PNG diff、网格相交/早退）、characters、creators、Python SDK；使用固定构造输入与种子/确定性参数，无真实设备依赖。

## 未采纳 / 回退项及原因

- **`diff_images` 原始像素缓冲改写（已回退）**：尝试用 `as_raw()` + 一次性 `raw_out` 替代逐像素 `get_pixel/put_pixel`。step2 基准为 1.970 ms/op，较基线 1.687 ms/op 反而偏慢；复测后该基准耗时受 PNG 编解码与系统噪声主导，无法证明收益。按 `docs/PLAN.md` §6“未通过保真和性能检查的路径保留原实现”，已 `git checkout` 回退 `crates/studio-validation/src/diff.rs`；最终运行 1.525 ms/op 属运行间波动，不作为优化收益。
- **script 复用 Python 解释器**：会破坏 M3 的独立进程/权限隔离契约，不采纳。
- **revisions `commit` 进一步减少 state 克隆**：`RevisionStore` 的 State 以值保存在公开 `Revision` 结构中，且 `commit` 需要把完整 `Revision` 既写入存储又返回给调用方；在不变更公开 API 与值语义前提下无法消除全部深拷贝，未做高风险结构重写。
- **Python SDK 注册表缓存**：`commands.registry()` 返回可变字典结构，缓存会改变调用方可变语义并引入跨调用污染风险，保留原实现；最终 0.839 vs 1.118 ms/op 的差异视为环境噪声。
- **PNG 压缩级别/滤镜调整**：会改变输出 PNG 字节或编码行为，可能影响既有输出保真与对比基准，未在无实测收益证明前采用。
- **CLI LTO/strip 等构建配置**：未做编译耗时/包体与运行时的完整对照，且会拉长本任务构建时间，未纳入；CLI 启动基准无代码改动，6.78 vs 7.33 ms/op 视为噪声。
- **host `dispatch` 减少 `req.clone()`/响应克隆**：单项在 20µs 量级，收益小、改动面涉及请求生命周期与幂等缓存，风险收益比不足，未改。

## 回归验证结果（优化后）

- 全 workspace（除 viewer 串行运行）：
  `CARGO_BUILD_JOBS=1 cargo test --workspace --exclude studio-viewer -- --test-threads=1` → 所有测试二进制 **0 failed**（合计 118 passed，含新增 `tri_acceleration_matches_bruteforce`）。
- viewer 单独串行：
  `CARGO_BUILD_JOBS=1 cargo test -p studio-viewer --test viewer -- --test-threads=1` → **4 passed, 0 failed**。
- Python SDK：`python3 -m unittest discover -s sdk/python/tests` → **Ran 6 tests, OK**。
- `python3 scripts/verify.py` → **PASS**（`Snapshot: 371 records, 0 mismatches`，`Lilia: 24 layers, 5 embedded references`）。
- 未修改受 `SHA256SUMS.txt` 保护的文件（未改 `docs/TASKS.md`），未动子模块固定版本，未覆盖 `output/Lilia-Contact.humanoit`，仓库根无新增演示产物。

## 如实限制

- 测量在 Linux 云主机（约 2 核 / 4GB、无 GPU）上完成，非真机、无 GPU 渲染实测；数值只代表该环境与 release 构建。
- 基准为单次运行的 median/P95；小型操作（协议 ~µs、冲突检查 ~5µs、host 明细 ~10µs）受调度噪声影响，变化百分比仅作趋势参考，不能据此宣称收益。
- `host.metrics_snapshot_persist` / `host.checkpoint_atomic_write` 两项在初始基线文件生成后才加入，优化前数值取自 step2 同一基准实现；不存在更早的原始基线。
- `studio-revisions` 的磁盘持久化（fork/edit/commit 每次 load/save）未单列磁盘 IO 基准，紧凑 JSON 对它的收益由 `geometry.write_atomic_read_60_objects` 与 `creators.lantern_pipeline` 间接体现；未测量编译/测试工作流耗时。
- 未运行真机/GPU 实测，也未覆盖子模块内 viewer 的原生渲染端；`studio-bench` 的 Python SDK 基准通过 `python3` 子进程执行，import 耗时仅记录在 note 中，未单独输出 `python_sdk.import_time`。
