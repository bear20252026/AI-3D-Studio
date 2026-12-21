# M1-10 · OP Studio 模块复用边界实验（Issue #10）

本目录是 M1-10 的独立实验区：在仓库外固定检出的上游 OP Studio 上逐包做
依赖 / 构建 / 测试取证，并在**隔离 Cargo 工作区**里实际调用可独立使用的上游
公开 API，回放 M1-01 协议样例，记录复用边界、成本、阻塞点与撤回办法。

- 上游固定提交：`17fce0da52bb8492b5b472f90f0ba67837bcfbe0`
- 子模块（gitlink = 实际 HEAD，已核对）：
  - `vendor/jian` → `62ed0b8ff0cd85c69809122e9257254967fe80f7`
  - `vendor/casement` → `ffdd672cbda3abe5cd78d056fb75683f2a74f7fe`
  - `vendor/agent` → `1bff9040acdfc5aba1cc3574cd37af868bd4a538`
- 上游检出位置（仓库外，**不进入版本控制**）：`../../upstream/op-studio`
- 只读参考：`../../refs/op-studio`

## 1. 环境（evidence/env/env-probe.txt）

| 项 | 值 |
| --- | --- |
| OS | Ubuntu 22.04.5 LTS（内核 6.6.95 x86_64） |
| CPU / 内存 | 2 vCPU（AMD EPYC 9Y24） / 3.9 GiB，**无交换分区** |
| rustc / cargo | 1.100.1（stable，2026-11-25） |
| 上游声明工具链 | `rust-toolchain.toml` 要求 1.94；本实验用 `RUSTUP_TOOLCHAIN=stable` 覆盖为 1.100.1 |
| 构建并发 | `CARGO_BUILD_JOBS=1`（防 OOM） |
| 离线 | 依赖在首次 `cargo fetch` 后走本地 registry 缓存；独立工作区 `--offline` 构建 |

> 环境限制：2 CPU / 4 GiB / 无 swap，重型闭包（wgpu、QuickJS、reqwest、协作运行时）
> 编译与大测试二进制链接容易逼近内存上限；本机同时有其他 M1 执行者的 cargo 并发
> 争抢共享 registry 包缓存锁与 target 构建锁。受限结果在结果表与报告中如实标注。

## 2. 目录与可重放命令

```
experiments/op-reuse/
├── Cargo.toml                 # 隔离 workspace（独立 Cargo.lock，不动主工作区）
├── Cargo.lock                 # 本实验自己的锁文件（文本，提交）
├── crates/op-reuse-adapter/   # 最小适配 / 回放 crate（只链接上游 op-ai）
├── evidence/
│   ├── env/                   # 环境探测
│   ├── upstream/              # 检出、子模块、许可、fetch、驱动日志
│   ├── packages/<pkg>/        # 六包 tree / build / test / artifacts 证据
│   └── adapter/               # 独立工作区构建、运行与回放报告
├── run-upstream-experiments.sh # 六包批量驱动（tree/build/test/artifacts）
└── run-one.sh                 # 单包重跑
```

### 2.1 上游逐包取证（在仓库外检出目录运行）

```bash
export PATH="$HOME/.cargo/bin:$PATH"
export RUSTUP_TOOLCHAIN=stable CARGO_BUILD_JOBS=1 CARGO_TERM_COLOR=never
cd ../../upstream/op-studio

# 单包：tree / 首次构建 / 增量构建 / 测试 / 产物
bash ../../studio-10/experiments/op-reuse/run-one.sh op-ai
```

或批量：`bash run-upstream-experiments.sh`（脚本内部 `cd` 到上游检出目录）。

### 2.2 独立工作区构建与回放

```bash
cd experiments/op-reuse
export PATH="$HOME/.cargo/bin:$PATH" CARGO_BUILD_JOBS=1
# 生成 / 校验本工作区自己的锁（离线）
cargo metadata --offline --format-version 1 >/dev/null
# 构建（产物落在被忽略的 ./target）
cargo build --offline -p op-reuse-adapter
# 运行回放：读取 ../../tests/contracts/samples，输出 JSON 报告
./target/debug/op-reuse-adapter evidence/adapter/replay-report.json
```

回放四个场景：`status_query`、`idempotent_replay_same_id_same_content`、
`conflict_same_id_different_content`、`reconnect_lookup_by_request_id`；
任一失败二进制以非零退出。

