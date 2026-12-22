# Phase 1 · Native Fast Loader（`studio-scene`）报告

状态：**Phase 1 实现完成；本机 Linux release 实测三项门限全部通过；`scripts/verify.py` PASS；`studio-scene` 5 个集成测试 debug/release 均通过。**

- 分支：`rust-native/scene`
- 基线提交：`7fdc1ef`
- 工作目录：独立 git worktree `rust-native-wt/scene`（main 工作区未修改）
- 日期：2026-12-23
- 环境：Linux x86_64（内核 6.6.95），2 CPU，4032 MB 内存，无 GPU；Rust `1.100.1`，Cargo `1.100.1`；`CARGO_BUILD_JOBS=1`，release 构建。

## 1. 交付物清单

| 路径 | 说明 |
|---|---|
| `crates/studio-scene/` | 新增 workspace 成员：原生快速场景加载器（core 跨平台纯 Rust，无平台特定 `cfg`） |
| `crates/studio-scene/src/lib.rs` | 高层 API：`load_humanoit` / `load_glb` / `load_usd` / `load_auto` / `export_glb`、缓存包装与进度 |
| `crates/studio-scene/src/model.rs` | 可复用场景模型：`SceneDocument` / `SceneMesh` / `SceneMaterial` / `SceneSkeleton` / `SceneSkin` / `SceneMorphTarget` / `SceneAnimation` / `SceneAttachment` / `SceneContract` / `LoadProgress` / `CacheOptions` |
| `crates/studio-scene/src/humanoit.rs` | `.humanoit` 只读导入（复用 `studio-project` 归档校验），rayon 并行构建网格 |
| `crates/studio-scene/src/gltf.rs` | glTF 2.0（`.glb` / `.gltf`）只读导入 |
| `crates/studio-scene/src/glb_export.rs` | 最小手写 GLB 导出（不依赖 gltf-rs 写出路径） |
| `crates/studio-scene/src/usd.rs` | OpenUSD 只读导入（`usd-openusd` feature，默认启用） |
| `crates/studio-scene/src/cache.rs` | SHA-256 键控 `.studio-cache` mmap 缓存：版本 / 哈希校验 / 原子写 |
| `crates/studio-scene/src/blend.rs` | 无头 Blender `.blend → .glb` 可选子进程桥接；未检测到 Blender 时返回明确错误 |
| `crates/studio-scene/src/bin/scene_bench.rs` | 可重复基准二进制（冷/暖加载耗时、峰值 RSS、门限判定、JSON 输出） |
| `crates/studio-scene/src/tests.rs` | 集成测试：真实归档只读、GLB 往返、USDA 图层合成、缓存命中/篡改/版本失效、Blender 降级 |
| `tools/blender/export_glb.py` | 无头 Blender 导出驱动脚本（运行期由桥接写入临时目录调用；未拷贝 Blender 源码） |
| `scripts/bench-scene.sh` | 一键复跑基准脚本 |
| `crates/studio-project/` | 旧 crate 原样保留，未改；既有 2 个测试继续通过（兼容保留） |

workspace `Cargo.toml` 新增成员 `crates/studio-scene` 与共享依赖；`Cargo.lock` 随新依赖更新。

## 2. `.humanoit` 字段核对（只读检查 `output/Lilia-Contact.humanoit`）

归档 8,000,605 字节（压缩），解压 14,249,728 字节，7 个条目：`project.json`、`wardrobe.json`、`assets/<sha256>` ×5。
归档 SHA-256：`4cd3e96b4fb3d62b1fb594d780a054740aa6598be720d965a37fbcd5d6e0a39a`（加载前后一致）。

| Issue #13 要求字段 | 归档中是否存在 | Phase 1 映射 / 处理 |
|---|---|---|
| mesh（positions / indices） | 存在：24 个衣柜条目，156 个 part，196,920 顶点，358,398 三角形 | 映射为 `SceneMesh.vertices` / `indices` |
| normals | **不存在**（part 仅 `positions`/`indices`/`region`） | 留空；契约 `normals_embedded = false`，列入 `unsupported` |
| UV | **不存在** | 留空；契约 `uvs_embedded = false` |
| PBR materials | 存在：`regions.<r>.material` 含 `color` / `opacity` / `roughness` / `metalness` / `shader` | 映射为 `SceneMaterial`（base_color / metallic / roughness / opacity / shader） |
| textures | 字段存在但样本为空串（`colorMap`/`normalMap`/`roughnessMap`/`opacityMap`/`occlusionMap`） | `SceneMaterialMaps` 留空；契约 `textures_embedded = false` |
| skeleton | **不存在** | 契约 `skeleton_embedded = false`；未臆造骨架 |
| skin weights | **不存在** | 契约 `skin_weights_embedded = false` |
| morph targets / blendshapes | **不存在** | 契约 `morph_targets_embedded = false` |
| 参考图附件 | 存在：5 个 `assets/<sha256>`，文件名即 SHA-256，已逐个校验 | 映射为 `SceneAttachment`（id / sha256 / bytes） |
| 项目元数据 | 存在：`name` / `version` / `preset` / `engine` / `look.renderStyle` / `look.animeFace` / `wardrobeHash` 等 | 进入 `SceneSource` 与契约备注；未在模型内展开全部参数 |

