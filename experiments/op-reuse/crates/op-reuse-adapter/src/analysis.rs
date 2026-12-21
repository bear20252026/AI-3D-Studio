//! 静态可达性分析：对未在本隔离工作区直接链接的上游 crate，记录
//! “是否可独立调用 / 最小阻塞点 / 复用建议 / M3·M4 接口记录”。
//!
//! 结论依据来自上游固定提交 17fce0da52bb 的源码清单、依赖树与构建证据
//! （见 evidence/packages/ 与 docs/reports/m1-op-reuse.md），不是在本 crate
//! 里强行链接整套闭包后得出的。

use serde_json::json;
use serde_json::Value;

/// 每个上游候选包的静态结论。
pub fn analysis() -> Value {
    json!({
        "upstream_commit": "17fce0da52bb8492b5b472f90f0ba67837bcfbe0",
        "crates": [
            {
                "crate": "op-ai",
                "independent_call": true,
                "verdict": "直接依赖（仅传输无关的数据形状与 trait）",
                "evidence": "仅 1 个 normal 依赖 serde_json；本实验隔离工作区实际链接并调用了 ChatProvider / EchoProvider / ChatRequest / ChatDelta。",
                "blockers": [],
                "host_capabilities_still_required": [
                    "真实 LLM 传输（tokio / reqwest / 子进程）由宿主侧实现 ChatProvider，op-ai 不提供",
                    "模型凭据 / endpoint 由宿主安全注入，不进入本 crate"
                ],
                "m3_m4_note": "M3 多 AI 并行：不同执行者各自实现 ChatProvider，会话历史/附件形状可复用。"
            },
            {
                "crate": "op-editor-core",
                "independent_call": false,
                "verdict": "仅参考设计（状态/撤销/命令调度思路可借鉴，不直接链接）",
                "evidence": "EditorState 直接包装 jian_ops_schema::PenDocument（.op 文档模型）；直接依赖 jian-core / jian-widgets / jian-ops-schema / op-i18n / op-ai / op-util / glam / base64 / miniz_oxide；默认特性内嵌约 7.9 MiB 场景模板 .op 文档。",
                "blockers": [
                    "文档类型与上游 jian 场景模型绑定：复用 EditorState 等于把 .op 文档模型与 jian-widgets 一起带入 Studio",
                    "撤销/历史条目克隆整份 doc，命令调度围绕 PenDocument 节点树，不能脱离该文档类型独立使用",
                    "默认特性嵌入大体积 .op 模板；关闭需 --no-default-features 并自行提供模板加载钩子"
                ],
                "host_capabilities_still_required": [],
                "m3_m4_note": "可借鉴其 selection/tool/viewport/history 分层与“候选失败不污染主工程”的状态隔离思路；Studio 工程仍以 .humanoit + 骨骼/物理数据为准。"
            },
            {
                "crate": "op-orchestrator",
                "independent_call": false,
                "verdict": "仅参考设计 / 证据不足直接依赖",
                "evidence": "依赖 op-editor-core、op-editor-ui（UI）、op-mcp(script=rquickjs)、op-image-enrich(pixels)、jian-core、jian-scene、tokio、futures；并发原语 clamp_concurrency / effective_concurrency 为 pub(crate)，不对外暴露。",
                "blockers": [
                    "并发缓冲/候选隔离原语不导出（pub(crate)），外部无法单独复用",
                    "公共校验 trait 签名取 &EditorState（上游 jian 文档状态），隔离不掉 editor-core",
                    "拉入 op-editor-ui、rquickjs(QuickJS 原生引擎)、图像/字体/GPU 闭包，独立维护成本高"
                ],
                "host_capabilities_still_required": [],
                "m3_m4_note": "M4 视觉校验可对齐其 ScreenshotProvider / VisionLlmClient / ValidationProviders 三 trait 形状（截图→多模态 LLM→结构化裁决）；M3 候选隔离/冲突回退思路可参考其并发回放，但不直接引用该 crate。"
            },
            {
                "crate": "op-host-services",
                "independent_call": false,
                "verdict": "证据不足直接依赖（无头后端仍是大型闭包）",
                "evidence": "49 个直接依赖、457 个 distinct normal crate；拉入 op-editor-ui、op-mcp(script)、op-collab-host、reqwest、axum、github-copilot-sdk、op-render-export(wgpu/krilla/resvg)、op-image-enrich(net) 等。",
                "blockers": [
                    "无头服务虽不依赖 winit/桌面窗口，但仍经 EditorState + jian 场景 + op-pen-loader 布局场景，未脱离上游文档/UI 闭包",
                    "视觉验证提供者 RealScreenshotProvider 走纯 Rust headless wgpu 渲染管线；ChatVisionLlmClient 包装 ChatProvider，但其输入仍是 EditorState 实时状态",
                    "协作运行时、Copilot SDK、HTTP/WS 传输与导出模块耦合在同一后端，最小可拆接口需要先在宿主侧自行定义端口 trait"
                ],
                "three_state_validation": {
                    "enabled": "vision_provider 已注入且 OPENPENCIL_VISION_VALIDATION=1 → RealScreenshotProvider + ChatVisionLlmClient",
                    "disabled": "环境开关默认关闭 → SkippedScreenshotProvider / SkippedVisionLlmClient 桩，校验短路",
                    "missing": "未注入 vision_provider（None）→ 即使开关开启也回落到桩"
                },
                "host_capabilities_still_required": [],
                "m3_m4_note": "M4 三态（启用/禁用/缺失）与“真实截图、视觉推理、几何验证分开记录”的策略可借鉴；截图/视觉/几何三条链路在 Studio 侧分别落地。"
            },
            {
                "crate": "op-cli",
                "independent_call": false,
                "verdict": "独立进程适配（作为外部可执行程序参考，不作为 Rust 库链接）",
                "evidence": "产物为二进制 `op`（debug 约 260.9 MiB），通过 HTTP MCP 传输驱动编辑器；库面不面向嵌入复用。",
                "blockers": [
                    "CLI 是进程接口，不能把命令行调用算作 Rust 库链接",
                    "依赖运行中的上游编辑器/守护进程作为后端"
                ],
                "host_capabilities_still_required": [],
                "m3_m4_note": "M1-06 CLI 按 Studio 原生协议实现；上游 CLI 仅作命令/结果查询交互参考。"
            },
            {
                "crate": "op-mcp",
                "independent_call": false,
                "verdict": "仅参考设计（JSON-RPC 工具注册/对象级更新思路）",
                "evidence": "14 个直接依赖、242 个 distinct normal crate；经 op-editor-core 绑定 EditorState/EditorCommand，闭包内传递拉入 jian-scene、wgpu/ash/naga、image/parley/skrifa 等 GPU/字体链。",
                "blockers": [
                    "工具注册表直接挂在上游 EditorState / EditorCommand 上，无法脱离 editor-core 独立复用",
                    "script 特性启用 rquickjs 原生 QuickJS 引擎；默认关闭但闭包仍偏重"
                ],
                "host_capabilities_still_required": [],
                "m3_m4_note": "M3 对象级更新 / 过期写入冲突的协议形状可参考；Studio 侧工具注册表自建，不链接上游 MCP crate。"
            }
        ]
    })
}
