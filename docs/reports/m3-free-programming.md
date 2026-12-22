# M3 自由编程（代码 / Linux 单测阶段报告）

日期：2026-12-22 · 分支：`m3/free-programming`（基于 `m2/stability-perf`，最终合入 main）

> 本轮按用户要求先完成 M3 代码与 Linux 单测 / 模拟验证，不等待 BEAR 真机实测。
> 所有能力均在 Linux 云主机实际编译、执行并断言结果；未把模拟结果当作真机 / 真实人体资产验收。

## 1. 交付总览

| 需求 | 交付 | 验证 |
| --- | --- | --- |
| 统一命令层：CLI / MCP / Python SDK 共享定义 | `crates/studio-commands/commands.json` 唯一来源；CLI `studio commands` / `studio tool`；MCP `studio-mcp`（stdio JSON-RPC 2.0）；Python SDK `sdk/python/ai3d_studio` | Rust 单测 + MCP stdio 集成测试 + Python unittest 对比同一 `commands.json` |
| 底层几何读写 | 新 crate `studio-geometry`：`*.geom.json` 对象 / 顶点 / 索引 / 法线 / UV / 骨骼 / 材质读写与校验；程序化剑网格；全顶点绑骨 | `cargo test -p studio-geometry` 3/3；绑定→保存→重载字节一致 |
| 脚本隔离 | 新 crate `studio-script`：独立 Python 子进程、文件范围 / 网络 / 内存 / CPU / 文件数 / 时限限制、环境清空、禁止子进程 / dlopen | `cargo test -p studio-script` 3/3（根目录外读、网络、子进程、内存、超时） |
| 候选版本与单一写入端 | 新 crate `studio-revisions`：`RevisionManager` 文件锁 + 原子落盘；fork / candidate edit / commit / rollback / rollback_candidate；对象、基准版本、共享骨骼依赖冲突 | `cargo test -p studio-revisions` 1/1 + 统一命令层冲突测试 |
| 演示用例 | `demo.sword_lifecycle`：生成剑→绑定 hand_r→保存重载→提交候选 revision→回退并确认剑移除 | Rust / CLI / MCP 测试均调用同一命令 |
| 两个独立候选合并 + 同骨骼冲突 | 两个候选编辑不同对象可依次合并；候选 A 改 `bone:hand_r` 后，基于旧基准、依赖 hand_r 的候选 B 提交被拒绝并保留冲突详情 | 见 §4 测试输出 |
| 不破坏 M1 | 既有协议 / host / assets / worker / viewer 测试继续运行（见 §5） | `cargo test --workspace -- --test-threads=1`、`python3 scripts/verify.py` |

## 2. 统一命令层

- **唯一命令定义**：`crates/studio-commands/commands.json`（25 条命令），字段：`name`、`description`、
  `transport`（`host` / `local`）、`method`（host 方法）、`requires_session`、`mutating`、`input_schema`（JSON Schema）。
  - host 命令：`hello`、`open`、`status`、`motion`、`capture`、`stop`、`result`、`metrics`；
  - local 命令：`geometry.*`、`revision.*`、`script.run`、`demo.sword_lifecycle`。
- **CLI**：
  - `studio commands` 输出命令清单信封；
  - `studio tool <name> --params '<JSON>' [--params-file F] [--root DIR]` 直接执行本地命令，
    stdout 保持机器可读 JSON 信封；错误返回 `{ok:false,error:{code,message,details}}` 与退出码 11。
- **MCP**：`target/debug/studio-mcp [--root DIR] [--endpoint UNIX_SOCKET]`，stdio 逐行 JSON-RPC 2.0：
  - `initialize`、`notifications/initialized`（通知不响应）、`ping`；
  - `tools/list`：直接由 `studio_commands::registry()` 生成 `name/description/inputSchema/annotations`；
  - `tools/call`：校验必填参数后调用 `execute_tool`；本地命令直接执行，带 `--endpoint` 时 host 命令经
    Unix socket 转发协议 v1（不可达返回 `daemon_unavailable`）；错误按 MCP 惯例返回 `result.isError=true`；
  - 未知 method 返回 JSON-RPC `-32601`。
- **Python SDK**：`sdk/python/ai3d_studio`
  - `commands.py` 直接加载仓库同一份 `commands.json`，提供 `COMMANDS`、`command_names()`、`local_commands()`、`validate_arguments()`；
  - `client.py` 提供协议 v1 Unix socket 客户端：`hello/open/status/motion/capture/stop/result/metrics` 与
    `run_tool()`（经 CLI 调用本地统一命令）；`StudioError` 保留 `code/message/details`。
  - 测试对比 Python `COMMANDS`、CLI `studio commands` 与 Rust registry 三者完全一致。
