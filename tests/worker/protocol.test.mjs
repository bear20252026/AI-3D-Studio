// 协议桩测试（不是原版运行证据）。
//
// 本套件把协议循环与真实引擎解耦：注入 StubEngine（见 stub-engine.mjs），
// 验证 NDJSON 双流、命令 / 事件信封与 studio-protocol 样例对齐、错误命令、
// 顺序与异步完成、motion 期间 status 仍响应、stop/shutdown 行为。
//
// 运行：node --test tests/worker/protocol.test.mjs
// 注意：这里的所有状态数值与身份均为协议桩占位，不得作为 M1 原版验收证据。

import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { PassThrough } from 'node:stream'
import { fileURLToPath } from 'node:url'

import { Worker } from '../../workers/humanoit/worker.mjs'
import { StubEngine } from './stub-engine.mjs'

const HERE = path.dirname(fileURLToPath(new URL(import.meta.url)))
const REPO_ROOT = path.resolve(HERE, '..', '..')
const SAMPLES_DIR = path.join(REPO_ROOT, 'tests', 'contracts', 'samples', 'worker')

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

function collectLines(stream) {
  const lines = []
  let buf = ''
  stream.on('data', (chunk) => {
    buf += chunk.toString()
    let i
    while ((i = buf.indexOf('\n')) >= 0) {
      lines.push(buf.slice(0, i))
      buf = buf.slice(i + 1)
    }
  })
  return lines
}

function makeWorker(stubOpts = {}) {
  const stdin = new PassThrough()
  const stdout = new PassThrough()
  const stderr = new PassThrough()
  const engine = new StubEngine(stubOpts)
  const runDir = fs.mkdtempSync(path.join(os.tmpdir(), 'studio-worker-'))
  const worker = new Worker({ stdin, stdout, stderr, engine, sessionId: 'demo', generation: 1, runDir, autoBoot: false, exitOnShutdown: false })
  const lines = collectLines(stdout)
  const errChunks = []
  stderr.on('data', (c) => errChunks.push(c.toString()))
  worker.start()
  return { worker, engine, lines, errChunks, stdin }
}

let seqCounter = 0
function send(stdin, command, payload) {
  seqCounter += 1
  stdin.write(JSON.stringify({ seq: seqCounter, command, payload: payload ?? {} }) + '\n')
}

async function waitForLines(lines, predicate, timeout = 2000) {
  const t0 = Date.now()
  while (Date.now() - t0 < timeout) {
    const hits = lines
      .map((l) => { try { return JSON.parse(l) } catch { return null } })
      .filter((e) => e && predicate(e))
    if (hits.length) return hits
    await sleep(20)
  }
  throw new Error('等待协议事件超时')
}

function parseLines(lines) {
  return lines.map((l) => JSON.parse(l))
}

test('open 后发出 ready 与 state，身份可核查且 load_count=1', async () => {
  const { engine, lines, stdin } = makeWorker()
  send(stdin, 'open', { project_path: 'output/Lilia-Contact.humanoit', accepted_consents: [] })
  const events = await waitForLines(lines, (e) => e.event === 'ready')
  const ready = events.find((e) => e.event === 'ready').payload
  assert.equal(ready.load_count, 1)
  assert.equal(ready.phase, 'running')
  assert.ok(ready.browser_id)
  assert.ok(ready.page_id)
  assert.ok(ready.webgl_context_id)
  assert.equal(ready.pid, process.pid)

  const stateEvents = await waitForLines(lines, (e) => e.event === 'state')
  const snapshot = stateEvents.find((e) => e.event === 'state').payload.snapshot
  assert.equal(snapshot.session_id, 'demo')
  assert.equal(snapshot.generation, 1)
  assert.equal(snapshot.worker.load_count, 1)
  assert.deepEqual(snapshot.worker.cloth_process_ids, ['cloth-91'])
  assert.equal(snapshot.worker.active_cloth_connections, 1)
  assert.ok(snapshot.project, '快照必须携带工程摘要')
  assert.match(snapshot.project.project_version, /^pv1:[0-9a-f]{64}$/)
  assert.equal(snapshot.project.project_version, `pv1:${snapshot.project.sha256}`)
  assert.equal(engine.opened, true)
})

