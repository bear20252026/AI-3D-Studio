# 工程硬化与真实工程适配（Round 2）

- 基线提交：`abc4af60be90c23310464254d335874a773bb4b8`（`main`，本轮改动之前工作区干净）
- 范围：基于 `docs/reports/overall-assessment.md` 差距清单，在 Linux 云主机完成 A–E 中无需真机的代码级缺口。
- 证据等级约定：**代码实现**（仅编译/静态存在）、**本地测试**（Linux 本机实际运行通过，含 mock/loopback 模拟）、**未验证**（未在目标平台/真实服务/真机运行）。
- 本轮**没有**在 BEAR 真机、Windows、macOS 上运行；也没有接入真实视觉模型服务。下文所有通过项均为 Linux 本机测试或 mock/loopback 模拟，不构成真机验收或真实视觉服务验收。

## A. 跨平台传输统一（P1）

**实现**
- 新增 workspace crate `crates/studio-transport`（218 行）：`Endpoint::{Unix, NamedPipe}`、`is_named_pipe`、`parse_endpoint`、`sanitize_pipe_component`、`named_pipe_name`、`runtime_dir`、`resolve_endpoint`、`roundtrip_ndjson`。
  - Unix：`UnixStream` + 读写超时，NDJSON 单请求/单响应。
  - Windows（`cfg(windows)`）：以 `std::fs::OpenOptions` 打开 `\\.\pipe\<name>` 并重试至超时；非 Windows 平台调用该分支返回 `Unsupported`。
  - 管道命名与既有 `studio-cli/src/endpoint.rs`、`studio-host/src/host/config.rs` 保持一致：`\\.\pipe\ai3d-studio-<sanitized-user>-<instance>`。
  - Unix 默认端点：`STUDIO_RUNTIME_DIR` > `XDG_RUNTIME_DIR/ai3d-studio` > `/tmp/ai3d-studio-<uid>`。
- `crates/studio-commands/src/lib.rs`：`host_call` 统一走 `studio_transport::roundtrip_ndjson`，移除原先仅 Unix 的 `cfg(unix)` 实现及 `unsupported_platform` 分支；工具缺少 endpoint 的提示改为 Unix socket 或 Windows named pipe。
- `sdk/python/ai3d_studio/client.py`（208 行）：新增命名管道判断/命名/默认端点逻辑；命名管道用 `open(endpoint, "r+b", buffering=0)` 收发 NDJSON；Unix socket 走 socket；修正 Python 默认 runtime 目录与 Rust 不一致的问题。`__init__.py` 导出新增函数。

**测试与结果（本地测试，Linux）**
- `studio-transport` 单测 2 项通过：Unix NDJSON 往返、读超时；Windows 管道命名/解析的 `cfg` 逻辑由同一命名测试覆盖（非 Windows 运行分支）。
- `crates/studio-commands/tests/mcp.rs` 2 项通过：
  - 既有 stdio `tools/call` 本地命令；
  - `mcp_tools_call_forwards_host_command_over_unix_socket_end_to_end`：启动真实 `UnixListener` mock host，拉起 `studio-mcp --endpoint <sock>`，经 initialize + `tools/call hello` 验证 host 收到 `method=hello`、`session_id=s-mcp`、`client_protocol_version=1`，并返回 `server_version=mock-host-0.1`。
- Python SDK unittest 9 项通过（新增 3 项 TransportTests：命名规则、真实 `AF_UNIX` mock server 的 hello 往返、mock 文件对象验证 Windows 命名管道打开路径/session_id）。

**证据等级与未验证**
- Linux Unix socket 端到端：**本地测试通过**。
- Windows named pipe：**代码实现 + 平台分支/命名单测，未在 Windows 编译或运行**；Windows `OpenOptions` 打开 `\\.\pipe\...` 的同步读写语义、超时、字节流边界未经真实管道验证。
- `cargo check --workspace --all-targets` 在 Linux 为 0 warning（见 D）；未安装/未运行 Windows Rust target。

## B. 视觉评审真实 HTTP JSON 客户端（P1，M4）