适配器契约（`SceneContract`）对每个缺失维度给出布尔标记与文字说明，并在 `unsupported` 列表明确：runtime skeleton / bind pose、per-vertex skin weights、morph targets / blendshapes、vertex normals、UV coordinates、embedded texture maps、animation curves。

## 3. API 设计（供后续 `studio-render` / `studio-viewer` / `studio-commands` 复用）

```rust
// 加载器（opts: &CacheOptions，progress: &mut dyn FnMut(LoadProgress)）
studio_scene::load_humanoit(path, &opts, &mut progress) -> Result<SceneDocument, SceneError>
studio_scene::load_glb(path, &opts, &mut progress)      // .glb / .gltf
studio_scene::load_usd(path, &opts, &mut progress)      // .usda / .usdc / .usdz
studio_scene::load_auto(path, &opts, &mut progress)     // 按扩展名分派；.blend 返回明确错误
studio_scene::export_glb(&doc, path) -> Result<u64, SceneError>
studio_scene::blend::convert_blend_to_glb(blend, out_dir, &mut progress) -> Result<PathBuf, SceneError>
studio_scene::find_blender() -> Option<PathBuf>
```

- 模型为纯数据 + Serde 可序列化；不持有渲染上下文、不绑定平台 API。
- `LoadProgress { phase: LoadPhase, percent: u8, message: String }`，percent 0–100 单调递增；阶段：`ReadSource / Verify / Parse / BuildMeshes / BindMaterials / CacheLookup / CacheStore / Finalize / Done`。
- `CacheOptions { enabled, cache_dir, schema_version, max_source_bytes }`。
- 错误统一为 `SceneError { code, message }`，稳定错误码便于上层按分支处理。
- core 内无 `#[cfg(target_os = ...)]`；唯一子进程调用是可选的 Blender 桥接（见 §7）。

## 4. 格式支持边界

### 4.1 glTF 2.0（`.glb` / `.gltf`）

导入保留：网格位置 / 索引 / 法线 / TEXCOORD_0；PBR（baseColorFactor / metallicFactor / roughnessFactor / doubleSided / alphaMode）；骨骼关节与 JOINTS_0 / WEIGHTS_0 蒙皮；morph target 位置/法线差量；动画摘要（通道数、采样器数，不烘焙曲线）；贴图 URI / 图像索引记录。

Phase 1 边界：
- 贴图像素不解码、不内嵌为 attachment；
- 骨骼父级关系在本 `gltf-rs` 版本未暴露，`SceneBone.parent = None`，不猜测层级；
- 动画只保留计数与元数据，不烘焙关节轨迹；
- 外部 `.bin` 按兄弟路径读取；`data:` URI 内嵌 buffer 跳过；
- 导出（`export_glb`）保留网格 / 索引 / 法线 / UV / 材质因子；骨骼、蒙皮、动画、morph 差量、贴图像素不烘焙进 GLB（导出 JSON `extras.note` 标注）。

### 4.2 OpenUSD（`.usda` / `.usdc` / `.usdz`）

默认经纯 Rust MIT 依赖 `openusd` 0.9.0 打开 Stage，复用其图层合成（subLayers / references / payloads）；遍历 `Mesh` prim，读取 `points` / `faceVertexIndices` / `normals` / `primvars:st`。图层合成告警进入契约备注。

Phase 1 边界：
- 不做 n-gon 三角化（`faceVertexCounts` 未参与展开）；
- 不读取 UsdSkel 骨架 / 蒙皮权重、不解析材质贴图、不读取动画剪辑；
- 关闭 `usd-openusd` feature 时返回 `usd_disabled` 错误，不静默降级。

### 4.3 Blender `.blend`

`.blend` 为 Blender 私有格式，加载器不直接解析；桥接在检测到 Blender 时执行：
`blender --background <file.blend> --python <临时驱动脚本> -- <out.glb>`。驱动脚本 `tools/blender/export_glb.py` 仅调用 Blender 自带 `bpy.ops.export_scene.gltf`，**未拷贝任何 Blender（GPL）源码进 Rust crate**；产物为独立 GLB，不修改原 `.blend`。

本机未安装 Blender（`which blender` 为空），桥接返回 `blender_not_found` 错误并给出安装提示；未在本机完成端到端 BLEND→GLB 实测。

## 5. 缓存协议（`.studio-cache`）

