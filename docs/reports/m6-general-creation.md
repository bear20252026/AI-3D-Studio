# M6 通用创作报告

状态：**程序化非人物件端到端流程 + 生成器注册/复用机制已完成 Linux 单测与 CLI 端到端；原生渲染候选仅做方案研究，未实测（如实标注）**。
分支：`m6/general-creation`（随后合入 `main`）。

## 交付内容（新 crate `crates/studio-creators`）
- **生成器注册 / 复用机制**（`CreatorRegistry` + `CreatorGenerator` trait）：
  - `register(Arc<dyn CreatorGenerator>)`（空 id / 重复 id 拒绝）、`get`、`list`、`generate`、`generate_document`；
  - 生成器只通过 `GeometryDocument` API（`add_material` / `add_object`）写入，并统一经 `GeometryDocument::validate` 校验；
  - 可注入自定义生成器（单测注册 `test-pyramid` 验证注册、调用计数、复用一致性）。
- **内置非人物件生成器**：
  - `lantern`（六角铜制提灯：底座 + `segments` 边棱柱灯身 + 锥形顶盖 + 双立柱与横梁提环；材质 `mat:lantern_brass` / `mat:lantern_glass`；参数 `scale` 0.05..100、`segments` 3..64 校验）；生成结果 186 顶点 / 82 三角形，包围盒 `[-0.34, 0, -0.32] .. [0.34, 1.215, 0.32]`；
  - `chair`（木椅：座面 + 四腿 + 靠背；参数 `scale`、`leg_height`）；材质 `mat:wood`。
- **端到端创作流程**（`run_creation_pipeline`）：
  1. 生成几何 → `validate` → 原子写盘 `creation/<id>/<id>.geom.json` → `GeometryDocument::read` 重载等比；
  2. revision 单一写端：`ensure_init` → fork `cand-<id>-base` → 以对象 payload 调用 `edit_object`（带骨骼依赖）→ `commit` 得到 committed revision 与对象哈希；
  3. variant 候选：按 `variant_scale`（默认 1.15）缩放对象顶点，带 `base_object_hash` 乐观基准 fork + `edit_object` + `commit`，记录变化顶点数与哈希；
  4. `rollback_to(committed_revision)` 生成新 revision，校验 `rolled_back_to`、对象仍存在、对象哈希等于 committed 哈希、整套 revision 状态与 committed 完全相等；
  5. 非法候选：写入越界索引，经 `studio_validation::document_from_state` 几何校验拒绝（错误包含越界索引信息），调用 `rollback_candidate` 清理编辑并验证候选记录仍保留可追溯；
  6. 无头多视角渲染（正/背/侧 256×256）+ variant 渲染 + 回退后渲染 + variant vs rollback 图像 diff；记录软件渲染耗时；报告落盘 `creation-report.json`、汇总经 `creation.pipeline` 返回。
- **统一命令层**新增 `creation.generators`（local）、`creation.pipeline`（local, mutating），共 32 条命令，CLI / MCP / Python SDK 共用 `commands.json`。

## 实测结果（Linux 云主机）
`cargo test -p studio-creators -- --test-threads=1`：**4 passed, 0 failed**
- `registry_builtins_custom_registration_and_reuse`：内置 lantern/chair 可列出；重复注册拒绝；自定义 `test-pyramid` 注册后生成成功且调用计数 1；lantern 两次独立生成文档完全一致（复用确定）；不存在生成器 / 非法 `segments=2` / 负 `scale` 均报错；
- `lantern_and_chair_geometry_validate_and_roundtrip`：两生成器产物 validates、顶点/三角数 > 20、包围盒有限、对象引用的材质均存在、写盘重载完全相等；
- `full_pipeline_generate_validate_candidate_rollback_render`：几何 valid、roundtrip、committed != variant 哈希、变化顶点 > 0、rollback 新 revision、`rolled_back_to=committed`、对象哈希恢复且状态相等、非法候选被拒（错误含“越界”）且候选保留、3+3 张多视角 PNG 存在且像素覆盖 > 500、variant vs rollback diff 非空并落盘、报告可重载。
- `chair_pipeline_is_generator_agnostic`：同一流程换用 chair 生成器同样通过校验 / 候选 / 回退 / 渲染 diff。