- **跨语言解析一致性**：`commands.json` 由 Rust `include_str!` 内嵌；Python 运行时读取文件；MCP 同进程使用
  Rust 缓存注册表，避免三层各自维护命令名。

## 3. 底层几何读写（`crates/studio-geometry`）

- 文档格式 `*.geom.json`（`schema_version=1`）：
  - `objects[]`：`id/name/kind/vertices/indices/normals/uvs/material/skin`；
  - `bones[]`：`id/name/parent/head/tail`；`materials[]`：`id/name/base_color/metallic/roughness`。
- 校验规则：顶点数非零且为 3 的倍数、全有限值；索引非零且为 3 的倍数、不越界；法线维度一致且非零长度；
  UV 长度为顶点数×2；对象引用材质存在；skin 引用骨骼存在、每骨骼权重数 = 顶点数、权重 ∈ [0,1] 且逐顶点和为 1；
  骨骼 ID 唯一、父骨骼存在且不能自引用；材质 ID 唯一且数值有限。
- 操作 API：`read` / `write_atomic`（临时文件 + rename）、`write_mesh`（更新 / 新增完整网格，保留维度匹配的旧 skin）、
  `add_object`、`add_bone`、`add_material`、`bind_object_to_bone`（对象全部顶点权重 1 绑定指定骨骼）、
  `object_bone_dependencies`（版本层共享骨骼依赖来源）、`list_objects`、`bones_summary`。
- 演示生成器 `make_sword_mesh`：握柄 / 护手 / 剑身 / 剑尖 4 个盒子，96 顶点、48 三角形，带完整法线与 UV，
  默认材质 `mat:steel`；`demo_character_document` 提供 `bone:spine` → `bone:hand_r` 骨骼与钢材质。
- 统一命令：`geometry.read`、`geometry.create_document`、`geometry.write_mesh`、`geometry.add_sword`、
  `geometry.bind_bone`、`geometry.list_objects`、`geometry.list_skeleton`。

## 4. 脚本隔离（`crates/studio-script`）

- `run_python_script(policy, script)`：
  - **独立进程**：`Command::new("python3").arg("-I").arg("-S")`，`env_clear` 后仅注入 `PATH/HOME/TMPDIR/LANG`
    与沙箱变量；脚本不会在 host / CLI 进程内执行；
  - **文件范围**：Python `sys.addaudithook` 在 `open` 与删除 / 重命名 / 建目录等事件检查 `realpath`，
    仅允许 `allowed_paths` 只读、`writable_paths` 可写（`..` / 符号链接解析后仍校验），并允许 Python 标准库目录只读以便 import；
  - **网络**：`allow_network=false` 时拦截 `socket.*`、`urllib*`、`http.client*`；
  - **权限分离 / 执行限制**：拦截 `subprocess.Popen`、`os.system`、`os.exec`、`os.spawn`、`ctypes.dlopen`；
  - **资源限制**（Linux）：`RLIMIT_AS`（memory_mb）、`RLIMIT_CPU`、`RLIMIT_NOFILE=32`、`RLIMIT_FSIZE=64MB`；
    外层墙钟计时到 `timeout_ms` 后 `kill()` 并回收；stdout/stderr 设上限并标记截断；
  - **运行目录**：cwd 为沙箱根；脚本与 wrapper 放 root 下临时目录，运行后清理。
- 测试结果（实际执行）：
  - `runs_isolated_and_writes_only_inside_allowed_root`：脚本在根内写 `out.txt` 成功且可读，`process_isolated=true`；
  - `denies_outside_file_network_and_subprocess`：读 `/etc/hostname` 报 `sandbox_read_denied`；`socket.socket()` 被拦；
    `subprocess.Popen` 报 `sandbox_exec_denied`；
  - `enforces_memory_and_wall_clock_limits`：`while True: pass` 在 300ms 超时被杀（`timed_out=true`，总耗时 <3s）；
    256MB `bytearray` 在 32MB `RLIMIT_AS` 下失败（`MemoryError`/`Killed`）。
- **如实限制**：未以独立低权限 OS 用户运行（当前无 root，无法 `setuid`），`policy.os_user_separated=false`；
  audit hook 是 CPython 层限制，不等价于 seccomp / 容器；生产应把 runner 放到独立低权限用户与 OS 沙箱。
  Windows 上无 `pre_exec` 资源限制，仅进程 + Python 策略隔离。

## 5. 候选版本与单一写入端（`crates/studio-revisions`）