**实现**
- `crates/studio-validation/src/visual.rs` 新增 `HttpVisualReviewer` 与 `visual_reviewer_from_env()`、`visual_endpoint_configured()`：
  - 环境变量：`STUDIO_VISUAL_REVIEW_ENDPOINT`（必需，仅接受 `http://`）、`STUDIO_VISUAL_REVIEW_API_KEY`（可选）、`STUDIO_VISUAL_REVIEW_MODEL`（可选）、`STUDIO_VISUAL_REVIEW_TIMEOUT_MS`（可选）。
  - 向端点 POST JSON：action/frame/object_ids/prompt/model，每个渲染视图的 PNG base64+sha256+size，以及 worst_frame PNG；解析 `{"issues":[...]}`。
  - 校验问题 id/location/description/suggestion 非空、severity 属于 low/medium/high/critical、region 位于 0..1 且 min<=max；未知对象 ID 被过滤。
  - **fail-closed**：网络失败、超时、非 2xx、非法 JSON、缺少 `issues`、字段畸形、`https://`、chunked 响应均返回 `status=not_executed`、`executed=false` 且 `error=Some(...)`，绝不返回通过或执行成功；`VisualReviewReport` 新增可选 `error` 字段。
- `feedback.rs` 默认 reviewer 改为 `visual_reviewer_from_env()`：未配置时仍为 `not_executed`；配置后实际走 HTTP 客户端。
- `studio-commands` 的 `visual.status`：返回 `status=not_executed`、`executed=false`、`provider=http-json|unconfigured`、`endpoint_configured`、`credential_configured`、`endpoint_configured` 布尔与说明；**不返回 endpoint 字符串或 API key**，避免 query/key 泄露。

**测试与结果（本地测试，mock HTTP server）**
- `studio-validation` 14 项全部通过，其中视觉 JSON 客户端/mock TCP server 覆盖：200 空 issues、200 发现 issue、HTTP 500、读超时、畸形 JSON、缺失 issues、非法 severity、base64 编码向量。
- `studio-commands` 新增 `visual_status_reports_configuration_without_leaking_endpoint_or_key` 通过：断言 `status=not_executed`、`executed=false`、`provider` 与 `endpoint_configured` 一致且输出无 endpoint/api_key 字段。

**证据等级与未验证**
- 客户端逻辑与失败分支：**代码实现 + 本地 mock 测试通过**。
- **未接入真实视觉模型服务/凭据**：没有真实端点往返、真实图像评审质量、真实 401/429/重试/代理/TLS 验证。
- 当前仅实现明文 `http://` 与 `Content-Length` 响应；`https://` 和 chunked 明确 fail-closed 不支持（作为已知限制记录，建议后续引入成熟 HTTP 客户端或服务侧反向代理终止 TLS）。

## C. 脚本隔离增强（P1，M3）

**实现**
- `crates/studio-script/src/lib.rs`：
  - `PolicySummary` 增加如实能力字段：`sandbox_level`、`mechanism`、`os_network_isolated`、`os_mount_namespace`、`os_user_namespace`、`os_fs_readonly_root`、`cgroup_v2_writable`、`cgroup_limited`。
  - `OnceLock` 探测 OS 沙箱：优先探测 `bwrap`（只读根/独立 mount+net+user/`--unshare-all`）；其次 `unshare --user --net --mount --map-root-user --fork --kill-child`；均不可用则 `mechanism=none`，回退 Python 审计 wrapper + rlimit；不写死“已 OS 隔离”。
  - `cgroup_v2_writable` 通过检查 cgroup v2 挂载并以写方式打开 `/sys/fs/cgroup/cgroup.procs` 做真实权限探测（不创建 cgroup、无副作用）；当前实现**未实际启用 cgroup 限制**，`cgroup_limited` 恒为 false。
  - Python WRAPPER 审计增强：读拦截补充 `os.listdir`/`os.scandir`/`os.chdir`；写拦截补充 `os.truncate/chmod/chown/utime`、`os.symlink` 目的路径、`os.link`；执行拦截补充 `os.posix_spawn/posix_spawnp/fork/forkpty/pty.spawn` 以及 `ctypes.dl*`。

