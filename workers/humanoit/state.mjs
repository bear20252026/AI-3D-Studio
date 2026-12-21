// 页面原始状态 → 协议 SessionSnapshot 映射。
//
// 页面侧采集脚本（PAGE_EXTRACTOR）在 browser-runtime 内执行，读取
// window.game（play.mjs 末尾挂载）：g 为世界状态，a 为 actor
// （a.solver.stats 布料 ticks/steps，a.contacts.stats 接触 steps），
// c 为角色上下文（c.gpu、c.stage.figure.animeFaceActive）。

// 原版动作中文标签 → 协议动作枚举（payloads.rs MotionStep.action）。
const ACTION_LABELS = {
  待机: 'idle',
  行走: 'walk',
  奔跑: 'run',
  起跳: 'jump',
  下落: 'land',
}

export function mapActionName(label) {
  if (!label) return 'idle'
  return ACTION_LABELS[label] ?? (typeof label === 'string' && /^[a-z_]+$/.test(label) ? label : 'idle')
}

/// 页面侧采集函数（在浏览器 evaluate 中以函数体形式执行）。
/// 注意：这里只读取原版公开状态，不修改角色逻辑、不写入测试片段。
export const PAGE_EXTRACTOR = `(() => {
  const out = { ok: false }
  try {
    const { g, a, c } = game
    const solver = a.solver?.stats ?? {}
    const contacts = a.contacts?.stats ?? {}
    const meshes = a.meshes ?? []
    // m.p 为 Float32Array（不是 Array）；逐元素检查所有网格数值有限。
    const finite = meshes.every((m) => {
      const p = m && m.p
      if (!p || typeof p.length !== 'number') return false
      for (let i = 0; i < p.length; i += 1) {
        if (!Number.isFinite(p[i])) return false
      }
      return true
    })
    const renderer = c.stage?.renderer
    const canvas = renderer?.domElement
    let backend = 'unknown'
    try {
      if (canvas && renderer.getContext) {
        const gl = renderer.getContext()
        backend = gl instanceof WebGL2RenderingContext ? 'webgl' : gl instanceof WebGLRenderingContext ? 'webgl' : 'unknown'
      }
    } catch (e) { backend = 'unknown' }
    out.ok = true
    out.g = { x: g.x, y: g.y, z: g.z, height: g.y, action: g.action, frames: g.frames, speed: g.speed, vy: g.vy }
    out.solver = { ticks: Number(solver.ticks ?? 0), steps: Number(solver.steps ?? 0), state: solver.state ?? '', count: Number(solver.count ?? 0) }
    out.contacts = { steps: Number(contacts.steps ?? 0), state: contacts.state ?? '' }
    out.gpu = c.gpu ?? null
    out.face = Boolean(c.stage?.figure?.animeFaceActive)
    out.finite = finite
    out.bodyVertices = Number(c.stage?.figure?.geometry?.attributes?.position?.count ?? 0)
    out.canvas = canvas ? { width: canvas.width, height: canvas.height } : null
    out.renderer = { backend, triangles: Number(renderer?.info?.render?.triangles ?? 0) }
    out.collected_at = new Date().toISOString().replace(/\.\d{3}Z$/, 'Z')
  } catch (e) {
    out.error = String(e && e.message ? e.message : e)
  }
  return out
})()`

function finiteNumber(v) {
  return typeof v === 'number' && Number.isFinite(v)
}

/// 由页面原始采集结果构造 SessionSnapshot。
///
/// @param {object} opts
/// @param {string} opts.sessionId
/// @param {number} opts.generation
/// @param {object} opts.identity WorkerIdentity 字段（pid/browser_id/...）
/// @param {object|null} opts.project ProjectDigest
/// @param {string} opts.phase LoadPhase 字面量
/// @param {object|null} opts.raw PAGE_EXTRACTOR 的返回
/// @param {string|null} opts.readyAt
/// @param {string|null} opts.latestValidFrameAt
/// @param {boolean} opts.stale
/// @param {string|null} opts.staleReason
export function buildSnapshot({
  sessionId,
  generation,
  identity,
  project,
  phase,
  raw,
  readyAt,
  latestValidFrameAt,
  stale,
  staleReason,
}) {
  const snapshot = {
    session_id: sessionId,
    generation,
    worker: {
      pid: identity.pid ?? null,
      browser_id: identity.browser_id ?? null,
      page_id: identity.page_id ?? null,
      webgl_context_id: identity.webgl_context_id ?? null,
      cloth_process_ids: identity.cloth_process_ids ?? [],
      load_count: identity.load_count ?? 0,
      active_cloth_connections: identity.active_cloth_connections ?? 0,
    },
    phase,
    collected_at: new Date().toISOString().replace(/\.\d{3}Z$/, 'Z'),
    latest_valid_frame_at: latestValidFrameAt ?? null,
    ready_at: readyAt ?? null,
    stale: Boolean(stale),
    stale_reason: staleReason ?? null,
  }
  if (project) snapshot.project = project

  if (raw && raw.ok) {
    const g = raw.g
    const actionName = mapActionName(g.action)
    snapshot.action = { name: actionName }
    if (finiteNumber(g.frames)) snapshot.action.frame = g.frames
    if (raw.collected_at) snapshot.action.since = raw.collected_at

    snapshot.position = {
      x: finiteNumber(g.x) ? g.x : 0,
      y: finiteNumber(g.y) ? g.y : 0,
      z: finiteNumber(g.z) ? g.z : 0,
      height: finiteNumber(g.height) ? g.height : 0,
    }

    const ticks = finiteNumber(raw.solver.ticks) ? raw.solver.ticks : 0
    const contactSteps = finiteNumber(raw.contacts.steps) ? raw.contacts.steps : 0
    snapshot.cloth = {
      ticks,
      contact_steps: contactSteps,
      all_finite: Boolean(raw.finite),
    }
  } else {
    snapshot.action = null
    snapshot.position = null
    snapshot.cloth = null
  }
  return snapshot
}
