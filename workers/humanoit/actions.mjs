// 动作序列驱动（适配层输入控制模块）。
//
// 所有页面输入集中在本模块：walk/run 复用原版按键（W 前进，Shift 奔跑），
// jump 触发原版跳跃缓冲（Space），land 等待落地。本模块只驱动真实页面输入，
// 不修改角色逻辑，也不把测试片段写进角色逻辑。
//
// 每个阶段记录：起止状态、水平位移、峰值高度、腾空事件、布料 ticks 与接触
// steps 增量、all_finite。

import { mapActionName } from './state.mjs'

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

export class MotionDriver {
  /**
   * @param {object} opts
   * @param {object} opts.runtime 真实运行时（提供 keyDown/keyUp/press/evaluate/wait/snapshot）
   * @param {import('./diagnostics.mjs').DiagnosticLogger} opts.logger
   */
  constructor({ runtime, logger }) {
    this.runtime = runtime
    this.logger = logger
  }

  async #sample() {
    const raw = await this.runtime.snapshot()
    if (!raw || !raw.ok) return null
    return {
      action: mapActionName(raw.g.action),
      frames: raw.g.frames,
      x: raw.g.x,
      y: raw.g.y,
      z: raw.g.z,
      height: raw.g.height,
      speed: raw.g.speed,
      vy: raw.g.vy,
      ticks: raw.solver.ticks,
      contactSteps: raw.contacts.steps,
      allFinite: raw.finite,
    }
  }

  /// 应用单个动作步的按键状态。
  async #applyStep(step) {
    const rt = this.runtime
    switch (step.action) {
      case 'idle':
        await rt.keyUp('KeyW')
        await rt.keyUp('ShiftLeft')
        await rt.keyUp('KeyA')
        await rt.keyUp('KeyD')
        break
      case 'walk':
        await rt.keyUp('ShiftLeft')
        await rt.keyDown('KeyW')
        break
      case 'run':
        await rt.keyDown('KeyW')
        await rt.keyDown('ShiftLeft')
        break
      case 'jump':
        await rt.press('Space')
        break
      case 'land':
        // 落地阶段：松开移动键，等待回到地面。
        await rt.keyUp('KeyW')
        await rt.keyUp('ShiftLeft')
        await rt.keyUp('KeyA')
        await rt.keyUp('KeyD')
        break
      case 'turn_left':
        await rt.keyDown('KeyA')
        break
      case 'turn_right':
        await rt.keyDown('KeyD')
        break
      default:
        break
    }
  }

  async #waitGround(sample, timeoutMs = 3000) {
    const deadline = Date.now() + timeoutMs
    while (Date.now() < deadline) {
      const s = await this.#sample()
      if (s && s.height <= 0.001 && s.speed < 0.1) return s
      await sleep(60)
    }
    return sample
  }

  /**
   * 执行整条动作序列。
   * @param {Array<{action:string,duration_ms:number,blend_ms?:number}>} sequence
   */
  async run(sequence, onProgress = null) {
    const startedAt = new Date().toISOString().replace(/\.\d{3}Z$/, 'Z')
    const baseline = await this.#sample()
    const stages = []
    let airborneEvent = null
    const emitProgress = async () => {
      if (!onProgress) return
      try { await onProgress() } catch { /* 进度回调失败不影响动作 */ }
    }

    const POLL_MS = 60
    for (const step of sequence) {
      const stepStart = await this.#sample()
      await this.#applyStep(step)
      let peak = stepStart?.height ?? 0
      let elapsed = 0
      let lastProgress = 0
      while (elapsed < step.duration_ms) {
        const slice = Math.min(POLL_MS, step.duration_ms - elapsed)
        await sleep(slice)
        elapsed += slice
        const s = await this.#sample()
        if (s) peak = Math.max(peak, s.height)
        if (elapsed - lastProgress >= 240) {
          lastProgress = elapsed
          await emitProgress()
        }
      }
      if (step.blend_ms) await sleep(step.blend_ms)
      await emitProgress()
      const stepEnd = await this.#sample()

      let peakHeight = 0
      let displacement = 0
      if (stepStart && stepEnd) {
        peakHeight = Math.max(peak - stepStart.height, 0)
        displacement = Math.hypot(stepEnd.x - stepStart.x, stepEnd.z - stepStart.z)
      }
      if (step.action === 'jump' && peak > 0.05) {
        airborneEvent = { at: new Date().toISOString().replace(/\.\d{3}Z$/, 'Z'), height: peak }
      }
      stages.push({ step: step.action, start: stepStart, end: stepEnd, displacement, peakHeight, airborne: airborneEvent })
    }

    if (sequence.some((s) => s.action === 'land')) {
      await this.#waitGround(baseline)
    }

    // 结束动作时确保松开移动键，避免动作序列结束后角色仍在走。
    try {
      await this.runtime.keyUp('KeyW')
      await this.runtime.keyUp('ShiftLeft')
      await this.runtime.keyUp('KeyA')
      await this.runtime.keyUp('KeyD')
    } catch { /* 忽略按键清理失败 */ }
    const final = await this.#sample()
    const allFinite = Boolean(final?.allFinite)
    const ticks = final?.ticks ?? 0
    const contactSteps = final?.contactSteps ?? 0
    return {
      status: allFinite ? 'succeeded' : 'failed',
      ticks,
      contact_steps: contactSteps,
      all_finite: allFinite,
      finished_at: new Date().toISOString().replace(/\.\d{3}Z$/, 'Z'),
      stages,
      started_at: startedAt,
    }
  }
}
