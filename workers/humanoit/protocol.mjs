// M1-04 worker 协议层（host ↔ Node 工作进程，NDJSON 逐行 JSON）。
//
// 本文件与 crates/studio-protocol/src/worker.rs 一一对应：
//   命令信封: { seq, command, payload }
//   事件信封: { seq, ts, event, payload }
//
// 协议消息只写 stdout；诊断写 stderr（见 worker.mjs / diagnostics.mjs）。
// 本模块不依赖浏览器或 Node 原生运行时之外的任何第三方包。

export const PROTOCOL_VERSION = 1

/// 命令通道单行最大字节数（与 protocol version.rs MAX_LINE_BYTES 对齐）。
export const MAX_LINE_BYTES = 64 * 1024

/// 稳定错误码字面量（enums.rs ErrorCode，snake_case，不得改写）。
export const ERROR_CODES = Object.freeze([
  'invalid_argument',
  'protocol_version_mismatch',
  'consent_required',
  'missing_assets',
  'session_not_found',
  'session_conflict',
  'busy',
  'queue_full',
  'request_conflict',
  'task_not_found',
  'project_changed',
  'worker_failed',
  'webgl_context_lost',
  'daemon_unavailable',
  'timeout',
  'internal',
])

/// 合法动作名（payloads.rs MotionStep.action）。
export const ACTION_NAMES = Object.freeze([
  'idle',
  'walk',
  'run',
  'jump',
  'land',
  'turn_left',
  'turn_right',
])

/// 工程版本标识：`pv1:<64 位小写十六进制 SHA-256>`（ids.rs ProjectVersion）。
export const PROJECT_VERSION_RE = /^pv1:[0-9a-f]{64}$/

/// 目标对象 ID：`obj:<namespace>:<id>`（ids.rs TargetObjectId）。
export const TARGET_OBJECT_ID_RE = /^obj:[a-z][a-z0-9-]{0,31}:[a-z][a-z0-9._-]{0,63}$/

/// 由工程内容 SHA-256 小写十六进制构造 `pv1:` 版本标识。
export function formatProjectVersion(sha256Hex) {
  return `pv1:${sha256Hex}`
}

export function isValidProjectVersion(value) {
  return typeof value === 'string' && PROJECT_VERSION_RE.test(value)
}

export function isValidTargetObjectId(value) {
  return typeof value === 'string' && TARGET_OBJECT_ID_RE.test(value)
}

const COMMAND_NAMES = Object.freeze(['open', 'motion', 'capture', 'status', 'stop', 'shutdown'])

function isObject(v) {
  return v !== null && typeof v === 'object' && !Array.isArray(v)
}

function nonEmptyString(v) {
  return typeof v === 'string' && v.trim().length > 0
}

/// 校验一条命令信封。
/// 返回 `{ ok: true }` 或 `{ ok: false, code, message }`。
export function validateCommand(envelope) {
  if (!isObject(envelope)) {
    return { ok: false, code: 'invalid_argument', message: '命令信封必须是 JSON 对象' }
  }
  if (typeof envelope.seq !== 'number' || !Number.isInteger(envelope.seq) || envelope.seq < 0) {
    return { ok: false, code: 'invalid_argument', message: 'seq 必须是非负整数' }
  }
  const { command, payload } = envelope
  if (!COMMAND_NAMES.includes(command)) {
    return { ok: false, code: 'invalid_argument', message: `未知命令: ${String(command)}` }
  }
  if (payload !== undefined && !isObject(payload) && !Array.isArray(payload)) {
    return { ok: false, code: 'invalid_argument', message: 'payload 必须是对象' }
  }

  switch (command) {
    case 'open': {
      const p = payload ?? {}
      if (!nonEmptyString(p.project_path)) {
        return { ok: false, code: 'invalid_argument', message: 'open.payload.project_path 必须是非空字符串' }
      }
      if (p.accepted_consents !== undefined && !Array.isArray(p.accepted_consents)) {
        return { ok: false, code: 'invalid_argument', message: 'open.payload.accepted_consents 必须是字符串数组' }
      }
      return { ok: true }
    }
    case 'motion': {
      const p = payload ?? {}
      if (!Array.isArray(p.sequence) || p.sequence.length === 0) {
        return { ok: false, code: 'invalid_argument', message: 'motion.payload.sequence 必须是非空数组' }
      }
      for (const step of p.sequence) {
        if (!isObject(step) || !ACTION_NAMES.includes(step.action)) {
          return { ok: false, code: 'invalid_argument', message: `motion 步骤 action 非法: ${String(step?.action)}` }
        }
        if (typeof step.duration_ms !== 'number' || !Number.isInteger(step.duration_ms) || step.duration_ms <= 0) {
          return { ok: false, code: 'invalid_argument', message: 'motion 步骤 duration_ms 必须是正整数' }
        }
        if (step.blend_ms !== undefined && (typeof step.blend_ms !== 'number' || !Number.isInteger(step.blend_ms) || step.blend_ms < 0)) {
          return { ok: false, code: 'invalid_argument', message: 'motion 步骤 blend_ms 必须是非负整数' }
        }
      }
      if (p.seed !== undefined && (typeof p.seed !== 'number' || !Number.isInteger(p.seed) || p.seed < 0)) {
        return { ok: false, code: 'invalid_argument', message: 'motion.payload.seed 必须是非负整数' }
      }
      return { ok: true }
    }
    case 'capture': {
      const p = payload ?? {}
      if (p.view !== undefined && !nonEmptyString(p.view)) {
        return { ok: false, code: 'invalid_argument', message: 'capture.payload.view 必须是非空字符串' }
      }
      for (const dim of ['width', 'height']) {
        if (p[dim] !== undefined && (typeof p[dim] !== 'number' || !Number.isInteger(p[dim]) || p[dim] <= 0)) {
          return { ok: false, code: 'invalid_argument', message: `capture.payload.${dim} 必须是正整数` }
        }
      }
      if (p.target_object_ids !== undefined) {
        if (!Array.isArray(p.target_object_ids)) {
          return { ok: false, code: 'invalid_argument', message: 'capture.payload.target_object_ids 必须是字符串数组' }
        }
        for (const id of p.target_object_ids) {
          if (!isValidTargetObjectId(id)) {
            return { ok: false, code: 'invalid_argument', message: `非法目标对象 ID（应为 obj:<namespace>:<id>）: ${String(id)}` }
          }
        }
      }
      return { ok: true }
    }
    case 'status':
    case 'shutdown':
      return { ok: true }
    case 'stop': {
      const p = payload ?? {}
      if (p.reason !== undefined && !nonEmptyString(p.reason)) {
        return { ok: false, code: 'invalid_argument', message: 'stop.payload.reason 必须是非空字符串' }
      }
      return { ok: true }
    }
    default:
      return { ok: false, code: 'invalid_argument', message: '未识别的命令' }
  }
}

/// 构造一条事件信封（worker → host）。
export function makeEvent({ seq, event, payload }) {
  return {
    seq,
    ts: new Date().toISOString().replace(/\.\d{3}Z$/, 'Z'),
    event,
    payload: payload ?? {},
  }
}

/// 解析一行 NDJSON 文本为命令信封；失败返回结构化错误。
export function parseCommandLine(line) {
  const text = String(line).trim()
  if (!text) return { ok: false, code: 'invalid_argument', message: '空行' }
  let envelope
  try {
    envelope = JSON.parse(text)
  } catch (err) {
    return { ok: false, code: 'invalid_argument', message: `JSON 解析失败: ${err.message}` }
  }
  const v = validateCommand(envelope)
  if (!v.ok) return v
  return { ok: true, envelope }
}