- 键：**来源文件内容 SHA-256**（非路径）；同一份内容换路径仍命中，内容改动后旧条目自然失效。
- 目录：`CacheOptions.cache_dir`，缺省临时目录 `studio-scene-cache`；文件名 `<sha256>.studio-cache`。
- 二进制布局（小端）：

  | 偏移 | 长度 | 内容 |
  |---|---|---|
  | 0 | 8 | magic `SCNCACHE` |
  | 8 | 4 | schema 版本（u32，绑定 `SCENE_SCHEMA_VERSION`） |
  | 12 | 1 | 来源格式序号 |
  | 13 | 32 | 来源 SHA-256 |
  | 45 | 8 | 载荷长度（u64） |
  | 53 | 32 | 载荷 SHA-256 |
  | 85 | N | 载荷（`SceneDocument` JSON） |

- 读取：mmap 只读映射 → 校验 magic / schema 版本 / 来源哈希 / 载荷哈希 → 反序列化；任一不符判未命中（不报错）。
- 写入：序列化 JSON → 临时文件 → `fsync` → `rename` 原子替换；超限文件（`max_source_bytes`，默认 512 MiB）跳过缓存。
- 实测缓存条目（Lilia）：25,653,052 字节，载荷 25,652,967 字节，载荷哈希校验通过；文档 156 网格 / 196,920 顶点。

## 6. 实测门（Linux 本机真实测量）

复跑命令：

```bash
export PATH="$HOME/.cargo/bin:$PATH"
CARGO_BUILD_JOBS=1 cargo build --release -p studio-scene
./target/release/studio-scene-bench \
    --input "$PWD/output/Lilia-Contact.humanoit" \
    --cache-dir /tmp/studio-scene-bench-cache \
    --iters 3 --json-out /tmp/studio-scene-bench.json
# 或一键脚本: scripts/bench-scene.sh
```

基准口径：冷加载 = 缓存禁用，从原归档读取 + 解析；暖加载 = 先填充缓存后命中缓存读取；峰值 RSS 取 `/proc/self/status` 的 `VmHWM`。

### 第 1 次 release 测量

| 指标 | 样本 (ms) | 中位数 | 门限 | 判定 |
|---|---|---:|---:|---|
| 冷加载 | 878.99 / 335.03 / 212.96 | 335.03 ms | < 3000 ms | ✅ 通过 |
| 暖加载 | 178.72 / 167.97 / 171.04 | 171.04 ms | < 500 ms | ✅ 通过 |
| 峰值 RSS（冷 / 暖） | — | 128.0 / 134.1 MB | < 1500 MB | ✅ 通过 |

场景统计：156 网格 / 196,920 顶点 / 358,398 三角形 / 24 材质 / 5 附件。

### 第 2 次 release 测量（脚本复跑）

| 指标 | 样本 (ms) | 中位数 | 门限 | 判定 |
|---|---|---:|---:|---|
| 冷加载 | 530.0 / 360.0 / 223.0 | 360.49 ms | < 3000 ms | ✅ 通过 |
| 暖加载 | 192.0 / 181.0 / 162.0 | 180.93 ms | < 500 ms | ✅ 通过 |
| 峰值 RSS（冷 / 暖） | — | 127.5 / 134.4 MB | < 1500 MB | ✅ 通过 |

说明：
- 冷加载首样本最高（879 ms / 530 ms）反映页缓存未热；中位数受系统噪声影响，两次均远低于 3000 ms 门限。
- 暖加载 ~170–180 ms 主要为缓存 JSON 反序列化开销（载荷 25.6 MB）；门限 500 ms 内通过。
- 测量值仅代表本机 2 CPU / 4 GB 无 GPU 环境；换机/换硬件需复跑脚本，不套用本报告数字。
- 加载过程不启动浏览器、不启动 worker 子进程；`std::process::Command` 仅出现在 `blend.rs` 的可选 Blender 桥接路径。

## 7. OpenUSD 选型评估

| 维度 | `mxpv/openusd`（crates.io `openusd`） | `FloatyMonkey/openusd-rs`（crates.io `openusd-rs`） |
|---|---|---|
| 许可证 | MIT | Apache-2.0 |
| crates.io 最新版本 | 0.9.0 | 0.1.0（仅一个发布版本） |
| Rust 要求 | 1.96+（本机 1.100.1 可编译） | 未标注稳定线 |
| 格式覆盖 | USDA / USDC / USDZ；subLayer / reference / payload / variant / 继承等图层合成；README 称文本/二进制解析与合成对照 AOUSD Core 规范基线通过 | 文本 USDA / 二进制 USDC 读取 + 基础合成；早期阶段，API 预期变动 |
| 纯 Rust / C++ 依赖 | 是，无 C++ 依赖 | 是，无 C++ 依赖 |
| 本机验证 | 已加入依赖并在本 worktree release/debug 编译通过；集成测试用双层 USDA 验证 Mesh 读取与 subLayer 合成 | 未接入；仅做线上评估 |

