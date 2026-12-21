// M1-02 original baseline collection driver (standalone, read-only against repo).
//
// This driver mirrors the lifecycle used by game/server.mjs + tools/gamecheck.mjs
// but runs on its own loopback port and its own run directory. It does NOT
// modify game/, tools/, output/ or resources/.
//
// Two modes:
//   * Blocked: the environment probe finds missing authorized assets, missing
//     node_modules, or no GPU browser. The driver writes a blocked record into
//     the run directory and exits with code 2. It never synthesizes live PNGs
//     or motion metrics.
//   * Live (only on a machine with the original authorized install): start an
//     isolated Vite server + headless browser, load output/Lilia-Contact.humanoit,
//     capture cold-start milestones, walk/run/jump/land motion metrics, and
//     repeat same-camera screenshots.
//
// Usage:
//   node tests/baseline/node/collect.mjs [options]
//
// Options / env vars:
//   --project PATH          original project (default output/Lilia-Contact.humanoit)
//   --port PORT             isolated loopback port (env BASELINE_PORT, default 5891)
//   --repeat N              same-camera repeat captures at idle (env BASELINE_REPEAT, default 3)
//   --viewport WxH          fixed viewport (env BASELINE_VIEWPORT, default 1340x830)
//   --run-id ID             run id (env BASELINE_RUN_ID)
//   --out DIR               run directory (env BASELINE_RUN_DIR; default work/studio-runs/<run-id>)
//   --browser chrome|msedge  browser channel (env HUMANOIT_BROWSER)
//
// Exit codes: 0 live collection finished; 2 blocked by environment; 1 unexpected error.

import fs from 'node:fs'
import path from 'node:path'
import os from 'node:os'
import crypto from 'node:crypto'
import {spawn} from 'node:child_process'
import {probe, REPO_ROOT} from './probe-env.mjs'

const args = process.argv.slice(2)
function arg(name, def) {
  const i = args.indexOf(name)
  return i >= 0 && args[i + 1] ? args[i + 1] : def
}

const PORT = Number(process.env.BASELINE_PORT || arg('--port', '5891'))
const REPEAT = Number(process.env.BASELINE_REPEAT || arg('--repeat', '3'))
const VIEWPORT = process.env.BASELINE_VIEWPORT || arg('--viewport', '1340x830')
const BROWSER = process.env.HUMANOIT_BROWSER || arg('--browser', 'chrome')
const PROJECT = arg('--project', 'output/Lilia-Contact.humanoit')
const RUN_ID = process.env.BASELINE_RUN_ID || arg('--run-id', '')
const RUN_DIR = process.env.BASELINE_RUN_DIR || arg('--out', '')

function sha256File(p) {
  return crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex')
}

function resolveRunDir() {
  if (RUN_DIR) return path.resolve(RUN_DIR)
  const id = RUN_ID || `run-${new Date().toISOString().replace(/[:.]/g, '-')}`
  return path.join(REPO_ROOT, 'work', 'studio-runs', id)
}

function writeJson(dir, name, obj) {
  fs.mkdirSync(dir, {recursive: true})
  fs.writeFileSync(path.join(dir, name), JSON.stringify(obj, null, 2))
}

// ---------------------------------------------------------------------------
// Blocked path: record the real probe reasons, produce no live evidence.
// ---------------------------------------------------------------------------
function recordBlocked(runDir, report) {
  writeJson(runDir, 'env.json', report)
  const blocked = {
    status: 'blocked',
    task: 'M1-02 original baseline collection',
    reason: 'Original Humanoit game could not be launched in this environment.',
    blockers: report.blockers,
    liveEvidence: {
      pngCaptured: 0,
      motionCases: 0,
      note: 'No in-game PNG or motion/physical metric was captured this run. ' +
        'Committed output/ images and qa.json are historical release data, not this-run measurements.',
    },
    probe: report,
  }
  writeJson(runDir, 'blocked.json', blocked)
  const log = [
    `[M1-02] run dir: ${runDir}`,
    `[M1-02] ready: ${report.ready}`,
    ...report.blockers.map((b) => `[M1-02] BLOCKED [${b.code}] ${b.detail} (${b.evidence})`),
    '[M1-02] Exit 2: blocked; no live baseline was produced.',
  ].join('\n')
  fs.writeFileSync(path.join(runDir, 'collect.log'), log + '\n')
  console.log(log)
  return 2
}