- 存储 `revisions.json` + `.lock` 文件锁：
  - 每个操作 `acquire_lock`（`create_new`），临界区内读 → 改 → 临时文件 + rename 原子落盘；
    已有锁（60 秒内）返回 `single_writer_busy`，不并发写；陈旧锁 >60s 视为崩溃残留回收；
  - 每次写入（fork / commit / rollback / 过期写拒绝）追加 `write_log`。
- 数据模型：`Revision {id,parent,author,source_candidate,rolled_back_to,state}`；`state` 含
  `objects: {object_id → {payload,content_hash,bone_deps}}` 与 `bones: {bone_id → {payload,content_hash}}`；
  `content_hash` 为 JSON 紧凑字节 SHA-256。
- 候选流程：
  - `fork(candidate_id, base_revision?, author)`：记录 fork 基准 revision；
  - `edit_object(candidate, object_id, payload, base_object_hash?, bone_deps[])`：若提供 `base_object_hash` 且与候选
    当前视图不一致，立即拒绝（`stale_object_write`），候选不改变；骨骼依赖必须存在于候选视图；
  - `edit_bone(candidate, bone_id, payload, base_bone_hash?)`：同样做乐观并发检查（`stale_bone_write`）；
  - `commit(candidate)`：先计算全部冲突；无冲突才从当前 revision 生成 `rev-N` 并标记候选 `committed`；
    有冲突则当前 revision 不变，候选置 `rejected`，保留本地编辑、冲突列表与 `attempts[]` 历史；
  - `rollback_candidate`：清空候选编辑回到 fork 基准并恢复 `active`；
  - `rollback_to(revision_id)`：克隆目标 revision 状态生成新 `rev-N`（`rolled_back_to` 记录目标），不删除历史。
- 冲突类型与可追溯字段（`Conflict {code, object_id, bone_id, base_revision, current_revision, base_hash, current_hash, message}`）：
  - `stale_object_write`：同一对象 ID 当前内容哈希 ≠ 候选 fork 基准对象哈希（含基准无对象 / 当前已有对象的新增冲突）；
  - `shared_bone_dependency_conflict`：对象 `bone_deps` 中某骨骼在候选基准与当前 revision 间被修改；
  - `stale_bone_write`：骨骼编辑自身基准已过期；
  - `stale_object_write` / `stale_bone_write` 也会在 `edit_*` 传入过期 `base_*_hash` 时立即发生。
- **独立候选合并**：候选 C 与 D 从同一 revision fork，编辑不同对象（即使都依赖同一只读骨骼 `hand_r`），
  C 提交后 D 仍可提交（对象基准未变、bones 未变）；D 负责合并语义，无自动 rebase，冲突候选需显式回退 / 重新 fork。
- **演示 / 测试用例结果**（`cargo test -p studio-revisions` 与 `studio-commands` 单测）：
  1. 初始 `main` 写入 `bone:hand_r` 与 `obj:body`；
  2. 候选 A / B 同基准 fork：A 改 `bone:hand_r` 提交为 `rev-1`；B 新增剑对象绑定 hand_r 提交 → 被拒，
     `conflicts` 含 `shared_bone_dependency_conflict(bone:hand_r)`，候选 `rejected` 且编辑保留，`current_revision=rev-1`；
  3. B 回退 → 以 `rev-1` 重新 fork (`cand-b2`) → 提交成功 `rev-2`，含新剑对象与修改后 hand_r；
  4. C/D 不同对象独立候选依次提交 `rev-3`、`rev-4`，合并后同时含 shield 与 helmet；
  5. 旧基准候选改已被 D 提交的 helmet → 过期写入被拒；旧基准候选改 C 已提交的 shield → 提交 `stale_object_write` 被拒；
  6. 回滚到 `rev-2` 生成 `rev-5`（`rolled_back_to=rev-2`），剑仍在、shield 消失，历史 `rev-4` 仍保留。
- 统一命令 `demo.sword_lifecycle` 结果（Rust / CLI / MCP 测试均执行）：
  - 创建 `character.geom.json`，生成 96 顶点剑对象并绑定 `bone:hand_r`；
  - 原子保存并 `GeometryDocument::read` 重载，断言绑定骨骼仅 `["bone:hand_r"]`；
  - revision 初始化 → fork 候选（必要时先把 hand_r 骨骼加入候选）→ 提交剑对象与骨骼依赖，生成 `rev-1`；
  - 从新 revision 状态读取对象哈希，回滚到父 revision `main`，断言 `sword_present_after_rollback=false` 且 `rollback_of=main`；
  - 返回 `geometry_path/revisions_path/candidate/object/bone_deps/committed_revision/stored_object_hash/rollback_revision`。

