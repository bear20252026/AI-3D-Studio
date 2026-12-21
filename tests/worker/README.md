# tests/worker · M1-04 工作进程测试

## 两类测试，不可混淆

| 目录 / 文件 | 性质 | 是否原版运行证据 |
| --- | --- | --- |
| `protocol.test.mjs` | **协议桩测试**：注入 `StubEngine`，验证 NDJSON 双流、信封对齐、错误命令、异步完成、忙中 status、stop/shutdown、`project_version` 回填与 `target_object_ids` 透传 | 否，仅协议层 |
| `stub-engine.mjs` | 协议桩引擎（占位数值 / 身份 / 后端字符串） | 否 |
| `run-real.mjs` | 真实原版探测 / 采集驱动；缺资产 / 无 GPU 时如实写 blocked 诊断 | 是（真实运行记录） |
| `evidence/` | 本机真实探测输出（blocked 诊断 JSON + 摘要文本） | 是 |

## 运行

```bash
# 协议桩测试（任何环境，不加载浏览器 / node_modules）
node --test tests/worker/protocol.test.mjs

# 真实探测（Linux 云主机预期 blocked；Windows 真机可走完整流程）
node tests/worker/run-real.mjs --project output/Lilia-Contact.humanoit
```

## 诚实原则

- 桩内的状态数值、进程身份、渲染后端均为测试占位，**不得**作为 M1 原版验收证据。
- 本机缺少 Epic 资产 / `node_modules` / 硬件 GPU 时，`run-real.mjs` 记录为 `blocked`；
  不得用模拟、预录画面或历史输出填充真实运行证据。