**本机实际探测结果（Linux 云主机，实际运行 CLI 读取 `script.run` 返回的 policy）**
- 本机无 `bwrap`/`nsjail`，`/usr/bin/unshare` 探测成功；`cgroup_v2_writable=false`；实际字段：
  - `sandbox_level = "os_userns_netns_mountns+python_policy+rlimit"`
  - `mechanism = "unshare"`
  - `os_user_namespace=true`、`os_network_isolated=true`、`os_mount_namespace=true`
  - `os_fs_readonly_root=false`（未实现只读根，脚本根目录可写、工作目录 bind 到独立命名空间）
  - `os_user_separated=false`、`cgroup_v2_writable=false`、`cgroup_limited=false`
  - `process_isolated=true`

**测试与结果（本地测试，Linux）**
- `studio-script` 5 项通过：
  - 既有：允许根内写、拒绝越界写、内存上限（128MB）与 150ms 超时终止、策略摘要字段。
  - 新增 `blocks_symlink_dir_fd_ctypes_and_listdir_escape`：根外文件 + symlink、`os.open('.')` 后 `dir_fd` 打开 `../etc/hostname`、绝对 `/etc/hostname`、`os.listdir('/etc')`、`ctypes.CDLL('libc.so.6')`、`os.posix_spawn('/bin/true')` 均被拒绝。
  - 新增 `reports_actual_os_sandbox_level_and_blocks_network_namespace_when_available`：在 127.0.0.1 启动 listener，`allow_network=true` 的脚本尝试连接；当 `policy.os_network_isolated=true` 时断言无 `CONNECTED` 输出；本机走 unshare 网络命名空间分支通过，并验证无写权限路径的 `sandbox_write_denied`。
- 通过 CLI 实测：脚本读 `/proc/self/status` 被审计 hook 拒绝（`sandbox_read_denied`），证明 wrapper 实际生效。

**证据等级与未验证**
- 当前 Linux 本机 unshare 路径 + Python 审计对抗测试：**本地测试通过**。
- bwrap 路径：**代码实现，本机无 bwrap 未实测**。
- 只读根、系统调用级文件隔离、cgroup 内存/CPU 限制：**未实现/未验证**；Python 审计 hook 是解释器级防护，不能等价于内核级文件隔离；OS userns+netns+mountns 已提供网络隔离与挂载命名空间，但脚本根仍非只读且用户映射为 root-in-namespace（`os_user_separated=false`）。
- Windows Job Object（ctypes；`CreateJobObjectW` + `AssignProcessToJobObject` + `JOBOBJECT_EXTENDED_LIMIT_INFORMATION` 设置进程/作业内存与 CPU 时间限制、`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`）**未实现**（按任务允许，仅记录方案）；Windows 无对应隔离实现与测试。

## D. 工程硬化（P2）

**Warning 清理**
- 修复 `cargo check --workspace --all-targets` 原有 6 条 warning，并清理本轮新增警告：
  - `studio-characters`：移除未使用 import，测试模块显式引入 `translate_object`；
  - `studio-creators`：移除未使用 `PathBuf`，测试模块显式引入；核查 `invalid_candidate_error`：所有 match 分支均赋值并写入报告、测试断言其值，原 `mut` + `None` 初始化仅为死初始化/不必要可变，改为不可变延迟绑定，非逻辑 bug；
  - `studio-bench`：移除未使用 `Path`，去掉 `import_time` 的不必要 `mut`；
  - `studio-viewer/src/app.rs`：顶部状态栏接入“指标面板”复选框，开启时更新并显示 `shown_skipped_last` 以及 skipped/out_of_order/frame_events，两个未读字段已接线；
  - `studio-validation`：删除未使用的 `sanitize_endpoint_label`；`studio-commands`：删除未使用 `UnconfiguredVisualReviewer` import。
- 复跑 `CARGO_BUILD_JOBS=1 cargo check --workspace --all-targets`：**Finished，warning 数 = 0**（`/tmp/hardening-check.log`）。