test('未知命令返回 invalid_argument fault', async () => {
  const { lines, stdin } = makeWorker()
  send(stdin, 'explode', { whatever: 1 })
  const faults = await waitForLines(lines, (e) => e.event === 'fault' && e.payload.code === 'invalid_argument')
  assert.ok(faults.length >= 1)
  assert.match(faults[0].payload.message, /未知命令/)
})

test('非法 motion 参数（空序列 / 时长非正）返回 fault', async () => {
  const { lines, stdin } = makeWorker()
  send(stdin, 'motion', { sequence: [] })
  let faults = await waitForLines(lines, (e) => e.event === 'fault')
  assert.ok(faults.some((f) => f.payload.code === 'invalid_argument'))

  send(stdin, 'motion', { sequence: [{ action: 'walk', duration_ms: 0 }] })
  faults = await waitForLines(lines, (e) => e.event === 'fault' && e.payload.message.includes('duration_ms'))
  assert.ok(faults.length >= 1)
})

test('motion 进行中 status 立即返回 state 事件（不被运动任务阻塞）', async () => {
  const { engine, lines, stdin } = makeWorker({ motionDelay: 120 })
  send(stdin, 'open', { project_path: 'output/Lilia-Contact.humanoit' })
  await waitForLines(lines, (e) => e.event === 'ready')

  send(stdin, 'motion', { sequence: [{ action: 'walk', duration_ms: 80 }] })
  // 等待 motion_done 入队后再发 status；state 必须先于 motion_done 出现。
  await sleep(30)
  send(stdin, 'status', {})

  const events = await waitForLines(lines, (e) => e.event === 'motion_done')
  const all = parseLines(lines)
  const stateIdx = all.findIndex((e) => e.event === 'state')
  const motionIdx = all.findIndex((e) => e.event === 'motion_done')
  assert.ok(stateIdx >= 0 && motionIdx > stateIdx, 'state 必须先于 motion_done')
  assert.equal(events[0].payload.status, 'succeeded')
  assert.equal(typeof events[0].payload.command_seq, 'number', 'motion_done 必须回带命令 seq 供 host 配对')
  assert.equal(engine.motions.length, 1)
})

test('事件 seq 单调递增，信封字段对齐 worker 样例', async () => {
  const { lines, stdin } = makeWorker()
  send(stdin, 'open', { project_path: 'output/Lilia-Contact.humanoit' })
  await waitForLines(lines, (e) => e.event === 'ready')
  send(stdin, 'status', {})
  await sleep(30)

  const events = parseLines(lines)
  const seqs = events.map((e) => e.seq)
  for (let i = 1; i < seqs.length; i += 1) assert.ok(seqs[i] > seqs[i - 1], 'seq 必须递增')
  for (const e of events) {
    assert.ok(typeof e.seq === 'number')
    assert.ok(typeof e.ts === 'string')
    assert.ok(['ready', 'progress', 'state', 'capture_done', 'motion_done', 'fault'].includes(e.event))
    assert.ok(e.payload !== undefined)
  }
})

test('stop 回收引擎；shutdown 标记工作进程退出', async () => {
  const { engine, lines, stdin } = makeWorker()
  send(stdin, 'open', { project_path: 'output/Lilia-Contact.humanoit' })
  await waitForLines(lines, (e) => e.event === 'ready')

  send(stdin, 'stop', { reason: 'session teardown' })
  await waitForLines(lines, (e) => e.event === 'state')
  assert.equal(engine.stopped, true)

  send(stdin, 'shutdown', {})
  await sleep(30)
  assert.equal(engine.shutdownCalled, true)
})

test('stdin EOF 只断开控制连接，不停止引擎', async () => {
  const { engine, stdin } = makeWorker()
  send(stdin, 'open', { project_path: 'output/Lilia-Contact.humanoit' })
  await sleep(60)
  stdin.end()
  await sleep(60)
  assert.equal(engine.stopped, false, 'EOF 后引擎不得被停止')
})

