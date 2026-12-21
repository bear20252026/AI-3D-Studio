// M1-04 常驻 Node 工作进程编排层（Issue #4）。
//
// 通道约定（与 crates/studio-protocol worker.rs 对齐）：
//  - 协议消息走 stdout，逐行 NDJSON；
//  - 浏览器 / Vite / 引擎诊断走 stderr，不污染协议流；
//  - stdin EOF 只断开控制连接，不关闭场景 / 浏览器 / 布料；stop/shutdown 才回收。
//
// 本文件只做编排；真实引擎在 browser-runtime.mjs，协议校验在 protocol.mjs。
// 引擎可被替换注入（协议桩测试用 StubEngine），真实运行默认 BrowserRuntime。

import fs from 'node:fs'
import path from 'node:path'
import crypto from 'node:crypto'
import { fileURLToPath, pathToFileURL } from 'node:url'

import { MAX_LINE_BYTES, formatProjectVersion, makeEvent, parseCommandLine } from './protocol.mjs'
import { buildSnapshot } from './state.mjs'
import { writeDiagnostic, createStderrLogger } from './diagnostics.mjs'
import { BrowserRuntime, REPO_ROOT } from './browser-runtime.mjs'

const ISO = () => new Date().toISOString().replace(/\.\d{3}Z$/, 'Z')

function digestFile(absPath) {
  const bytes = fs.readFileSync(absPath)
  const sha256 = crypto.createHash('sha256').update(bytes).digest('hex')
  return { bytes: bytes.length, sha256 }
}

export class Worker {
  /**
   * @param {object} opts
   * @param {NodeJS.ReadableStream} opts.stdin
   * @param {NodeJS.WritableStream} opts.stdout
   * @param {NodeJS.WritableStream} opts.stderr
   * @param {object} opts.engine 引擎实例（真实 BrowserRuntime 或测试 StubEngine）
   * @param {string} opts.sessionId
   * @param {number} opts.generation
   * @param {string} opts.runDir
   * @param {boolean} opts.autoBoot 启动后是否自动 open（测试可关）
   * @param {boolean} opts.exitOnShutdown 收到 shutdown 后是否退出进程（测试关闭）
   */
  constructor({ stdin, stdout, stderr, engine, sessionId, generation, runDir, autoBoot = true, exitOnShutdown = true }) {
    this.stdin = stdin
    this.stdout = stdout
    this.stderr = stderr
    this.engine = engine
    this.sessionId = sessionId
    this.generation = generation
    this.runDir = runDir
    this.autoBoot = autoBoot

    this.logger = createStderrLogger(stderr)
    if (this.engine && typeof this.engine === 'object') {
      this.engine.onFault = (code, message) => this.#fault(code, message, { fatal: true })
    }
    this.eventSeq = 0
    this.phase = 'queued'
    this.project = null
    this.rawSnapshot = null
    this.readyAt = null
    this.latestValidFrameAt = null
    this.loadCount = 0
    this.clothProcessIds = []
    this.activeClothConnections = 0
    this.commandQueue = []
    this.processing = false
    this.closing = false
    this.exitOnShutdown = exitOnShutdown
    this.captureCounter = 0

    fs.mkdirSync(this.runDir, { recursive: true })
  }

  // —— 事件写出 ——

