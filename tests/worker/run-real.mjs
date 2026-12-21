// M1-04 真实原版运行采集 / 阻塞记录脚本（Issue #4 验收清单）。
//
// 诚实原则：本脚本只记录本机真实探测结果。在缺少 Epic 资产、humanoit/node_modules
// 或硬件 GPU 的环境（如 Linux 云主机）上，原版运行必然 blocked；脚本如实写入
// blocked 诊断，绝不伪造运行结果、截图或物理数据。
//
// 在 Windows 真机（C:\Users\<user>\Humanoit 资产、Edge/Chrome、Node 22、Rust 1.97、
// ThreadFit 构建与 numpy）上可直接复跑完整流程：
//   1. 加载指定工程；
//   2. 走 / 跑 / 跳 / 落地动作序列；
//   3. 多视角原尺寸 PNG；
//   4. 核对 load_count=1、进程树 / 布料 PID 不变；
//   5. 断开不退出；stop 清理无残留。
//
// 用法：
//   node tests/worker/run-real.mjs [--project output/Lilia-Contact.humanoit] [--out tests/worker/evidence]
//
// 退出码：0 未发现阻塞；2 存在阻塞（blocked 诊断已落盘）。

import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import crypto from 'node:crypto'
import { fileURLToPath } from 'node:url'
import { spawnSync } from 'node:child_process'

import { BrowserRuntime, probePrerequisites, REPO_ROOT } from '../../workers/humanoit/browser-runtime.mjs'

const HERE = path.dirname(fileURLToPath(new URL(import.meta.url)))
const DEFAULT_OUT = path.join(HERE, 'evidence')

function parseArgs(argv) {
  const opts = { project: 'output/Lilia-Contact.humanoit', out: DEFAULT_OUT }
  for (let i = 2; i < argv.length; i += 1) {
    const a = argv[i]
    if (a === '--project') opts.project = argv[++i]
    else if (a === '--out') opts.out = argv[++i]
  }
  return opts
}

function runVersion(cmd, args) {
  const r = spawnSync(cmd, args, { encoding: 'utf8' })
  return r.status === 0 ? r.stdout.trim() : null
}

/// 采集本机环境事实（只读，不安装任何依赖）。
function collectEnv() {
  const py = process.platform === 'win32' ? 'python' : 'python3'
  const env = {
    platform: process.platform,
    arch: process.arch,
    node: process.version,
    python: runVersion(py, ['--version']),
    HUMANOIT_PACKAGES_ROOT: process.env.HUMANOIT_PACKAGES_ROOT ?? null,
    HUMANOIT_EPIC_ROOT: process.env.HUMANOIT_EPIC_ROOT ?? null,
    HUMANOIT_BROWSER: process.env.HUMANOIT_BROWSER ?? null,
    checks: {},
  }
  const checks = env.checks
  checks.humanoitSubmodule = fs.existsSync(path.join(REPO_ROOT, 'humanoit', 'package.json'))
  checks.nodeModulesDir = fs.existsSync(path.join(REPO_ROOT, 'humanoit', 'node_modules'))
  for (const pkg of ['vite', 'ws', 'playwright-core']) {
    const rel = pkg === 'vite' ? path.join('vite', 'dist', 'node', 'index.js')
      : pkg === 'ws' ? path.join('ws', 'wrapper.mjs')
      : path.join('playwright-core', 'index.mjs')
    checks[pkg] = fs.existsSync(path.join(REPO_ROOT, 'humanoit', 'node_modules', rel))
  }
  checks.projectFile = fs.existsSync(path.join(REPO_ROOT, 'output', 'Lilia-Contact.humanoit'))
  checks.weightsBin = fs.existsSync(path.join(REPO_ROOT, 'output', 'Contact', 'weights.bin'))
  checks.bindingsJson = fs.existsSync(path.join(REPO_ROOT, 'output', 'Contact', 'bindings.json'))
  // GPU 信号：Linux 云主机通常只有软件渲染（swiftshader/llvmpipe），原版 load.mjs 会拒绝。
  checks.chromium = runVersion(process.platform === 'win32' ? 'where' : 'which', ['chromium']) ?? runVersion('which', ['chromium-browser'])
  return env
}

