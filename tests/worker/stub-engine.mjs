// 协议测试桩引擎（不是原版运行证据）。
//
// 本文件只用于把协议循环与真实引擎解耦：验证 NDJSON 双流、命令 / 事件信封、
// 错误命令、顺序与异步完成、motion 期间 status 响应、stop/shutdown 语义。
// 桩内的数值、身份、后端字符串均为测试占位，不代表真实原版运行结果。

import crypto from 'node:crypto'

const ISO = () => new Date().toISOString().replace(/\.\d{3}Z$/, 'Z')
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

export class StubEngine {
  constructor({ motionDelay = 30, snapshotOverrides = null } = {}) {
    this.motionDelay = motionDelay
    this.snapshotOverrides = snapshotOverrides
    this.opened = false
    this.stopped = false
    this.shutdownCalled = false
    this.stopReasons = []
    this.captures = []
    this.motions = []
    this.identity = {
      browserId: 'browser-1',
      pageId: 'page-7f3a',
      webglContextId: 'gl-ctx-2',
    }
    this.loadCount = 0
    this.clothConnections = [{ pid: 91, label: 'cloth-91' }]
  }

  async open({ projectPath } = {}) {
    this.opened = true
    this.projectPath = projectPath
    this.loadCount = 1
    return this.identity
  }

  async snapshot() {
    const base = {
      ok: true,
      g: { x: 3.61, y: 0.05, z: -0.42, height: 0.05, action: '奔跑', frames: 776, speed: 1.8, vy: 0 },
      solver: { ticks: 2510, steps: 604, state: '实时', count: 1792 },
      contacts: { steps: 604, state: '实时' },
      gpu: 'Stub Renderer (协议桩)',
      face: true,
      finite: true,
      bodyVertices: 54412,
      canvas: { width: 1770, height: 1340 },
      renderer: { backend: 'webgl', triangles: 12345 },
    }
    return this.snapshotOverrides ? { ...base, ...this.snapshotOverrides } : base
  }

  async motion(sequence) {
    this.motions.push(sequence)
    await sleep(this.motionDelay)
    return {
      status: 'succeeded',
      ticks: 1284,
      contact_steps: 312,
      all_finite: true,
      finished_at: ISO(),
    }
  }

  async capture({ view, width, height, actionFrame, targetObjectIds, projectVersion } = {}) {
    this.captures.push({ view, width, height, targetObjectIds })
    const pngBytes = Buffer.from('stub-png-bytes')
    const sampleTime = ISO()
    const stubVersion = projectVersion ?? `pv1:${'a'.repeat(64)}`
    return {
      pngBytes,
      metadata: {
        session_id: 'demo',
        generation: 1,
        action_frame: actionFrame ?? 412,
        camera: { view: view ?? 'current' },
        width: width ?? 1770,
        height: height ?? 1340,
        format: 'png',
        render_backend: 'webgl',
        physics_sample_time: sampleTime,
        project_version: stubVersion,
        target_object_ids: Array.isArray(targetObjectIds) ? targetObjectIds : [],
        file_sha256: crypto.createHash('sha256').update(pngBytes).digest('hex'),
        bytes: pngBytes.length,
      },
      width: 1770,
      height: 1340,
      sha256: crypto.createHash('sha256').update(pngBytes).digest('hex'),
    }
  }

  async stop(reason) {
    this.stopped = true
    this.stopReasons.push(reason ?? null)
  }

  async shutdown() {
    this.shutdownCalled = true
    await this.stop('shutdown')
  }

  clothProcessIds() {
    return this.clothConnections.map((c) => `cloth-${c.pid}`)
  }

  activeClothConnections() {
    return this.clothConnections.length
  }
}
