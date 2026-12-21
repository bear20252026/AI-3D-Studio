// M1-04 真实原版运行时引擎（Playwright + 原版 Vite + ThreadFit Python 子进程）。
//
// 设计约束（对应 Issue #4 验收清单）：
//  - 一个页面、一个 WebGL 上下文、一条（按设计的）ThreadFit 桥；load_count 计数。
//  - 显式加载指定 .humanoit 工程；缺工程 / 读取失败 / 动漫脸失活 / 硬件 WebGL
//    不可用 / 上下文丢失时 fault + 诊断落盘，禁止静默改用内置霜翎或降画质。
//  - 每个布料 WebSocket 连接对应的 Python fabric 子进程 PID / 端口 / 连接数可核查。
//  - 复用 humanoit/node_modules 内的 playwright-core / vite / ws；这些依赖仅在
//    真实运行时动态导入，协议桩测试与 `node --check` 不加载它们。
//
// 本模块不修改 game/ 原文件；服务端中间件与布料进程追踪按 game/server.mjs 原规则
// 在本目录内复刻，端口改为独立回环临时端口。

import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import crypto from 'node:crypto'
import net from 'node:net'
import { spawn } from 'node:child_process'
import { fileURLToPath, pathToFileURL } from 'node:url'

import { PAGE_EXTRACTOR } from './state.mjs'
import { MotionDriver } from './actions.mjs'
import { formatProjectVersion } from './protocol.mjs'

export const REPO_ROOT = path.resolve(fileURLToPath(new URL('../../', import.meta.url)))

const HUMANOIT_DIR = path.join(REPO_ROOT, 'humanoit')
const CONTACT_DIR = path.join(REPO_ROOT, 'output', 'Contact')

function randomHex(n) {
  return crypto.randomBytes(n).toString('hex')
}

/// 探测本机前置依赖（不发起浏览器启动）。返回缺失项列表。
export function probePrerequisites() {
  const missing = []
  const nodeModules = path.join(HUMANOIT_DIR, 'node_modules')
  const required = [
    ['vite', path.join(nodeModules, 'vite', 'dist', 'node', 'index.js')],
    ['ws', path.join(nodeModules, 'ws', 'wrapper.mjs')],
    ['playwright-core', path.join(nodeModules, 'playwright-core', 'index.mjs')],
  ]
  for (const [name, file] of required) {
    if (!fs.existsSync(file)) missing.push(`${name}（${path.relative(REPO_ROOT, file)} 缺失）`)
  }
  for (const asset of ['weights.bin', 'bindings.json']) {
    const file = path.join(CONTACT_DIR, asset)
    if (!fs.existsSync(file)) missing.push(`output/Contact/${asset} 缺失`)
  }
  return missing
}

function pickPort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer()
    srv.on('error', reject)
    srv.listen(0, '127.0.0.1', () => {
      const { port } = srv.address()
      srv.close(() => resolve(port))
    })
  })
}

export class BrowserRuntime {
  /**
   * @param {object} opts
   * @param {import('./diagnostics.mjs').DiagnosticLogger} opts.logger
   * @param {string} opts.sessionId
   * @param {number} opts.generation
   * @param {string} opts.runDir
   */
  constructor({ logger, sessionId, generation, runDir, onFault = null }) {
    this.logger = logger
    this.sessionId = sessionId
    this.generation = generation
    this.runDir = runDir
    this.onFault = onFault

    this.httpServer = null
    this.wss = null
    this.browser = null
    this.page = null
    this.vite = null

    this.clothConnections = new Map() // ws -> { pid, port, label, child, connectedAt }
    this.projectDigest = null
    this.loadCount = 0
    this.identity = {
      browserId: `browser-${randomHex(6)}`,
      pageId: `page-${randomHex(6)}`,
      webglContextId: `gl-ctx-${randomHex(6)}`,
    }
    this.readyAt = null
    this.latestValidFrameAt = null
    this.lastBackend = 'unknown'
    this.lastGpu = null
    this.phase = 'queued'
    this.stopped = false
  }