  #emit(event, payload) {
    this.eventSeq += 1
    const envelope = makeEvent({ seq: this.eventSeq, event, payload })
    const line = JSON.stringify(envelope)
    if (Buffer.byteLength(line, 'utf8') > MAX_LINE_BYTES) {
      this.logger('事件行超过单行上限，已截断诊断:', event)
    }
    try {
      this.stdout.write(line + '\n')
    } catch (err) {
      this.logger('stdout 写入失败:', err.message)
      this.closing = true
    }
  }

  #fault(code, message, { fatal = false, diagnostic } = {}) {
    if (fatal) this.phase = 'fault'
    let diagnosticPath = null
    if (diagnostic) {
      diagnosticPath = writeDiagnostic(this.runDir, code.replace(/[^a-z0-9]+/gi, '-').replace(/^-|-$/g, ''), diagnostic)
    }
    this.#emit('fault', { code, message, diagnostic_path: diagnosticPath, fatal })
  }

  // —— 身份与快照 ——

  #identity() {
    return {
      pid: process.pid,
      browser_id: this.browserId ?? this.engine?.identity?.browserId ?? null,
      page_id: this.pageId ?? this.engine?.identity?.pageId ?? null,
      webgl_context_id: this.webglContextId ?? this.engine?.identity?.webglContextId ?? null,
      cloth_process_ids: this.clothProcessIds,
      load_count: this.loadCount,
      active_cloth_connections: this.activeClothConnections,
    }
  }

  #refreshClothIdentity() {
    if (!this.engine) return
    this.clothProcessIds = typeof this.engine.clothProcessIds === 'function' ? this.engine.clothProcessIds() : []
    this.activeClothConnections = typeof this.engine.activeClothConnections === 'function' ? this.engine.activeClothConnections() : 0
    const id = this.engine.identity ?? {}
    this.browserId = id.browserId ?? null
    this.pageId = id.pageId ?? null
    this.webglContextId = id.webglContextId ?? null
    this.loadCount = this.engine.loadCount ?? this.loadCount
  }

  #staleReason() {
    switch (this.phase) {
      case 'checking_assets': return 'worker_checking_assets'
      case 'opening_page': return 'worker_opening_page'
      case 'creating_materials': return 'worker_compiling_materials'
      case 'first_frame':
      case 'physics_ready': return 'worker_preparing_scene'
      default: return null
    }
  }

  async #statusSnapshot() {
    this.rawSnapshot = await this.engine.snapshot()
    this.#refreshClothIdentity()
    if (this.rawSnapshot && this.rawSnapshot.ok && this.rawSnapshot.g && Number.isFinite(this.rawSnapshot.g.frames) && this.rawSnapshot.g.frames > 0) {
      this.latestValidFrameAt = ISO()
    }
    const stale = this.phase !== 'running'
    return buildSnapshot({
      sessionId: this.sessionId,
      generation: this.generation,
      identity: this.#identity(),
      project: this.project,
      phase: this.phase,
      raw: this.rawSnapshot,
      readyAt: this.readyAt,
      latestValidFrameAt: this.latestValidFrameAt,
      stale,
      staleReason: stale ? this.#staleReason() : null,
    })
  }

  // —— 命令分发 ——

  async #handleCommand(envelope) {
    const { seq, command, payload } = envelope
    try {
      switch (command) {
        case 'open':
          await this.#cmdOpen(seq, payload ?? {})
          break
        case 'motion':
          await this.#cmdMotion(seq, payload ?? {})
          break
        case 'capture':
          await this.#cmdCapture(seq, payload ?? {})
          break
        case 'status':
          await this.#cmdStatus(seq)
          break
        case 'stop':
          await this.#cmdStop(seq, payload ?? {})
          break
        case 'shutdown':
          await this.#cmdShutdown(seq)
          break
        default:
          this.#fault('invalid_argument', `未知命令: ${command}`)
      }
    } catch (err) {
      const code = err.code && /^[a-z_]+$/.test(err.code) ? err.code : 'worker_failed'
      this.#fault(code, err.message || String(err), { fatal: code === 'worker_failed' || code === 'webgl_context_lost', diagnostic: { error: String(err && err.stack ? err.stack : err) } })
    }
  }

  async #cmdOpen(seq, payload) {
    const absProject = path.resolve(REPO_ROOT, payload.project_path)
    let dig
    try {
      dig = digestFile(absProject)
    } catch (err) {
      this.#fault('missing_assets', `工程读取失败: ${err.message}`, { fatal: true, diagnostic: { project_path: payload.project_path, error: String(err) } })
      return
    }

    if (this.project) {
      const samePath = this.project.path === payload.project_path
      const sameDigest = this.project.sha256 === dig.sha256 && this.project.bytes === dig.bytes
      if (samePath && !sameDigest) {
        this.#fault('project_changed', '同路径工程内容已变更，需要显式重新载入', { diagnostic: { project: this.project, requested: dig } })
        return
      }
      if (!samePath) {
        this.#fault('busy', '已有重型场景在运行，切换工程需显式协调（待 M1-05）', { diagnostic: { project: this.project, requested: payload.project_path } })
        return
      }
      // 同工程同内容：复用，不重载；load_count 保持 1。
      this.logger('open 复用已载入工程，load_count=', this.loadCount)
      this.#emit('state', { snapshot: await this.#statusSnapshot() })
      return
    }

    this.phase = 'checking_assets'
    this.#emit('progress', { phase: this.phase, message: '检查本机授权、资源版本与依赖完整性' })

    try {
      await this.engine.open({ projectPath: payload.project_path, acceptedConsents: payload.accepted_consents ?? [] })
    } catch (err) {
      const code = err.code && /^[a-z_]+$/.test(err.code) ? err.code : 'missing_assets'
      this.phase = 'fault'
      this.#fault(code, err.message || String(err), { fatal: true, diagnostic: { project_path: payload.project_path, error: String(err && err.stack ? err.stack : err) } })
      return
    }

    this.project = {
      path: payload.project_path,
      name: path.basename(absProject),
      bytes: dig.bytes,
      sha256: dig.sha256,
      project_version: formatProjectVersion(dig.sha256),
    }
    this.loadCount = (this.engine.loadCount ?? 1) || 1
    this.readyAt = ISO()
    this.phase = 'running'
    this.#refreshClothIdentity()
    this.#emit('ready', {
      pid: process.pid,
      browser_id: this.#identity().browser_id,
      page_id: this.#identity().page_id,
      webgl_context_id: this.#identity().webgl_context_id,
      load_count: this.loadCount,
      phase: this.phase,
    })
    this.#emit('state', { snapshot: await this.#statusSnapshot() })
  }

  async #cmdMotion(seq, payload) {
    if (!this.project) {
      this.#fault('session_not_found', '尚未打开工程，无法执行 motion')
      return
    }
    this.#emit('progress', { phase: this.phase, message: '执行动作序列' })
    let lastProgressAt = 0
    const onProgress = async () => {
      const now = Date.now()
      if (now - lastProgressAt < 200) return
      lastProgressAt = now
      try {
        this.#emit('state', { snapshot: await this.#statusSnapshot() })
      } catch { /* 进度采样失败不终止动作 */ }
    }
    const result = await this.engine.motion(payload.sequence, onProgress)
    // 动作结束后的最新位置 / 动作 / 布料统计必须回填快照，供独立终端查询。
    this.#emit('state', { snapshot: await this.#statusSnapshot() })
    this.#emit('motion_done', {
      status: result.status ?? 'succeeded',
      ticks: result.ticks ?? 0,
      contact_steps: result.contact_steps ?? 0,
      all_finite: result.all_finite ?? false,
      finished_at: result.finished_at ?? ISO(),
      command_seq: seq,
    })
  }

  async #cmdCapture(seq, payload) {
    if (!this.project) {
      this.#fault('session_not_found', '尚未打开工程，无法 capture')
      return
    }
    this.captureCounter += 1
    const view = payload.view ?? 'current'
    const actionFrame = this.rawSnapshot?.g?.frames ?? null
    const targetObjectIds = Array.isArray(payload.target_object_ids) ? payload.target_object_ids : []
    const captured = await this.engine.capture({
      view,
      width: payload.width,
      height: payload.height,
      actionFrame,
      targetObjectIds,
      projectVersion: this.project?.project_version ?? null,
    })

    const safeView = String(view).replace(/[^a-z0-9_-]+/gi, '-')
    const pngName = `capture-${safeView}-${String(this.captureCounter).padStart(4, '0')}.png`
    const metaName = pngName.replace(/\.png$/, '.json')
    const pngPath = path.join(this.runDir, pngName)
    const metaPath = path.join(this.runDir, metaName)
    fs.writeFileSync(pngPath, captured.pngBytes)
    fs.writeFileSync(metaPath, JSON.stringify(captured.metadata, null, 2), 'utf8')

    this.#emit('capture_done', { png_path: pngPath, metadata: captured.metadata, command_seq: seq })
  }

  async #cmdStatus(seq) {
    const snapshot = await this.#statusSnapshot()
    this.#emit('state', { snapshot })
  }

  async #cmdStop(seq, payload) {
    this.logger('stop 请求:', payload.reason ?? '无原因')
    await this.engine.stop(payload.reason ?? 'session teardown')
    this.phase = 'stopped'
    this.#emit('state', { snapshot: await this.#statusSnapshot() })
  }

  async #cmdShutdown(seq) {
    this.logger('shutdown 请求')
    await this.engine.shutdown()
    this.closing = true
    if (this.exitOnShutdown) process.exit(0)
  }

  // —— 队列与生命周期 ——

  async #drainQueue() {
    if (this.processing) return
    this.processing = true
    while (this.commandQueue.length) {
      const envelope = this.commandQueue.shift()
      await this.#handleCommand(envelope)
      if (this.closing) break
    }
    this.processing = false
  }

  start() {
    const onLine = (line) => {
      if (this.closing) return
      const parsed = parseCommandLine(line)
      if (!parsed.ok) {
        this.#fault(parsed.code ?? 'invalid_argument', parsed.message ?? '命令解析失败')
        return
      }
      const envelope = parsed.envelope
      // status 旁路队列：页面忙于加载 / 运动时也必须立即响应最近快照。
      if (envelope.command === 'status') {
        void this.#handleCommand(envelope)
        return
      }
      this.commandQueue.push(envelope)
      void this.#drainQueue()
    }

    this.stdin.setEncoding('utf8')
    this.stdin.on('data', (chunk) => {
      const text = String(chunk)
      let last = 0
      for (let i = 0; i < text.length; i += 1) {
        if (text[i] === '\n') {
          onLine(text.slice(last, i))
          last = i + 1
        }
      }
      if (last < text.length) onLine(text.slice(last))
    })
    this.stdin.on('end', () => {
      // 控制连接断开：场景 / 浏览器 / 布料保持常驻（除非收到 stop/shutdown）。
      this.logger('stdin EOF：控制连接断开，场景保持常驻')
    })
    this.stdout.on('error', (err) => {
      this.logger('stdout 管道错误:', err.message)
      this.closing = true
    })

    process.on('SIGINT', () => this.#gracefulShutdown('SIGINT'))
    process.on('SIGTERM', () => this.#gracefulShutdown('SIGTERM'))
    process.on('uncaughtException', (err) => {
      if (this.closing) return
      this.logger('uncaughtException:', String(err && err.stack ? err.stack : err))
      try {
        this.#fault('worker_failed', err.message || String(err), { fatal: true, diagnostic: { error: String(err && err.stack ? err.stack : err) } })
      } catch { /* 通道已坏，不再重试 */ }
    })
    process.on('unhandledRejection', (err) => {
      this.logger('unhandledRejection:', String(err))
    })
  }

  async #gracefulShutdown(signal) {
    if (this.closing) return
    this.closing = true
    this.logger('收到信号', signal, '，开始优雅关闭')
    try {
      await this.engine.stop(signal)
    } catch { /* 忽略 */ }
    process.exit(0)
  }
}