test('studio-protocol worker 样例命令全部被协议接受', async () => {
  const { lines, stdin } = makeWorker()
  const samples = fs.readdirSync(SAMPLES_DIR).filter((f) => f.startsWith('command.') && f.endsWith('.json'))
  assert.ok(samples.length >= 6, '应存在六条 worker 命令样例')
  // open 必须先于 motion/capture/status/stop/shutdown 送达（会话前置条件）。
  const openSample = samples.find((f) => f === 'command.open.json')
  const rest = samples.filter((f) => f !== openSample)
  const ordered = [openSample, ...rest]
  for (const file of ordered) {
    const envelope = JSON.parse(fs.readFileSync(path.join(SAMPLES_DIR, file), 'utf8'))
    stdin.write(JSON.stringify(envelope) + '\n')
  }
  await sleep(120)
  const events = parseLines(lines)
  const faults = events.filter((e) => e.event === 'fault')
  assert.equal(faults.length, 0, '样例命令不应产生 fault: ' + JSON.stringify(faults))
})

test('stdout 每行均为合法 JSON；诊断走 stderr 不混入协议流', async () => {
  const { lines, errChunks, stdin } = makeWorker()
  send(stdin, 'open', { project_path: 'output/Lilia-Contact.humanoit' })
  await waitForLines(lines, (e) => e.event === 'ready')
  send(stdin, 'badcmd', {})
  await sleep(60)

  for (const line of lines) {
    assert.doesNotThrow(() => JSON.parse(line), 'stdout 行必须是合法 JSON')
  }
  // 浏览器 / 引擎诊断（pageerror 等）与 stderr 时间戳前缀不得进入协议 stdout。
  const stdoutText = lines.join('\n')
  assert.ok(!/pageerror|\[\d{4}-\d{2}-\d{2}T/.test(stdoutText), '协议 stdout 不得混入诊断日志')
  assert.ok(Array.isArray(errChunks))
})

test('capture_done 元数据同批携带工程版本、动作帧、相机与物理采样时间', async () => {
  const { lines, stdin } = makeWorker()
  send(stdin, 'open', { project_path: 'output/Lilia-Contact.humanoit' })
  await waitForLines(lines, (e) => e.event === 'ready')

  send(stdin, 'capture', {
    view: 'front',
    target_object_ids: ['obj:bone:hair-tail-01', 'obj:cloth:skirt-layer-03'],
  })
  const first = await waitForLines(lines, (e) => e.event === 'capture_done')
  const firstDone = first.find((e) => e.event === 'capture_done')
  assert.equal(typeof firstDone.payload.command_seq, 'number', 'capture_done 必须回带命令 seq 供 host 配对')
  const meta = firstDone.payload.metadata

  assert.match(meta.project_version, /^pv1:[0-9a-f]{64}$/)
  assert.deepEqual(meta.target_object_ids, ['obj:bone:hair-tail-01', 'obj:cloth:skirt-layer-03'])
  assert.ok(Number.isFinite(meta.action_frame), 'action_frame 必须是真实动作帧号')
  assert.equal(meta.camera.view, 'front')
  assert.ok(typeof meta.physics_sample_time === 'string' && /Z$/.test(meta.physics_sample_time))
  assert.ok(meta.file_sha256 && /^[0-9a-f]{64}$/.test(meta.file_sha256))
  assert.ok(meta.bytes > 0)

  // 缺省 target_object_ids 必须为空数组，不残留上一帧目标。
  const before = parseLines(lines).filter((e) => e.event === 'capture_done').length
  send(stdin, 'capture', { view: 'back' })
  await waitForLines(lines, (e) => e.event === 'capture_done' && parseLines(lines).filter((x) => x.event === 'capture_done').length > before)
  const allCaptures = parseLines(lines).filter((e) => e.event === 'capture_done')
  const meta2 = allCaptures[allCaptures.length - 1].payload.metadata
  assert.deepEqual(meta2.target_object_ids, [])
  assert.match(meta2.project_version, /^pv1:[0-9a-f]{64}$/)
})

test('非法 target_object_id 格式返回 invalid_argument fault', async () => {
  const { lines, stdin } = makeWorker()
  send(stdin, 'capture', { target_object_ids: ['not-an-id'] })
  const faults = await waitForLines(lines, (e) => e.event === 'fault' && e.payload.code === 'invalid_argument')
  assert.ok(faults.length >= 1)
  assert.match(faults[0].payload.message, /目标对象 ID/)
})
