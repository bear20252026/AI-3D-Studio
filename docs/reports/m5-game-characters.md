# M5 游戏角色报告

状态：**程序化几何 + ThreadFit 接触 / 压力测试框架已完成 Linux 单测与 CLI 端到端；真实人体资产、真实布料/骨骼物理与真机渲染未做（如实标注）**。
分支：`m5/game-characters`（随后合入 `main`）。

## 交付内容（新 crate `crates/studio-characters`）
- **程序化角色**（`build_character`）：身体盒体、10 根手指骨骼（左右手 × thumb/index/middle/ring/pinky）与 10 个手指网格、动态骨骼 `bone:hair / wing_l / wing_r / tail`、服装骨骼 `bone:chest / coat`；材质 skin/hair/feather/cloth；产出可校验的 `GeometryDocument`。
- **服装 / 附件目录**（`garment_catalog`，6 件，按体型缩放）：`obj:hair`（hair）、`obj:wing_l`/`obj:wing_r`（wings）、`obj:tail`（tail）、`obj:inner_shirt`（inner）、`obj:outer_coat`（outer）；每件绑定对应骨骼。
- **独立穿脱**（`CharacterBuild::{equip, unequip, objects, pairs}`）：只增删指定件；`objects()` 仅包含已装备件；`pairs()` 生成身体×各件 + 各件两两对（头发/翼/尾/多层衣物双向碰撞）。
- **动态骨骼与动作驱动**（`apply_frame_motions`）：骨骼位移 + 头发/双翼/尾静止姿态确定性摆动；`CharacterAction{name, frames, motions, held_out}`。
- **ThreadFit 接触投影**（`solve_contacts`）：逐迭代检测对象对穿透，将服装/附件沿远离对方质心方向推出；两件服装之间双向分摊推开，身体与服装只推服装；参数 `ThreadFitTuning{margin, iterations, push_fraction}`。
- **穿透残留报告**（`simulate_action` / `run_character_stress`）：每个动作同时输出 raw（未求解）与 solved（求解后）`SequenceCollisionReport`，包括相交三角形、持续帧、最大穿透深度、受影响顶点、最差帧 PNG；报告落盘 `stress-report.json`。
- **十指动作**（`ten_finger_action`）：10 根手指骨骼各自驱动对应手指网格，检查全部移动、位移、全有限值、手指间无额外接触。
- **调参 / 保留动作分离**：`standard_actions()` 给出 calibration = `walk`, `turn`；held-out（未用于调参）= `jump`, `spin`, `sit`；`tune_on_calibration` 只在 calibration 上枚举 margin `[0, 0.01, 0.02, 0.04, 0.08]` 选择，再在 held-out 上评估。
- **体型**：`BodyType::{Slim, Standard, Heavy}`（宽/厚系数 0.8 / 1.0 / 1.35），同一套衣服和动作对照残留。
- **统一命令层**新增 `character.stress`（local）与 `character.ten_fingers`（local），共 30 条命令，CLI/MCP/Python SDK 共用。

## 实测结果（Linux 云主机）
- `cargo test -p studio-characters -- --test-threads=1`：**4 passed, 0 failed**
  - `build_has_ten_fingers_and_catalog_items`：10 骨骼/10 网格、6 件目录含 hair/wing/tail/inner/outer、全装备顶点全有限、十指 10/10 移动、手指间接触 0；
  - `independent_equip_and_unequip`：穿 hair+双翼→脱 hair 不影响双翼；重复脱返回 false；不存在的件报错；脱 wing_l 不影响 wing_r/tail；
  - `bidirectional_collision_detection_is_order_independent`：身体×外衣正反顺序三角形对/相交数/深度一致；pairs 包含身体×外衣、inner×outer、wing_l×tail；
  - `threadfit_solver_reduces_penetration_and_stress_report_is_reproducible`：所有 5 动作原始均有穿透且求解后不更差、至少一动作残留归零、每动作最差帧 PNG 存在；3 体型结果可区分且 JSON 重载一致。
- CLI 端到端 `studio tool character.stress`（实际数据，输出 9 张最差帧 PNG，`character.ten_fingers` 移动 10 指、最大位移 0.0652、全有限、额外接触 0）：

| 体型 | 选用 margin | jump 残留（三角/持续帧/深度/受影响顶点） | spin 残留 | sit 残留（三角/持续帧/深度/受影响顶点） |
|---|---|---|---|---|
| slim | 0.02 | 21 / 1 / 0.2634 / 45 | 0 / 0 / 0 / 0 | 23 / 3 / 0.7845 / 47 |
| standard | 0.00 | 12 / 2 / 0.3360 / 24 | 0 / 0 / 0 / 0 | 21 / 2 / 0.6796 / 45 |
| heavy | 0.00 | 23 / 1 / 0.8220 / 47 | 0 / 0 / 0 / 0 | 11 / 1 / 0.2846 / 23 |

（raw 未求解时 jump/sit 相交三角形均为 50、spin 47；求解后 spin 全部归零，jump/sit 仍存在残留，说明 6 次固定迭代/单方向质心推出对大幅度动作不足以完全消除穿透——如实记录为残留，不宣称通过。）

## 未完成 / 限制（如实）
- 网格为程序化盒体，**不是真实人体 / 布料 / 头发 / 羽翼资产**；接触求解是几何投影启发式，非物理引擎布料/刚体求解。
- ThreadFit 在极端动作（jump/sit）下仍有残留穿透（见上表），未实现三角面级自碰撞剔除、连续碰撞检测（CCD）或体积保持。
- 未在 BEAR 真机 / 游戏引擎中渲染，未做 30 分钟压力或真实换装资源加载。
- 未修改 `docs/TASKS.md`（受 `SHA256SUMS.txt` 校验保护）。