function parseArgs(argv) {
  const opts = { sessionId: process.env.HUMANOIT_SESSION_ID, generation: Number(process.env.HUMANOIT_GENERATION ?? 1), runDir: process.env.HUMANOIT_RUN_DIR }
  for (let i = 2; i < argv.length; i += 1) {
    const arg = argv[i]
    if (arg === '--session-id') opts.sessionId = argv[++i]
    else if (arg === '--generation') opts.generation = Number(argv[++i])
    else if (arg === '--run-dir') opts.runDir = argv[++i]
  }
  return opts
}

export async function main() {
  // 保护协议 stdout：任何第三方依赖的 console.log/info 都改写到 stderr。
  const diagLog = createStderrLogger(process.stderr)
  console.log = (...args) => diagLog('[stdout->stderr]', ...args)
  console.info = (...args) => diagLog('[stdout->stderr]', ...args)
  console.debug = (...args) => diagLog('[stdout->stderr]', ...args)
  const opts = parseArgs(process.argv)
  const sessionId = opts.sessionId || 'studio-session'
  const generation = Number.isFinite(opts.generation) && opts.generation > 0 ? opts.generation : 1
  const stamp = new Date().toISOString().replace(/[-:T.Z]/g, '').slice(0, 14)
  const runDir = opts.runDir || path.join(REPO_ROOT, 'work', 'studio-runs', `${sessionId}-${stamp}`)

  // 依赖缺失时仍构造引擎，便于把 missing_assets 故障通过协议回报；
  // 真实缺失清单在 open 阶段由 probePrerequisites() 再次核验。
  const engine = new BrowserRuntime({ logger: createStderrLogger(process.stderr), sessionId, generation, runDir })

  const worker = new Worker({
    stdin: process.stdin,
    stdout: process.stdout,
    stderr: process.stderr,
    engine,
    sessionId,
    generation,
    runDir,
  })
  worker.start()
}

// 仅在作为入口直接运行时启动。
const isMain = Boolean(process.argv[1]) && pathToFileURL(process.argv[1]).href === import.meta.url
if (isMain) {
  void main()
}