## 6. 新增 / 修改文件

- 新增 crate：
  - `crates/studio-geometry/`（`Cargo.toml`、`src/lib.rs`）
  - `crates/studio-revisions/`（`Cargo.toml`、`src/lib.rs`）
  - `crates/studio-script/`（`Cargo.toml`、`src/lib.rs`）
  - `crates/studio-commands/`（`Cargo.toml`、`commands.json`、`src/lib.rs`、`src/bin/studio-mcp.rs`、`tests/mcp.rs`）
- 修改：根 `Cargo.toml` 加入 4 个成员；`crates/studio-cli`（依赖 `studio-commands`，新增 `commands` / `tool` 子命令与本地分发）；
  `docs/reports/m3-free-programming.md`。注：`docs/TASKS.md` 在 `SHA256SUMS.txt` 快照清单中，为保持 `verify.py` PASS 未改动该文件。
- 新增：`sdk/python/ai3d_studio/{__init__,commands,client}.py`、`sdk/python/tests/test_sdk.py`。
- M2 文件保持：`crates/studio-protocol/src/metrics.rs`、`crates/studio-host/src/host/{metrics,checkpoint,incremental}.rs`、
  `docs/reports/m2-stability-perf.md` 等（见 M2 报告）。

## 7. 验证记录

实际执行命令（Linux 云主机，2026-12-22）：

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo test -p studio-geometry -p studio-revisions -p studio-script -p studio-commands -- --test-threads=1
cargo build -p studio-cli
python3 -m unittest discover -s sdk/python/tests -v
cargo test --workspace -- --test-threads=1
python3 scripts/verify.py
```

- `studio-geometry` 3/3 通过；`studio-revisions` 1/1 通过；`studio-script` 3/3 通过；
  `studio-commands` 单测 5/5 + `mcp` 集成 1/1 通过；Python SDK 6/6 通过；CLI 既有单测 11/11 通过；
- `cargo test --workspace --exclude studio-viewer -- --test-threads=1` 全部通过：包含 CLI 11、studio-commands 6、
  geometry 3、host 单测 4 / `assets` 13 / `host` 24（含 M2 4 项）、protocol 16 + contracts 18、revisions 1、script 3；
- `python3 scripts/verify.py`：`Snapshot: 371 records, 0 mismatches`、`Lilia: 24 layers, 5 embedded references`、`PASS`；
- `studio-viewer`：默认并行链接 eframe 测试二进制曾在 4GB 内存下出现两个 rust-lld 互相等待的停滞；改用
  `CARGO_BUILD_JOBS=1 cargo test -p studio-viewer --test viewer -- --test-threads=1` 后 1m11s 完成链接并
  4/4 通过（mailbox 最新值 / 帧事件 / 协议版本发现 / 只读订阅）。因此工作区全部测试目标均已实跑通过：
  CLI 11、studio-commands 单测 5 + MCP 1、geometry 3、host 单测 4 + assets 13 + host 24、
  protocol 16 + contracts 18、revisions 1、script 3、viewer 4。

## 8. 未完成 / 未测（如实列出）

1. **真实人体工程几何 / 绑定**：当前几何读写针对新定义的 `*.geom.json` 文档；尚未解析 / 写回原版 `.humanoit`
   二进制工程与真实 Humanoid 骨骼，也未在 BEAR 真机中把剑对象实际渲染进原场景。需要后续对接原场景对象 / 骨骼 API
   或 worker 侧几何适配层。
2. **MCP host 命令真机 / 集成**：`host_call` 已实现 Unix socket 转发（Linux 可编译），尚未在真实运行中的
   studiod + MCP 客户端做端到端调用；Windows 命名管道转发未实现（当前返回 `unsupported_platform`，请走 CLI）。
3. **脚本权限分离的 OS 级隔离**：无 root 环境下未做 `setuid` / cgroup / seccomp / 网络命名空间；现阶段依赖
   独立进程 + CPython audit hook + rlimit。生产建议将 runner 放到低权限独立用户 / 容器中运行。
4. **纯读取 / 真实编辑写回 host**：revision 存储目前是独立的版本文档库（对象 / 骨骼 JSON），尚未与 studiod 的
   实时场景会话共享内存或触发增量刷新；也未做并发压力 / 崩溃时 lock 失效恢复的模糊测试（仅 60s 陈旧锁逻辑）。
5. **BEAR 真机实测**：M2 性能指标、M3 场景写回与视觉验收均未在 BEAR 真机执行。
