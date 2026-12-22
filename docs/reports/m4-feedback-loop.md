# M4 反馈循环报告

状态：**代码 + Linux 单测 / CLI 端到端模拟验证完成；真机外观保真与外部视觉服务未实测（如实标注）**。
分支：`m4/feedback-loop`（随后快进合入 `main`）。

## 交付内容

### 新 crate `crates/studio-validation`
- **原画机位 / 相机对齐**（`camera.rs`）：`CameraSpec`、`canonical_views`（front / back / side，带 `art_reference`）、`align_camera`（位置 / 目标点 / FOV / up 向量容差比较，返回 `CameraAlignment{aligned, position_delta, target_delta, fov_delta, reasons}`）。
- **多视角无头渲染**（`camera.rs`）：纯 Rust 软件光栅器（透视投影、z-buffer、兰伯特光照、材质基色/对象色），`render_document_png` / `render_mesh_png` 输出 PNG、SHA-256、覆盖像素数、绘制三角形数。不依赖 GPU / 浏览器。
- **修改前后对比**（`diff.rs`）：
  - `diff_images`：PNG 逐像素差异（变化像素、占比、平均/最大通道差、变化包围盒、diff 图输出）；
  - `diff_mesh`：顶点数 / 索引数、顶点增删移动与最大位移、索引拓扑变化、法线 / UV / 材质 / 蒙皮变化、对象增删；
  - `collision_delta`：碰撞报告前后差值与 `improved_or_equal`。
- **网格 / 几何检测**（`mesh.rs`）：`detect_pair` / `detect_scene` / `evaluate_sequence`；检测三角形-三角形相交（边穿三角 + 共面点含）、顶点落入闭合网格内部；输出相交三角形数、三角形对、持续帧最大长度与帧区间、穿透深度代理量、受影响顶点（按 `object#idx`）、最差帧选择并保存最差帧 PNG。
- **视觉评审接口**（`visual.rs`）：`VisualReviewer` trait；`UnconfiguredVisualReviewer` 未配置服务时返回 `status=not_executed`、`executed=false`、明确 `reason`；`StaticVisualReviewer` 输出 `VisualIssue{object_id, view, location, region[0..1], severity, description, suggestion}` 并过滤未知对象 ID。视觉评审状态与几何检测状态在报告中分开记录。
- **反馈轮次引擎**（`feedback.rs`）：`evaluate_feedback_round(manager, candidate_id, reviewer, config)`：
  1. 每轮从磁盘重新加载最新 revision / 候选视图（基准 + 候选 edits），重建并校验几何文档，落盘 `baseline.geom.json` / `candidate.geom.json`；
  2. 相机对齐检查；
  3. 对每个视角重新渲染基准与候选 PNG（不复用旧轮次图），生成 diff 图；
  4. 原动作 + 保留动作（`ActionSpec{name, frames, moving_object, total_offset, retained}`）复测碰撞；保留动作默认不得相对基准退化；
  5. 几何判定独立给出 `geometry_detection{status:"executed", passed, reasons, ...}`；
  6. 视觉评审独立给出 `visual_review{status, reason, issues}`，`visual_pass` 为 `null`（未执行）或布尔；阻断级（high/critical/blocking）视觉问题导致拒绝；
  7. 通过则 `decision="accepted"`；失败则调用 `rollback_to(基准 revision)` 生成回滚 revision（`decision="rolled_back"`，候选记录保留可追溯/可回退），并落盘 `feedback-report.json` 与 `feedback-report-roundNN.json`。

### 统一命令层（CLI / MCP / Python SDK 共享 `commands.json`）
新增 3 条命令（总计 28 条，自动出现在 `studio commands`、`studio-mcp tools/list`、Python SDK `load_commands()`）：
- `feedback.round`（local, mutating）：参数 `store`/`revisions_path`、`candidate_id`、`output_dir`、`round`、`width/height`、`pairs`、`actions`、阈值 `max_intersecting_triangles/max_persistent_frames/max_penetration_depth`、`retained_must_not_regress`、`require_visual_review`、可选 `visual_issues`（静态评审输入）。
- `feedback.render`（local）：几何文档多视角无头渲染 + 对齐检查。
- `visual.status`（local）：返回 `status=not_executed`、`reason`、是否配置端点。

## 实测结果（Linux 云主机）

`cargo test -p studio-validation -- --test-threads=1`：**10 passed, 0 failed**
- `camera`：front/back 渲染 PNG SHA 不同、像素覆盖 > 100、机位对齐通过/偏移 0.25 被拒；
- `diff`：图像/网格 diff 检出变化，相同输入 `identical=true`，diff 图落盘；
- `mesh`：重叠盒相交（三角数 > 0、深度 > 0）、分离盒无碰撞、完全包含网格 8 个内点受影响、序列 3 帧持续 + 最差帧 PNG；
- `visual`：未配置 `status=not_executed` + reason；静态评审过滤未知对象并输出位置/对象 ID/修改建议；
- `feedback`：
  - 干净候选：`accepted`，几何 passed，视觉 `not_executed` + reason，3 视角 PNG/diff，保留动作 `idle` 复测；
  - 坏候选：几何失败 + 静态视觉（medium 非阻断）记录，`rolled_back`，自动生成回滚 revision，几何状态回到基准位置（斗篷 min_y=1.9），失败候选 `cand-bad` 保留；
  - `require_visual_review=true` 且无服务：几何 passed 但决策 `rolled_back`，原因明确为视觉评审未执行。

CLI 端到端（`studio tool feedback.round`，经 `commands.json` → `execute_local`）：
- `cand-bad`（斗篷 y=0.8，持续重叠 3 帧）：`decision=rolled_back`、`rollback_revision=rev-2`、`geometry_status=executed`、`geometry_passed=false`、`visual_review_status=not_executed` + 原因；输出 13 张 PNG（baseline/candidate/diff 各 3 视图 + worst_frame）；图像差异 3300/27648 像素（0.1194），3 视图均不同；
- `cand-good`（斗篷 y=3.4）：`decision=accepted`、`geometry_passed=true`、`visual_review_status=not_executed`、网格移动顶点 8；
- `feedback.render`：96×96 正/背/侧 3 图，`all_aligned=true`；
- `visual.status`：`not_executed`。
- `cargo test -p studio-commands -- --test-threads=1`：MCP 测试通过（tools/list 数 = registry 数）；Python SDK 6/6 通过（CLI 与 SDK 命令定义一致）；`python3 scripts/verify.py` PASS（371 records, 0 mismatches）。

## 未完成 / 限制（如实）
- 视觉评审：仅提供 trait、未配置实现与静态 stub；**未接入任何真实视觉模型服务**，配置 `STUDIO_VISUAL_REVIEW_ENDPOINT` 后仍如实返回 `not_executed` 并说明离线构建未接入。
- 渲染为软件光栅器，无 PBR 材质/阴影/抗锯齿，**不等价于原版 WebGL/游戏引擎外观**；与原画机位对齐仅基于 `CameraSpec` 数值容差，未做真实原画像素级对照。
- 穿透深度为几何代理量（相交三角形平面穿越深度 + 内部顶点到表面距离），非物理求解器输出；持续帧按动作帧序号连续计。
- 未在 BEAR 真机 / 真实角色资产上运行；未修改 `docs/TASKS.md`（受 `SHA256SUMS.txt` 校验保护）。