  clothProcessIds() {
    return [...this.clothConnections.values()].map((c) => `cloth-${c.pid}`)
  }

  activeClothConnections() {
    return this.clothConnections.size
  }

  async #dynamicDeps() {
    const [vite, ws, playwright] = await Promise.all([
      import(pathToFileURL(path.join(HUMANOIT_DIR, 'node_modules', 'vite', 'dist', 'node', 'index.js')).href),
      import(pathToFileURL(path.join(HUMANOIT_DIR, 'node_modules', 'ws', 'wrapper.mjs')).href),
      import(pathToFileURL(path.join(HUMANOIT_DIR, 'node_modules', 'playwright-core', 'index.mjs')).href),
    ])
    return { vite, ws, playwright }
  }

  /// 显式加载指定工程。
  async open({ projectPath, acceptedConsents }) {
    const missing = probePrerequisites()
    if (missing.length) {
      const err = new Error('缺少必需本机依赖: ' + missing.join('; '))
      err.code = 'missing_assets'
      throw err
    }

    const absProject = path.resolve(REPO_ROOT, projectPath)
    if (!fs.existsSync(absProject)) {
      const err = new Error(`工程文件不存在: ${projectPath}`)
      err.code = 'missing_assets'
      throw err
    }
    const projectBytes = fs.readFileSync(absProject)
    const sha256 = crypto.createHash('sha256').update(projectBytes).digest('hex')
    this.projectDigest = {
      path: projectPath,
      name: path.basename(absProject),
      bytes: projectBytes.length,
      sha256,
      project_version: formatProjectVersion(sha256),
    }

    // 原 server.mjs 环境变量约定。
    process.env.HUMANOIT_PACKAGES_ROOT ??= path.join(os.homedir(), 'Humanoit', 'PrivateAssets', 'Companion', 'Packages')
    process.env.HUMANOIT_EPIC_ROOT ??= path.join(os.homedir(), 'Humanoit', 'Caches', 'QA-29ef3b4d')

    this.phase = 'checking_assets'
    const { vite, ws, playwright } = await this.#dynamicDeps()

    const port = await pickPort()
    const host = '127.0.0.1'
    const address = `http://${host}:${port}`

    // 工程 / 配套数据映射（原 game/server.mjs 规则；工程字节在内存中提供）。
    const assetFiles = new Map([
      ['Lilia-Contact.humanoit', { kind: 'memory', bytes: projectBytes }],
      ['weights.bin', { kind: 'file', file: path.join(CONTACT_DIR, 'weights.bin') }],
      ['bindings.json', { kind: 'file', file: path.join(CONTACT_DIR, 'bindings.json') }],
    ])
    const types = {
      '.mjs': 'text/javascript',
      '.html': 'text/html',
      '.css': 'text/css',
      '.json': 'application/json',
      '.png': 'image/png',
      '.svg': 'image/svg+xml',
    }

    const gamePlugin = {
      name: 'studio-worker-game',
      configureServer(s) {
        s.middlewares.use((req, res, next) => {
          const name = (req.url || '').split('?')[0]
          if (name === '/' || name === '/play') {
            res.writeHead(302, { location: '/play/' })
            res.end()
            return
          }
          if (!name.startsWith('/play/')) return next()
          const key = name.slice(6) || 'index.html'
          const asset = assetFiles.get(key) ?? (/^[a-zA-Z0-9.-]+$/.test(key) && types[path.extname(key)] ? { kind: 'file', file: path.join(REPO_ROOT, 'game', key) } : null)
          if (!asset) {
            res.writeHead(404)
            res.end('not found')
            return
          }
          if (asset.kind === 'memory') {
            res.writeHead(200, { 'Content-Type': 'application/octet-stream', 'Cache-Control': 'no-store', 'Content-Length': asset.bytes.length })
            res.end(asset.bytes)
            return
          }
          if (!fs.existsSync(asset.file)) {
            res.writeHead(404)
            res.end('not found')
            return
          }
          res.writeHead(200, { 'Content-Type': (types[path.extname(asset.file)] ?? 'application/octet-stream') + ';charset=utf-8', 'Cache-Control': 'no-store', 'Content-Length': fs.statSync(asset.file).size })
          fs.createReadStream(asset.file).pipe(res)
        })
      },
    }

    this.phase = 'opening_page'
    // Vite 默认 logger 用 console.log 写 stdout，会污染 worker 的 NDJSON 协议流；
    // 通过 customLogger 全部导向 stderr 诊断日志。
    const viteLogger = {
      hasWarned: false,
      info: (...args) => this.logger('[vite]', ...args),
      warn: (...args) => this.logger('[vite:warn]', ...args),
      warnOnce: (...args) => this.logger('[vite:warn]', ...args),
      error: (...args) => this.logger('[vite:error]', ...args),
      clearScreen: () => {},
    }
    this.vite = await vite.createServer({
      root: HUMANOIT_DIR,
      mode: 'backend',
      plugins: [gamePlugin],
      customLogger: viteLogger,
      server: { host, port, strictPort: true, hmr: false, cors: false },
    })
    await this.vite.listen()
    this.httpServer = this.vite.httpServer

    // 布料 WebSocket：每个连接一个 Python fabric 子进程（原 server.mjs 规则）。
    this.wss = new ws.WebSocketServer({ noServer: true, maxPayload: 1048576 })
    this.httpServer.on('upgrade', (req, stream, head) => {
      if (req.url !== '/fabric') return
      if (req.headers.origin !== address || req.headers.host !== `${host}:${port}` || this.clothConnections.size >= 6) {
        stream.destroy()
        return
      }
      this.wss.handleUpgrade(req, stream, head, (socket) => this.#onClothConnection(socket, port))
    })

    const channel = process.env.HUMANOIT_BROWSER || 'chrome'
    if (!['chrome', 'msedge'].includes(channel)) throw new Error('HUMANOIT_BROWSER 只能是 chrome 或 msedge')
    this.browser = await playwright.chromium.launch({
      channel,
      headless: true,
      args: ['--enable-gpu', '--disable-gpu-watchdog', '--disable-background-timer-throttling'],
    })
    this.page = await this.browser.newPage({ viewport: { width: 1770, height: 1340 } })
    this.page.on('pageerror', (e) => this.logger('pageerror:', String(e && e.stack ? e.stack : e)))
    this.page.on('crash', () => this.#onPageCrash())

    await this.page.goto(`${address}/play/`, { waitUntil: 'commit', timeout: 120000 })

    this.phase = 'creating_materials'
    // 等待物理回包（原版 gametest 就绪条件：solver.stats.ticks > 5）。
    await this.page.waitForFunction(() => window.game && game.a.solver.stats.ticks > 5, null, { timeout: 240000 })

    // 显式核验动漫脸与硬件 WebGL；失活/软件渲染必须 fault，禁止回退内置角色。
    const check = await this.page.evaluate(() => {
      const { c } = game
      const gl = c.stage.renderer.getContext()
      const ext = gl.getExtension('WEBGL_debug_renderer_info')
      const gpu = ext ? gl.getParameter(ext.UNMASKED_RENDERER_WEBGL) : null
      return { face: Boolean(c.stage.figure.animeFaceActive), gpu, lost: gl.isContextLost() }
    })
    if (check.lost) {
      const err = new Error('WebGL 上下文在加载阶段已丢失')
      err.code = 'webgl_context_lost'
      throw err
    }
    if (!check.face) {
      const err = new Error('Anime 面部未能启用（禁止回退内置角色）')
      err.code = 'missing_assets'
      throw err
    }
    if (!check.gpu || /swiftshader|llvmpipe|software adapter/i.test(check.gpu)) {
      const err = new Error(`硬件 WebGL 不可用（gpu=${check.gpu}）`)
      err.code = 'webgl_context_lost'
      throw err
    }

    this.loadCount += 1
    this.readyAt = new Date().toISOString().replace(/\.\d{3}Z$/, 'Z')
    this.phase = 'running'
    return this.identity
  }

  #onClothConnection(socket, port) {
    const child = spawn(process.platform === 'win32' ? 'python' : 'python3', ['-B', '-u', 'game/fabric.py'], {
      cwd: REPO_ROOT,
      windowsHide: true,
      stdio: ['pipe', 'pipe', 'inherit'],
    })
    const entry = { pid: child.pid, port, label: `cloth-${child.pid}`, child, connectedAt: Date.now() }
    this.clothConnections.set(socket, entry)
    this.logger('cloth 子进程已启动:', entry.label, 'pid=', entry.pid)

    let incoming = Buffer.alloc(0)
    let n = 0
    child.stdout.on('data', (piece) => {
      incoming = Buffer.concat([incoming, piece])
      while (incoming.length >= 4 && (n = incoming.readUInt32LE(0)) <= incoming.length - 4) {
        if (socket.readyState === 1) socket.send(incoming.subarray(4, 4 + n))
        incoming = incoming.subarray(4 + n)
      }
    })
    child.once('error', (e) => {
      this.logger('cloth 子进程错误:', e.message)
      socket.close()
    })
    child.once('exit', (code) => {
      this.clothConnections.delete(socket)
      this.logger('cloth 子进程退出: pid=', child.pid, 'code=', code)
      if (socket.readyState === 1) socket.close()
    })
    socket.on('message', (data) => {
      const prefix = Buffer.alloc(4)
      prefix.writeUInt32LE(data.length)
      child.stdin.write(prefix)
      child.stdin.write(data)
    })
    socket.on('error', () => socket.close())
    socket.once('close', () => {
      this.clothConnections.delete(socket)
      try { child.stdin.end() } catch { /* 已退出 */ }
    })
  }

  #onPageCrash() {
    if (this.stopped) return
    this.phase = 'fault'
    this.logger('页面崩溃 / WebGL 上下文丢失')
    this.onFault?.('worker_failed', '页面崩溃或 WebGL 上下文丢失，场景不可恢复')
  }

  async snapshot() {
    if (!this.page) return null
    const raw = await this.page.evaluate(PAGE_EXTRACTOR)
    if (raw && raw.ok) {
      this.lastBackend = raw.renderer?.backend ?? 'unknown'
      this.lastGpu = typeof raw.gpu === 'string' && raw.gpu.trim() ? raw.gpu.trim() : null
      if (raw.g && Number.isFinite(raw.g.frames) && raw.g.frames > 0) {
        this.latestValidFrameAt = new Date().toISOString().replace(/\.\d{3}Z$/, 'Z')
      }
    }
    return raw
  }

  async motion(sequence, onProgress = null) {
    const driver = new MotionDriver({ runtime: this, logger: this.logger })
    return driver.run(sequence, onProgress)
  }

  async capture({ view, width, height, actionFrame, targetObjectIds, projectVersion }) {
    if (!this.page) throw new Error('页面尚未打开')
    // 物理采样时间与动作帧 / 相机在同一抓帧批次记录：evaluate 返回页面内当前帧号，
    // 采样时间在批次返回后立即落定，供 M4 按同一时刻复核。
    const sampleTime = new Date().toISOString().replace(/\.\d{3}Z$/, 'Z')
    const result = await this.page.evaluate(async (view) => {
      const { game } = window
      const before = { ...game.view }
      // 视角：back/front/face 走原版 viewMode；side 使用原版水平侧向相机参数。
      if (view === 'side') {
        Object.assign(game.view, { yaw: game.g.heading + Math.PI / 2, pitch: 0.105, dist: 4.12, focus: 0.91 })
      } else if (view) {
        game.viewMode(view)
      }
      // 等原版渲染循环应用相机参数（camera() 在 rAF 中调用）。
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))
      const stage = game.c.stage
      const renderer = stage.renderer
      // 必须调用原版 stage.render 包装（设置 scene/camera），不能把
      // {studioOnly:true} 直接传给 THREE.WebGLRenderer.render(scene,camera)。
      stage.render({ studioOnly: true })
      const canvas = renderer.domElement
      if (renderer.getContext().isContextLost()) throw new Error('WebGL 上下文丢失')
      const url = canvas.toDataURL('image/png')
      const cam = renderer.camera
      const target = stage.orbit.target.toArray()
      Object.assign(game.view, before)
      return {
        url,
        width: canvas.width,
        height: canvas.height,
        fov: cam.fov,
        position: cam.position.toArray(),
        target,
        frame: Number.isFinite(game.g?.frames) ? game.g.frames : null,
        triangles: Number(renderer.info?.render?.triangles ?? 0),
      }
    }, view)

    if (!result.url || !result.url.startsWith('data:image/png;base64,')) {
      throw new Error('抓帧失败：画布未返回 PNG 数据')
    }
    const pngBytes = Buffer.from(result.url.split(',')[1], 'base64')
    const sha256 = crypto.createHash('sha256').update(pngBytes).digest('hex')

    const camera = { view: view ?? 'current' }
    if (Number.isFinite(result.fov)) camera.fov_degrees = result.fov
    if (result.position) camera.position = { x: result.position[0], y: result.position[1], z: result.position[2] }
    if (result.target) camera.target = { x: result.target[0], y: result.target[1], z: result.target[2] }

    const metadata = {
      session_id: this.sessionId,
      generation: this.generation,
      action_frame: result.frame ?? actionFrame ?? null,
      camera,
      width: result.width,
      height: result.height,
      ...(width !== undefined || height !== undefined
        ? { requested_width: width ?? null, requested_height: height ?? null }
        : {}),
      format: 'png',
      render_backend: this.lastGpu ?? this.lastBackend ?? 'unknown',
      physics_sample_time: sampleTime,
      project_version: projectVersion ?? this.projectDigest?.project_version ?? null,
      target_object_ids: Array.isArray(targetObjectIds) ? targetObjectIds : [],
      file_sha256: sha256,
      bytes: pngBytes.length,
    }
    return { pngBytes, metadata, width: result.width, height: result.height, sha256 }
  }

  // —— 输入控制 passthrough（供 actions.mjs 调用）——
  async keyDown(code) {
    if (this.page) await this.page.keyboard.down(code)
  }

  async keyUp(code) {
    if (this.page) await this.page.keyboard.up(code)
  }

  async press(code) {
    if (this.page) await this.page.keyboard.press(code)
  }

  async evaluatePage(fn, arg) {
    if (this.page) return this.page.evaluate(fn, arg)
    return null
  }

  async wait(ms) {
    if (this.page) await this.page.waitForTimeout(ms)
  }

  async stop(reason) {
    this.stopped = true
    this.phase = 'stopped'
    this.logger('stop 会话:', reason ?? '无原因')
    const children = [...this.clothConnections.values()].map((c) => c.child)
    this.clothConnections.clear()
    await Promise.all(children.map((child) => new Promise((resolve) => {
      const done = () => resolve()
      child.once('exit', done)
      try { child.kill() } catch { /* 已退出 */ }
      setTimeout(done, 1000).unref()
    })))
    if (this.page) { try { await this.page.close() } catch { /* 忽略 */ } }
    if (this.browser) { try { await this.browser.close() } catch { /* 忽略 */ } }
    if (this.vite) { try { await this.vite.close() } catch { /* 忽略 */ } }
    this.page = null
    this.browser = null
    this.vite = null
    this.httpServer = null
    this.wss = null
  }

  async shutdown() {
    await this.stop('shutdown')
  }
}