## 3. 六包结果索引（证据见 evidence/packages/）

> 指标口径：`direct` = 依赖树根层直接依赖数；`distinct` = normal 闭包去重 crate 数；
> 构建 / 测试耗时为墙钟秒；“warm”表示在已有 target 缓存上恢复 / 增量编译，
> 不是从零冷构建。退出码、通过 / 失败数、产物大小以各包 `*.meta` / `artifacts.txt` 为准。

| 包 | direct | distinct | build 退出 | build 耗时 | test 退出 | 通过 / 失败 | 首个阻塞 / 备注 | 产物 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| op-ai | 1 | 5 | 0 | 17.28 s（warm） | 0 | 33 / 0 | 无；仅 serde_json，传输无关 | `libop_ai.rlib` 2.0 MiB |
| op-editor-core | 12 | 99 | 0 | 149.01 s（warm） | 0 | 1557 / 0 | 无编译阻塞；但状态绑定 jian `PenDocument`，默认内嵌 .op 模板 | `libop_editor_core.rlib` 162.9 MiB |
| op-mcp | 14 | 242 | 0 | 181.59 s（恢复 / warm） | 0 | 520 / 0 | 无编译阻塞；闭包经 editor-core 拉入 GPU / 字体链；默认关闭 script 特性 | `libop_mcp.rlib` 82.8 MiB |
| op-cli | 13 | 155 | 0 | 199.90 s（warm） | 0 | 128 / 0 | 二进制进程接口，非可嵌入库 | `op` 260.9 MiB（debug） |
| op-orchestrator | 17 | 248 | 0 | 13.27 s（warm，lib） | 未完成 | — | 测试二进制在共享环境锁竞争 / 4 GiB 无交换下未能跑完；lib 编译通过 | `libop_orchestrator.rlib` 213.7 MiB |
| op-host-services | 49 | 457 | 未完成 | — | 未完成 | — | 构建在 target 构建锁 / 包缓存锁竞争下排队，未取得编译结果；闭包含 reqwest / wgpu / krilla / 协作运行时 | — |

> 完整日志：`evidence/packages/<pkg>/tree.txt`、`build-first.log`、
> `build-incremental.log`、`test.log`、`*.meta`、`artifacts.txt`。

## 4. 独立调用结论（evidence/adapter/replay-report.json）

- 实际链接的上游 crate：**仅 `op-ai`**。
- 离线调用：构造 `ChatRequest`（历史轮次、thinking/effort、空附件、无模型 ID），
  分别用上游 `EchoProvider` 与本地离线 `ChatProvider` 实现遍历 `ChatDelta`；
  未发起网络请求、未读取凭据。
- 协议回放：四个场景全部通过；样例从 `tests/contracts/samples/` 读取；
  同 ID 同内容回放不新增副作用，同 ID 不同内容返回 `request_conflict`，
  断线后按原 `request_id` 取回留存结果。
- 边界：适配层不引入 `.op` 文档类型、编辑器 UI 类型、GUI 线程或编辑器进程。

## 5. 边界、失败与未测项

- 未能在本环境跑完：op-orchestrator 测试二进制、op-host-services 全量构建与测试；
  原因与最小阻塞点见 `docs/reports/m1-op-reuse.md` 与各包日志。
- 未测：真实 LLM 传输接入、桌面 / 无头渲染管线、协作多人会话、QuickJS 脚本扩展、
  wasm32 目标、release  profile 体积与冷构建耗时。
- 撤回办法：删除本目录 `experiments/op-reuse/` 即可移除全部实验代码、独立锁与
  适配层；主工作区根 `Cargo.toml` / `Cargo.lock` / 其他 worktree 未被修改。
  上游检出 `../../upstream/op-studio` 为仓库外目录，单独删除不影响本仓库。

## 6. 许可

- 上游 OP Studio：MIT（`LICENSE`，Copyright 2026 ZSeven-W）；workspace `license = MIT`。
- `vendor/jian`：MIT；`vendor/agent`：MIT；`vendor/anthropic-agent-sdk`：MIT；
  `vendor/casement`：Apache-2.0（引入时须保留其许可声明）。
- 若未来正式引入任一 crate，须在交付物料中分别记录来源、版本、许可与需保留的声明。