**CI 工作流**
- 新增 `.github/workflows/ci.yml`（49 行）：
  - `linux` job：`CARGO_BUILD_JOBS=1`，checkout、Rust stable、Python 3.11、Node 20；运行 `python3 scripts/verify.py`、`cargo check --workspace --all-targets`、`cargo test --workspace --exclude studio-viewer -- --test-threads=1`、`cargo test -p studio-viewer --test viewer -- --test-threads=1`、Python SDK unittest、`node --test tests/worker/protocol.test.mjs`、release build `studio-bench`+`studio-cli` 后执行 `studio-bench --quick --repeat 1 --out /tmp/bench-smoke.json`。
  - `windows-check` job：checkout + Rust stable，`cargo check --workspace --exclude studio-viewer --all-targets`。
- **未在 GitHub Actions 实际运行**；YAML 语法与命令按本机等价命令编写，Windows job 未实测（仓库无 Windows runner 记录）。

**基准采样协议**
- `studio-bench` 增加 `--help/-h`、`--repeat N`（1..50，默认 1）。原单次逻辑保留为 `run_all(quick)`；`aggregate_runs` 在 repeat>1 时对每个基准的各次 `median_ms` 再取 median/P95，输出 `runs`、`run_medians_ms`、顶层 `repeat` 与 `aggregation="median_of_run_medians"`。默认 `--quick`/`--out`/单次 JSON schema 与历史兼容。
- 本机 release 全量复跑（`./target/release/studio-bench --repeat 3 --out /tmp/hardening-bench-full.json`，27 项，`repeat=3`，`aggregation=median_of_run_medians`）：

| 基准 | median_ms | p95_ms（跨 run 中位数分布） | 三次 run 的 median_ms |
|---|---:|---:|---|
| revisions.fork_edit_commit_60_objects | 5.414 | 5.689 | 4.010 / 5.414 / 5.689 |
| revisions.check_conflicts_5_edits_60_objects | 0.0039 | 0.0040 | 0.0036 / 0.0039 / 0.0040 |
| script.python_trivial | 49.127 | 50.032 | 50.032 / 48.334 / 49.127 |
| script.timeout_150ms | 155.164 | 155.543 | 155.087 / 155.543 / 155.164 |
| creators.lantern_pipeline | 29.747 | 30.042 | 29.747 / 29.333 / 30.042 |
| validation.render_png_512x512 | 0.621 | 0.685 | 0.685 / 0.621 / 0.595 |
| cli.local_tool_dispatch | 6.082 | 6.162 | 6.162 / 6.060 / 6.082 |

- 说明：历史基线临时文件（`/tmp/perf-baseline.json` 等）在当前环境已不存在，无法做同一机器同一轮的直接 A/B；因此不能声称 fsync 开销“无影响”，也不能给出精确 delta。`revisions.fork_edit_commit_60_objects` 含 60 对象 fork/edit/commit 与新增 file+dir fsync，三次中位数 4.0–5.7ms，量级仍为毫秒级、远低于 50ms 级预算（若 PLAN 预算按毫秒计），但绝对值受机器负载影响；新增 `--repeat` 后取 median of run medians 可降低单次小值噪声误判。

**revisions 健壮性**
- `crates/studio-revisions/src/lib.rs`：
  - `acquire_lock`：最多等待 5s、每 10ms 重试；陈旧锁（>60s）回收后继续重试；写锁文件后 `sync_all`。
  - `save`：唯一临时名 `tmp-<pid>-<nanos>`；`OpenOptions::create/truncate/write` + `write_all` + `sync_all` + rename；Unix 上再打开父目录并 `sync_all`（目录 fsync 错误忽略）；Windows 无目录 fsync 调用（依赖 rename 语义）。
  - 现有 3 项测试全部通过；新增：
    - `concurrent_multi_writer_serializes_without_lost_updates`：4 线程 Barrier 同时 fork/edit/commit，最终 store 含 4 个对象、4 次 commit、4 个不同 revision id，无丢失更新。
    - `corrupt_store_stray_temp_and_stale_lock_recovery`：截断 store 报 `store_corrupt`；残留损坏临时文件 `revisions.json.tmp-999999-1` 不影响提交；通过 `File::set_modified` 模拟 120s 旧锁被回收，结束后锁文件清理。