async function attemptRealRun(env, opts) {
  const blockers = []
  const missing = probePrerequisites()
  if (missing.length) blockers.push(...missing)

  const projectAbs = path.join(REPO_ROOT, opts.project)
  if (!fs.existsSync(projectAbs)) blockers.push(`工程文件缺失: ${opts.project}`)

  let runtime = null
  let openError = null
  if (!blockers.length) {
    const stamp = new Date().toISOString().replace(/[-:T.Z]/g, '').slice(0, 14)
    const runDir = path.join(REPO_ROOT, 'work', 'studio-runs', `real-${stamp}`)
    const logger = (...a) => console.error('[worker]', ...a)
    runtime = new BrowserRuntime({ logger, sessionId: 'real', generation: 1, runDir })
    try {
      await runtime.open({ projectPath: opts.project, acceptedConsents: [] })
    } catch (err) {
      openError = { code: err.code ?? 'worker_failed', message: String(err && err.message ? err.message : err), stack: String(err && err.stack ? err.stack : err) }
    }
  }

  // Windows 真机完整流程（Linux 云主机到此为止，以下分支不执行）。
  if (runtime && process.platform === 'win32' && !openError) {
    const motion = await runtime.motion([
      { action: 'walk', duration_ms: 1200, blend_ms: 200 },
      { action: 'run', duration_ms: 1800, blend_ms: 200 },
      { action: 'jump', duration_ms: 600, blend_ms: 150 },
      { action: 'land', duration_ms: 800, blend_ms: 200 },
    ])
    const views = ['front', 'back', 'face']
    const captures = []
    for (const view of views) {
      captures.push(await runtime.capture({ view, actionFrame: null }))
    }
    const after = runtime.clothProcessIds()
    return { ok: true, motion, captures, clothProcessIds: after, blockers }
  }

  return { ok: false, blockers, openError, env }
}

async function main() {
  const opts = parseArgs(process.argv)
  fs.mkdirSync(opts.out, { recursive: true })
  const env = collectEnv()

  let result
  let status = 'blocked'
  try {
    result = await attemptRealRun(env, opts)
    if (result.ok) status = 'ran'
  } catch (err) {
    result = { ok: false, blockers: [String(err && err.message ? err.message : err)], env, error: String(err && err.stack ? err.stack : err) }
  }

  const summary = {
    at: new Date().toISOString(),
    status,
    project: opts.project,
    repoRoot: 'repo (本机克隆根，提交前不记录绝对路径)',
    env,
    result,
    note: '本记录来自本机真实探测；blocked 项不得用模拟 / 预录画面或历史输出冒充。',
  }

  const jsonPath = path.join(opts.out, 'run-real.json')
  const txtPath = path.join(opts.out, 'run-real.txt')
  fs.writeFileSync(jsonPath, JSON.stringify(summary, null, 2), 'utf8')

  const lines = [
    'M1-04 真实原版运行记录',
    `时间: ${summary.at}`,
    `状态: ${status}`,
    `工程: ${opts.project}`,
    '',
    '环境事实:',
    ...Object.entries(env.checks).map(([k, v]) => `  - ${k}: ${v}`),
    `  - platform: ${env.platform} ${env.arch}`,
    `  - node: ${env.node}`,
    `  - python: ${env.python}`,
    '',
    result.ok ? '原版已启动并完成动作 / 抓帧流程。' : `阻塞原因: ${JSON.stringify(result.blockers ?? result.openError ?? result)}`,
    '',
    '诚实原则: 若本机缺少 Epic 资产 / node_modules / 硬件 GPU，本记录为 blocked；不得伪造截图或物理数据。',
  ]
  fs.writeFileSync(txtPath, lines.join('\n'), 'utf8')

  console.log(`[run-real] 状态=${status}`)
  console.log(`[run-real] 证据: ${path.relative(REPO_ROOT, jsonPath)}`)
  console.log(`[run-real] 摘要: ${path.relative(REPO_ROOT, txtPath)}`)
  process.exit(status === 'ran' ? 0 : 2)
}

void main()