结论：Phase 1 采用 `mxpv/openusd`（MIT，版本与成熟度更高），以 `usd-openusd` feature 形式接入（默认启用，可关闭）；`openusd-rs` 记录为备选观察项。两者均非 GPL，未引入 GPL 依赖。

## 8. 测试与验证结果

- `cargo test -p studio-scene`（debug）：5 passed，0 failed。
- `cargo test -p studio-scene --release`：5 passed，0 failed。
- `cargo test -p studio-project`：2 passed，0 failed（旧 crate 兼容回归）。
- `cargo check --workspace`：通过，其他 crate 编译未受影响。
- `python3 scripts/verify.py`：`Snapshot: 371 records, 0 mismatches`；`Lilia: 24 layers, 5 embedded references`；**PASS**。
- 保护文件核对：`SHA256SUMS.txt` 未修改；子模块版本未改动；`output/Lilia-Contact.humanoit` 加载前后 SHA-256 均为 `4cd3e96b…e0a39a`，字节一致。

测试清单：
1. 真实 Lilia 归档只读映射（156 网格 / 24 材质 / 5 附件 / 196,920 顶点 / 358,398 三角形；缺失维度契约标记；只读哈希不变；进度单调收尾 100）。
2. 手写立方体 → GLB 导出 → 重新加载往返（顶点 / 索引 / 法线 / UV / 材质因子存活）。
3. 双层 USDA：根层 + subLayer 两个 Mesh 读取与合成。
4. 缓存命中；载荷篡改 → 未命中；schema 版本不符 → 未命中。
5. Blender 桥接在文件缺失 / 无 Blender 环境下干净报错，不 panic。

## 9. 证据等级

| 结论 | 等级 | 依据 |
|---|---|---|
| Lilia 归档字段存在性 / 计数 | 直接证据 | 只读解析真实归档 + 测试断言 + verify.py |
| 冷/暖加载耗时与峰值 RSS | 直接证据 | 本机 release 基准两次实测，JSON 输出留档 |
| GLB 往返保真（立方体） | 直接证据 | 导出后经 gltf 解析重载断言 |
| USDA 读取与 subLayer 合成 | 直接证据 | 临时 USDA 双层集成测试 |
| 缓存校验 / 原子写 | 直接证据 | 篡改与版本失效测试 + 缓存二进制解析核对 |
| OpenUSD 成熟度/合规 | 间接证据 | 线上 README / 规范对照表 + 本机编译通过；未跑其全套合规基线 |
| BLEND→GLB 端到端 | 未验证 | 本机无 Blender；仅验证降级错误路径 |
| 真机 GPU 渲染 / 查看器集成 | 未验证 | 不在 Phase 1 范围 |

## 10. 未完成项与边界（不夸大）

1. **Blender 端到端**：本机未安装 Blender，`.blend → .glb` 未实测；需在有 Blender 的机器复跑桥接并核对产物。
2. **glTF 贴图像素**：仅记录 URI/索引，未解码图像、未内嵌 attachment；未接入图像解码管线。
3. **glTF 骨骼层级**：`parent` 未重建；蒙皮关节索引已保留，层级待后续版本补全。
4. **动画曲线**：glTF / USD 均只保留计数与元数据，未烘焙关节轨迹与 morph 权重动画。
5. **USD n-gon 三角化**：`faceVertexCounts` 未展开；UsdSkel 骨架/蒙皮、材质贴图、动画剪辑未读取。
6. **USD 样例资产**：仓库内无 `.usda/.usdc/.usdz` 样例文件；测试使用临时构造的双层 USDA，未对真实生产 USD 资产回归。
7. **缓存格式**：当前载荷为 JSON 全量文档；暖加载反序列化开销占比高，后续可评估二进制载荷/索引缓存以进一步降时延。
8. **性能门限环境相关性**：数字来自 2 CPU / 4 GB 无 GPU 云主机；真机、GPU、不同内存机器需重新实测。

## 11. 依赖与许可证

| crate | 版本 | 许可证 | 用途 |
|---|---|---|---|
| `gltf` | 1.4.1 | MIT OR Apache-2.0 | glTF 2.0 解析 |
| `rayon` | 1.12.0 | MIT OR Apache-2.0 | 并行网格构建 |
| `memmap2` | 0.9.12 | MIT OR Apache-2.0 | 缓存 mmap 只读映射 |
| `openusd` | 0.9.0 | MIT | OpenUSD 解析与图层合成 |
| `serde` / `serde_json` / `sha2` | workspace 既有 | MIT / Apache-2.0 | 序列化与哈希 |

未引入 GPL / Copyleft 依赖；未将 Blender GPL 代码拷贝进 Rust crate。