- 代价：每次 `save` 增加文件 fsync + Unix 目录 fsync 与锁写 fsync；本地 release 基准中 `revisions.fork_edit_commit_60_objects` 5.414ms（repeat=3），未观察到不可接受延迟；但缺少同机 fsync 关闭对比，开销未量化。

## E. 原版 `.humanoit` 只读适配层（P0/P1 代码侧）

**只读检查（未修改原文件）**
- `output/Lilia-Contact.humanoit` 是 ZIP，SHA-256 前/后核对一致：`4cd3e96b4fb3d62b1fb594d780a054740aa6598be720d965a37fbcd5d6e0a39a`。
- 归档包含 `project.json`、`wardrobe.json`、`assets/<sha256>`；`project.json` 可读字段：name `霜翎 · Lilia 03`、version 3、engine `epic`、preset `anime`、`look.renderStyle=anime`，5 个 attachments（referenceFront/Side/Back/faceReferenceFront 等，资产文件名即内容 sha256）。
- `wardrobe.json` 约 9.76MB：24 items（23 个含 geometry，1 个 skirt 无 geometry），156 parts、196,920 vertices、358,398 triangles；`wardrobeHash=01335a38f57c457633d38bd307d6d9cb5549a7f0af6981a30154d657b43bfab6`；5 个资产全部通过 SHA-256 校验。

**实现**
- 新增 crate `crates/studio-project`（480 行，依赖 serde/serde_json/sha2/flate2 1/crc32fast 1/studio-geometry；未引入 zip crate，自行实现只读 ZIP 解析以规避 zip 9 的 MSRV 限制）。
  - `HumanoitArchive::open` / `from_bytes`：只读解析；校验 EOCD、中央目录、local header、条目名（拒绝绝对路径/`..`/重复）、解压总上限 256MiB、method 0/8、解压大小、CRC32；要求 `project.json`、`wardrobe.json`、`assets/<64位小写sha256>`；资产文件名与实际 SHA-256 比对；5 个 attachments 的 id 必须存在于资产；`selected` 必须在 items。
  - summary 字段：name/version/preset/engine/render_style/wardrobe_hash/items/visible/geometry_items/parts/vertices/triangles/selected/attachments/assets/asset_bytes/verified_assets/archive_sha256。
  - `adapter_contract()` 明确边界：归档无运行期骨架/蒙皮/最终模拟网格；原归档不可写；对象 ID 约定 `obj:humanoit:<item-uuid>:part-<n>`；材质来自 region 的 material color/roughness/metalness；**运行期桥接尚未实现**。
  - `geometry_document()`：把 23 个含 geometry 的 wardrobe item、156 个 part 映射为 `GeometryDocument`（对象 kind `humanoit_wardrobe_part`，24 个材料含无几何 skirt 材质，解析 hex 颜色），并执行 `doc.validate()`。
  - `export_sidecar(out_dir)`：只写 `imported.geom.json` 与 `imported.sidecar.json`（含 source sha256、`writable_back=false`、geometry_document_sha256），**绝不写回原 `.humanoit`**。

**测试与结果（本地测试，真实归档只读打开）**
- `studio-project` 2 项通过：
  - `reads_real_lilia_archive_readonly_and_maps_geometry`：只读打开真实归档，断言 24 items/23 geometry/156 parts/196,920 verts/358,398 tris/24 materials/5 assets 与名称版本；`geometry_document.validate()`；导出 sidecar 后在导出几何上新增 `bone:hand_r`、steel 材质与剑对象绑定，保存并重载成功；检查 sidecar manifest；断言原归档字节与 SHA-256 前后相等。
  - `rejects_truncated_bad_crc_bad_asset_hash_and_missing_asset`：截断归档报 ZIP/解压错误；自造 STORED ZIP 覆盖 `asset_hash_mismatch`、`zip_crc_mismatch`、`asset_missing`。