// ---------------------------------------------------------------------------
// Live path: isolated server + browser (requires the original install).
// ---------------------------------------------------------------------------
async function liveCollect(runDir, report) {
  // Independent environment defaults; do not touch the user's existing install.
  const home = os.homedir()
  process.env.HUMANOIT_PACKAGES_ROOT =
    process.env.HUMANOIT_PACKAGES_ROOT || path.join(home, 'Humanoit', 'PrivateAssets', 'Companion', 'Packages')
  process.env.HUMANOIT_EPIC_ROOT =
    process.env.HUMANOIT_EPIC_ROOT || path.join(home, 'Humanoit', 'Caches', 'QA-29ef3b4d')

  const projectPath = path.resolve(REPO_ROOT, PROJECT)
  if (!fs.existsSync(projectPath)) throw new Error(`Project not found: ${projectPath}`)
  const projectDigest = {bytes: fs.statSync(projectPath).size, sha256: sha256File(projectPath)}

  // Dynamic imports only after the probe passed, so a blocked plain-Node run
  // never tries to load missing npm packages.
  const {createServer} = await import(path.join(REPO_ROOT, 'humanoit', 'node_modules', 'vite', 'dist', 'node', 'index.js'))
  const {chromium} = await import(path.join(REPO_ROOT, 'humanoit', 'node_modules', 'playwright-core', 'index.mjs'))

  const repo = path.join(REPO_ROOT, 'humanoit')
  const files = new Map([['Lilia-Contact.humanoit', PROJECT]])
  for (const name of ['weights.bin', 'bindings.json']) files.set(name, 'output/Contact/' + name)
  const types = {'.mjs': 'text/javascript', '.html': 'text/html', '.css': 'text/css',
    '.json': 'application/json', '.png': 'image/png', '.svg': 'image/svg+xml'}

  const gamePlugin = {
    name: 'm1-02-isolated-garden',
    configureServer(s) {
      s.middlewares.use((req, res, next) => {
        const name = (req.url || '').split('?')[0]
        if (name === '/' || name === '/play') {res.writeHead(302, {location: '/play/'}); res.end(); return}
        if (!name.startsWith('/play/')) return next()
        const key = name.slice(6) || 'index.html'
        const ext = path.extname(key)
        const asset = files.get(key) || (/^[a-zA-Z0-9.-]+$/.test(key) && types[ext] ? 'game/' + key : null)
        if (!asset || !fs.existsSync(path.join(REPO_ROOT, asset))) {res.writeHead(404); res.end('not found'); return}
        res.writeHead(200, {'Content-Type': (types[ext] || 'application/octet-stream') + (ext === '.png' ? '' : ';charset=utf-8'),
          'Cache-Control': 'no-store', 'Content-Length': fs.statSync(path.join(REPO_ROOT, asset)).size})
        fs.createReadStream(path.join(REPO_ROOT, asset)).pipe(res)
      })
    },
  }

  const server = await createServer({root: repo, mode: 'backend', plugins: [gamePlugin],
    server: {host: '127.0.0.1', port: PORT, strictPort: true, hmr: false, cors: false}})
  await server.listen()

  // Fabric (ThreadFit) bridge: mirrors game/server.mjs but on this isolated
  // port. One Python child per fabric connection; 4-byte LE length prefix framing.
  const {WebSocketServer} = await import(path.join(REPO_ROOT, 'humanoit', 'node_modules', 'ws', 'wrapper.mjs'))
  const address = `http://127.0.0.1:${PORT}`
  const clients = new Set()
  const sock = new WebSocketServer({noServer: true, maxPayload: 1048576})
  server.httpServer.on('upgrade', (req, stream, head) => {
    if (req.url !== '/fabric') return
    if (req.headers.origin !== address || req.headers.host !== `127.0.0.1:${PORT}` || clients.size >= 6) {
      stream.destroy(); return
    }
    sock.handleUpgrade(req, stream, head, (ws) => sock.emit('connection', ws))
  })
  sock.on('connection', (ws) => {
    clients.add(ws)
    const child = spawn('python', ['-B', '-u', 'game/fabric.py'],
      {cwd: REPO_ROOT, windowsHide: true, stdio: ['pipe', 'pipe', 'inherit']})
    let incoming = Buffer.alloc(0), n = 0
    child.stdout.on('data', (piece) => {
      incoming = Buffer.concat([incoming, piece])
      while (incoming.length >= 4 && (n = incoming.readUInt32LE(0)) <= incoming.length - 4) {
        if (ws.readyState === 1) ws.send(incoming.subarray(4, 4 + n))
        incoming = incoming.subarray(4 + n)
      }
    })
    child.once('error', (e) => {console.error(e); ws.close()})
    child.stdin.on('error', () => ws.close())
    ws.on('message', (data) => {
      const prefix = Buffer.alloc(4); prefix.writeUInt32LE(data.length)
      child.stdin.write(prefix); child.stdin.write(data)
    })
    ws.on('error', () => ws.close())
    ws.once('close', () => {clients.delete(ws); child.stdin.end()})
    child.once('exit', () => ws.close())
  })

  const milestones = {serverListened: Date.now()}
  const browser = await chromium.launch({channel: BROWSER, headless: true,
    args: ['--enable-gpu', '--disable-gpu-watchdog', '--disable-background-timer-throttling']})
  const [vw, vh] = VIEWPORT.split('x').map(Number)
  const page = await browser.newPage({viewport: {width: vw, height: vh}})

  const logLines = []
  const log = (...x) => {const line = `${new Date().toISOString().slice(11, 23)} ${x.join(' ')}`; logLines.push(line); console.log(line)}
  page.on('console', (m) => log('console', m.type(), m.text().slice(0, 900)))
  page.on('pageerror', (e) => log('pageerror', e.stack?.slice(0, 1000)))

  const framesDir = path.join(runDir, 'frames')
  const casesDir = path.join(runDir, 'cases')
  fs.mkdirSync(framesDir, {recursive: true})
  fs.mkdirSync(casesDir, {recursive: true})

  try {
    milestones.navigation = Date.now()
    await page.goto(`http://127.0.0.1:${PORT}/play/`, {waitUntil: 'commit', timeout: 80000})

    await page.waitForFunction(() => window.game && game.a.solver.stats.ticks > 5, null, {timeout: 240000})
    milestones.gameReady = Date.now()

    // Snapshot the runtime state, mirroring tools/gametest.mjs field selection.
    const snapshot = async (tag) => page.evaluate(() => {
      const {g, a, c, view} = game
      return {
        tag, action: g.action, frame: g.frames, fps: g.fps, speed: g.speed,
        x: g.x, y: g.y, z: g.z, vy: g.vy, yaw: view.yaw, dist: view.dist,
        pitch: view.pitch, focus: view.focus, paused: g.paused,
        physics: {...a.solver.stats}, contact: {...a.contacts.stats}, gpu: c.gpu,
        face: c.stage.figure.animeFaceActive, items: c.items.length,
        bones: a.chains.reduce((v, r) => v + r.bones.length, 0),
        body: c.stage.figure.geometry.attributes.position.count,
        display: a.meshes.filter((m) => m.set.active).reduce((n, m) => n + m.attr.count, 0),
        finite: a.meshes.every((m) => m.p.every(Number.isFinite)),
        active: a.groups.filter((x) => x.active).map((x) => x.label),
      }
    })

    const cases = []
    const keys = page.keyboard

    // Idle baseline.
    const idle = await snapshot('idle')
    cases.push(idle)
    writeJson(casesDir, 'idle.json', idle)

    // Walk.
    await keys.down('KeyW'); await page.waitForTimeout(1350)
    const walk = await snapshot('walk'); cases.push(walk)
    writeJson(casesDir, 'walk.json', walk)

    // Run.
    await keys.down('ShiftLeft'); await page.waitForTimeout(1600)
    const run = await snapshot('run'); cases.push(run)
    writeJson(casesDir, 'run.json', run)

    // Jump: instrument the tick to record the peak height and an airborne frame.
    await page.evaluate(() => {
      const old = game.a.tick
      window.jumpStats = {}
      window.airSnapshot = null
      game.a.tick = (g, dt) => {
        old(g, dt)
        if (g.y > (window.jumpStats.y || 0)) {
          window.jumpStats = {y: g.y, action: g.action}
          if (g.y > 0.73 && !window.airSnapshot) {
            requestAnimationFrame(() => {window.airSnapshot = game.c.stage.renderer.domElement.toDataURL('image/png')})
          }
        }
      }
    })
    await keys.press('Space')
    await page.waitForFunction(() => game.g.y > 0.32, null, {timeout: 5000})
    const jump = await snapshot('jump'); cases.push(jump)
    writeJson(casesDir, 'jump.json', jump)
    const airData = await page.evaluate(() => window.airSnapshot)
    let airFrame = null
    if (airData) {
      const buf = Buffer.from(airData.split(',')[1], 'base64')
      airFrame = {path: path.join(framesDir, 'airborne.png'), bytes: buf.length}
      fs.writeFileSync(airFrame.path, buf)
    }

    // Land.
    await keys.up('ShiftLeft'); await keys.up('KeyW')
    await page.waitForTimeout(1750)
    const land = await snapshot('land'); cases.push(land)
    writeJson(casesDir, 'land.json', land)

    // Reset to the front idle camera/position before same-camera repeats (R = home).
    await keys.press('R')
    await page.waitForTimeout(800)

    // Same-camera repeat captures at the front idle camera.
    const repeats = []
    for (let i = 0; i < REPEAT; i += 1) {
      const shot = path.join(framesDir, `idle-front-${i + 1}.png`)
      await page.screenshot({path: shot, timeout: 90000})
      const cam = await page.evaluate(() => {
        const s = game.c.stage
        return {yaw: game.view.yaw, pitch: game.view.pitch, dist: game.view.dist,
          focus: game.view.focus, fov: s.camera.fov,
          position: s.camera.position.toArray()}
      })
      const frameMeta = {
        session: {generation: 1, pageId: page.url()},
        project: {path: PROJECT, ...projectDigest},
        camera: cam,
        output: {width: vw, height: vh},
        render: {backend: idle.gpu, lighting: 'garden-scene', studioOnly: false},
        physics: {sampleTime: new Date().toISOString(), ticks: idle.physics.ticks,
          contactSteps: idle.contact.steps, clothCount: idle.physics.count},
        image: {path: shot, bytes: fs.statSync(shot).size, sha256: sha256File(shot)},
      }
      writeJson(framesDir, `idle-front-${i + 1}.json`, frameMeta)
      repeats.push(frameMeta)
    }

    const events = {
      airFrame: airFrame,
      peakHeight: await page.evaluate(() => window.jumpStats.y || null),
      land: {y: land.y, speed: land.speed, action: land.action},
    }
    writeJson(runDir, 'events.json', events)

    const manifest = {
      task: 'M1-02 original baseline',
      status: 'live',
      collectedAt: new Date().toISOString(),
      environment: report,
      project: {path: PROJECT, ...projectDigest},
      viewport: {width: vw, height: vh},
      browser: BROWSER,
      milestones,
      cases,
      repeats,
      events,
      lightingNote: 'In-game frames use the garden scene lighting (fog/hemisphere, see game/play.mjs). ' +
        'Studio-lit stills are produced separately by tools/render.mjs and must not be mixed into this series.',
      checks: {
        allFinite: cases.every((c) => c.finite),
        faceActive: cases.every((c) => c.face),
        bodyMatchesIdle: cases.every((c) => c.body === idle.body),
        airFrameCaptured: Boolean(airFrame),
        landRecorded: land.y === 0 && land.speed < 0.05,
      },
    }
    writeJson(runDir, 'run-manifest.json', manifest)
    writeJson(runDir, 'collect.log', logLines.join('\n') + '\n')
    log(`[M1-02] live collection finished: ${cases.length} cases, ${repeats.length} repeats.`)
    return 0
  } finally {
    await browser.close().catch(() => {})
    await server.close().catch(() => {})
  }
}

async function main() {
  const report = probe()
  const runDir = resolveRunDir()
  fs.mkdirSync(runDir, {recursive: true})
  if (!report.ready) {
    process.exitCode = recordBlocked(runDir, report)
    return
  }
  try {
    process.exitCode = await liveCollect(runDir, report)
  } catch (err) {
    writeJson(runDir, 'error.json', {error: String(err && err.stack || err), at: new Date().toISOString()})
    console.error('[M1-02] unexpected error:', err)
    process.exitCode = 1
  }
}

main()