CLI 端到端（`studio tool creation.pipeline` / `creation.generators`）：

| 项 | lantern（segments=6, variant_scale=1.2） | chair（leg_height=0.5, variant_scale=1.1） |
|---|---|---|
| geometry_valid / roundtrip_equal | true / true | true / true |
| revision 流 | main → rev-1 (committed) → rev-2 (variant) → rev-3 (rollback→rev-1) | 同流程通过 |
| variant_changed_vertices | 161 | — |
| committed / rolled_back 对象哈希 | `eea4b7d4…af7bc6`（一致） | — |
| rollback_state_equals_committed | true | true |
| 非法候选 | `cand-lantern-invalid` 被拒：`对象 obj:lantern indices 越界: 999999 >= 186`，候选保留 | 被拒 |
| variant vs rollback 图像 diff | 6306 / 65536 像素（9.62%）不同 | 5110 像素不同 |
| 多视角渲染像素覆盖（front/back/side） | 5174 / 8214 / 6037 | — |
| 软件渲染耗时（7 张 256×256 PNG） | 92.42 ms | — |

## 可选原生渲染候选研究（未实测，仅方案对照）
当前 `studio-validation` 使用纯 Rust 软件光栅器（z-buffer + 兰伯特光照），实测 256×256 共 7 张图 92.42 ms（单机 Linux 云主机 CPU，单线程，包含 PNG 编码与落盘）；所有能力为实测数据，**原生/GPU 渲染候选均未在本环境实测**，下表除“软件光栅器”列外均为待验证方案假设，不代表已有结果：

| 候选方案 | 保真度（相对游戏/原版外观） | 性能关注点（待实测） | 主要依赖 / 风险 | 当前状态 |
|---|---|---|---|---|
| 现有软件光栅器 | 低-中：无 PBR、阴影、抗锯齿、透明 | 已实测约 92 ms / 7 张 256²；复杂度随像素×三角形线性增长，高分辨率/大网格会明显变慢 | 纯 Rust + `image` PNG，跨平台无 GPU 依赖 | 已实现并用于 M4–M6 |
| 无头 GPU（wgpu / wgpu-hal + EGL/ANGLE 离屏） | 中-高：可接近引擎 PBR/后处理 | 需测初始化耗时、每帧提交/回读（readback）与并发稳定性；云主机通常无 GPU | 依赖 Vulkan/Metal/D3D12 或软件适配器；设备丢失、驱动差异 | 未实现、未实测 |
| Blender 无头（`--background` EEVEE / Cycles） | 高：接近美术预览/离线渲染 | 启动开销大（秒级）；Cycles CPU 渲染慢；需控制场景导入与资产同步 | 外部 Blender 版本/插件、授权与 CI 体积 | 未实现、未实测 |
| 浏览器 WebGL 截帧（现有 BEAR 真机链路） | 最高（真实引擎外观） | 依赖真机 GPU 与页面就绪；M1 已遇到 capture 超时/worker fault 问题 | 仅 Windows/BEAR 真机可用，CI 不可复现 | 未在本轮实测 |
| 原生引擎插件 / 离线路径追踪 | 最高 | 开发与集成成本最高；帧耗时需逐场景测量 | 引擎版本绑定、调试成本 | 仅研究，不排期 |

建议后续实测顺序：先在 BEAR 真机测浏览器 WebGL 截帧作为保真基准；再在带 GPU 的 Linux 机器上以同机位/同分辨率对角 wgpu 离屏与 Blender EEVEE，指标为单帧 P50/P95 耗时、显存/内存峰值、PNG 与真机基准的像素/感知差异；在此之前不宣称任何原生渲染性能或保真优势。

## 未完成 / 限制（如实）
- 原生渲染候选只完成上述方案对照，**没有任何原生/GPU/Blender 实测数据**。
- 程序化模型为几何合理但简化的盒/棱柱/锥体组合，无 UV 展开贴图、无法线平滑、无骨骼绑定；未与真实美术资产或原画做保真对照。
- 创作流程的“非法候选”演示由越界索引触发几何校验拒绝；revision 存储层本身不校验几何（保持 M3 语义）。
- 未修改 `docs/TASKS.md`（受 `SHA256SUMS.txt` 校验保护）。
