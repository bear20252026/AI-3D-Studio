// 诊断落盘与 stderr 日志工具。
//
// 原则：大块诊断文本不进协议通道，只写运行目录下的文件；stderr 只写
// 单行可读摘要，路径通过 fault 事件的 diagnostic_path 回报给 host。

import fs from 'node:fs'
import path from 'node:path'

let counter = 0

/// 把诊断对象写入 `<runDir>/diagnostics/<kind>-<n>.json`，返回相对/绝对路径。
export function writeDiagnostic(runDir, kind, data) {
  const dir = path.join(runDir, 'diagnostics')
  fs.mkdirSync(dir, { recursive: true })
  counter += 1
  const file = path.join(dir, `${kind}-${String(counter).padStart(3, '0')}.json`)
  fs.writeFileSync(file, JSON.stringify({ at: new Date().toISOString(), kind, ...data }, null, 2), 'utf8')
  return file
}

/// 创建一个 stderr 日志器：每行一条，带 ISO 时间戳。
/// 写入失败（如管道已关闭 / EPIPE）静默忽略，避免在异常处理路径上再次抛错。
export function createStderrLogger(stderr) {
  return (...args) => {
    const ts = new Date().toISOString().replace(/\.\d{3}Z$/, 'Z')
    const line = `[${ts}] ${args.map((a) => (typeof a === 'string' ? a : JSON.stringify(a))).join(' ')}`
    try {
      stderr.write(line + '\n')
    } catch { /* 管道关闭，忽略 */ }
  }
}

/// 归一化路径（用于诊断展示），避免在消息里暴露敏感绝对路径。
export function repoRelative(repoRoot, file) {
  const rel = path.relative(repoRoot, file)
  return rel.startsWith('..') ? file : rel
}