- 未把 `studio-project` 接入 `studio-commands` / CLI / MCP / Python SDK；真实工程上的 M3 剑绑定/M4 反馈/M6 流程仅在测试中完成“只读导入 → 生成扩展 sidecar → 在 sidecar 几何上加剑绑定并重载”，未通过统一命令层走完整候选提交/回退/导出流程，也未写回原归档。

## 最终复跑记录（Linux 本机）

| 命令 | 结果 |
|---|---|
| `CARGO_BUILD_JOBS=1 cargo check --workspace --all-targets` | 通过，0 warning |
| `CARGO_BUILD_JOBS=1 cargo test --workspace --exclude studio-viewer -- --test-threads=1` | 通过：130 + 新增 visual.status 测试 = **131 passed, 0 failed**（doc-tests 0） |
| `CARGO_BUILD_JOBS=1 cargo test -p studio-viewer --test viewer -- --test-threads=1` | **4 passed, 0 failed** |
| `python3 -m unittest discover -s sdk/python/tests -v` | **Ran 9 tests, OK** |
| `python3 scripts/verify.py` | `Snapshot: 371 records, 0 mismatches`；`Lilia: 24 layers, 5 embedded references`；**PASS** |
| `node --test tests/worker/protocol.test.mjs` | 11 pass, 0 fail |
| `./target/release/studio-bench --repeat 3 --out /tmp/hardening-bench-full.json` | 通过，27 项，median_of_run_medians |
| `./target/release/studio-bench --quick --repeat 3 --out /tmp/hardening-bench-quick.json` | 通过（5s） |

受保护内容：`SHA256SUMS.txt` 保护文件（含 `docs/TASKS.md`）未改动，子模块版本未改动，`output/Lilia-Contact.humanoit` 只读且 SHA-256 前后一致（见上）。

## 未完成项与如实限制

1. **Windows 全链路未验证**：命名管道传输仅有 Linux 上可编译的 `cfg(windows)` 代码与命名/路径单测；Windows Rust target 未安装、未 `cargo check` Windows 目标、未在真实 Windows 管道上跑 MCP/SDK；Windows CI job 未在 GitHub Actions 运行。
2. **Windows Job Object 未实现**：按任务允许仅记录方案（见 C）；Windows 脚本隔离仍不具备 OS 级内存/CPU 限制。
3. **真实视觉服务未验证**：HTTP 客户端只经过本地 mock server；无真实模型/凭据；`https://` 与 chunked 响应不支持（fail-closed）；未实现重试/鉴权头以外的服务端契约协商。
4. **隔离等级限制**：当前 Linux 实际为 `unshare` 用户/网络/挂载命名空间 + Python 审计 hook + rlimit，不是只读根、不是内核级文件白名单、未启用 cgroup；`bwrap` 路径未实测；恶意原生扩展/绕过 Python 审计的内核级攻击不在当前防护承诺内。
5. **`.humanoit` 适配边界**：仅只读解析、校验与 sidecar 几何映射；无运行期骨架/蒙皮/材质完整等价仿真；未接入 CLI/MCP/SDK；未在原归档上写回任何内容；未覆盖真实工程的 M4 视觉反馈/M6 全流程。
6. **基准限制**：缺少同机 fsync 关闭 A/B 基线，fsync 开销未精确量化；repeat=3 可降低噪声但非统计显著性测试；环境为 2 核/4GB 无 GPU 云主机。
7. **CI 未实跑**：`.github/workflows/ci.yml` 语法与命令按本地等价流程编写，但未触发 GitHub Actions；Windows job 的 `--all-targets` 可能暴露 Linux 上未发现的 cfg 编译问题。
8. **总体**：本轮完成 A–E 的 Linux 代码与本地测试证据，但真机 BEAR、真实视觉服务、Windows 实跑、完整 `.humanoit` 运行期集成仍属未验证；项目整体仍不能宣称 PLAN 全部通过条件达成。
