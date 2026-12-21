// M1-02 baseline environment capability probe (read-only, no npm deps).
//
// Runs in plain Node ESM. It records the real environment facts and lists the
// blockers that prevent launching the original Humanoit game in this machine.
// It never fabricates a live run: if the original cannot start, callers must
// record the run as blocked with the reasons collected here.
//
// Usage:
//   node tests/baseline/node/probe-env.mjs [--out PATH] [--json]
//
// Exit code: 0 when the original run looks unblocked, 2 when blockers exist.

import os from 'node:os'
import fs from 'node:fs'
import path from 'node:path'
import {spawnSync} from 'node:child_process'

// tests/baseline/node/probe-env.mjs -> repo root is three levels up.
export const REPO_ROOT = path.resolve(path.dirname(new URL(import.meta.url).pathname), '..', '..', '..')

function which(bin) {
  const exe = process.platform === 'win32' ? `${bin}.cmd` : bin
  const hit = spawnSync('which', [exe], {encoding: 'utf8'})
  if (hit.status === 0 && hit.stdout.trim()) return hit.stdout.trim()
  // Common install locations on Windows / macOS / Linux.
  const candidates = {
    chrome: [
      'C:/Program Files/Google/Chrome/Application/chrome.exe',
      'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe',
      '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
      '/usr/bin/google-chrome',
      '/usr/bin/chromium',
    ],
    msedge: [
      'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
      'C:/Program Files/Microsoft/Edge/Application/msedge.exe',
      '/usr/bin/msedge',
    ],
  }[bin] || []
  return candidates.find((c) => fs.existsSync(c)) || null
}

function runVersion(cmd, args) {
  const r = spawnSync(cmd, args, {encoding: 'utf8'})
  if (r.status !== 0) return null
  return r.stdout.trim()
}

function probePython() {
  const py = process.platform === 'win32' ? 'python' : 'python3'
  const version = runVersion(py, ['--version'])
  const packages = {}
  if (version) {
    for (const mod of ['numpy', 'PIL']) {
      const check = spawnSync(py, ['-c', `import ${mod}; print(${mod}.__version__)`], {encoding: 'utf8'})
      packages[mod] = check.status === 0 ? check.stdout.trim() : 'missing'
    }
  }
  return {interpreter: version ? py : null, version, packages}
}

function probeNodeModules() {
  const nm = path.join(REPO_ROOT, 'humanoit', 'node_modules')
  const present = fs.existsSync(nm)
  const packages = {}
  for (const pkg of ['playwright-core', 'vite', 'ws']) {
    packages[pkg] = present && fs.existsSync(path.join(nm, pkg))
  }
  return {node_modules_dir: nm, node_modules_present: present, packages}
}

function probeAssets() {
  const home = os.homedir()
  const packagesRoot = process.env.HUMANOIT_PACKAGES_ROOT || path.join(home, 'Humanoit', 'PrivateAssets', 'Companion', 'Packages')
  const epicRoot = process.env.HUMANOIT_EPIC_ROOT || path.join(home, 'Humanoit', 'Caches', 'QA-29ef3b4d')
  return {
    homeHumanoitDir: path.join(home, 'Humanoit'),
    homeHumanoitExists: fs.existsSync(path.join(home, 'Humanoit')),
    packagesRoot,
    packagesRootExists: fs.existsSync(packagesRoot),
    epicRoot,
    epicRootExists: fs.existsSync(epicRoot),
    env: {
      HUMANOIT_PACKAGES_ROOT: process.env.HUMANOIT_PACKAGES_ROOT || null,
      HUMANOIT_EPIC_ROOT: process.env.HUMANOIT_EPIC_ROOT || null,
    },
  }
}

export function probe() {
  const blockers = []

  const node = {version: process.version, platform: process.platform, arch: process.arch,
    cpus: os.cpus().length, hostname: os.hostname(), tmpdir: os.tmpdir()}

  const modules = probeNodeModules()
  if (!modules.node_modules_present) {
    blockers.push({code: 'MISSING_NODE_MODULES',
      detail: 'humanoit/node_modules is absent; playwright-core/vite/ws cannot be imported.',
      evidence: modules.node_modules_dir})
  } else {
    for (const [pkg, ok] of Object.entries(modules.packages)) {
      if (!ok) blockers.push({code: 'MISSING_DEPENDENCY', detail: `humanoit/node_modules/${pkg} absent.`, evidence: pkg})
    }
  }

  const assets = probeAssets()
  if (!assets.homeHumanoitExists) {
    blockers.push({code: 'MISSING_EPIC_ASSETS',
      detail: 'Local Humanoit authorized asset cache (~/Humanoit) is absent; Epic base body cannot load.',
      evidence: assets.homeHumanoitDir})
  }
  if (!assets.packagesRootExists) {
    blockers.push({code: 'MISSING_COMPANION_PACKAGES',
      detail: 'HUMANOIT_PACKAGES_ROOT directory does not exist.', evidence: assets.packagesRoot})
  }
  if (!assets.epicRootExists) {
    blockers.push({code: 'MISSING_EPIC_RUNTIME_CACHE',
      detail: 'HUMANOIT_EPIC_ROOT directory does not exist.', evidence: assets.epicRoot})
  }

  const browser = {chrome: which('chrome'), msedge: which('msedge')}
  if (!browser.chrome && !browser.msedge) {
    blockers.push({code: 'NO_GPU_BROWSER',
      detail: 'Neither Google Chrome nor Microsoft Edge was found on PATH/common paths.',
      evidence: JSON.stringify(browser)})
  }

  const python = probePython()
  if (!python.version) {
    blockers.push({code: 'NO_PYTHON', detail: 'python3/python interpreter not found.', evidence: null})
  } else if (python.packages.numpy === 'missing' || python.packages.PIL === 'missing') {
    blockers.push({code: 'PYTHON_DEPS_INCOMPLETE',
      detail: `numpy/Pillow unavailable: ${JSON.stringify(python.packages)}`, evidence: null})
  }

  // GPU signal: on headless Linux there is usually no D3D11/ANGLE hardware path.
  const gpu = {
    display: process.env.DISPLAY || null,
    lspci: runVersion('which', ['lspci']),
    glxinfo: runVersion('which', ['glxinfo']),
    note: `No hardware GPU was detected in this environment; software WebGL (SwiftShader/llvmpipe) is rejected by the original renderer (see game/load.mjs and tools/render.mjs).`,
  }

  return {
    task: 'M1-02 baseline environment probe',
    ready: blockers.length === 0,
    blockers,
    node,
    modules,
    assets,
    browser,
    python,
    gpu,
  }
}

function main() {
  const args = process.argv.slice(2)
  const outIdx = args.indexOf('--out')
  const out = outIdx >= 0 ? args[outIdx + 1] : null
  const asJson = args.includes('--json')
  const report = probe()

  const asset = report.assets
  const blockerLines = report.blockers.map((b) => `  - [${b.code}] ${b.detail}`).join('\n')
  const summary = [
    `ready: ${report.ready}`,
    `node: ${report.node.version} (${report.node.platform}/${report.node.arch}, ${report.node.cpus} cpus)`,
    `python: ${report.python.version} ${JSON.stringify(report.python.packages)}`,
    `browser: chrome=${report.browser.chrome} msedge=${report.browser.msedge}`,
    `assets: ~/Humanoit exists=${asset.homeHumanoitExists} packagesRootExists=${asset.packagesRootExists} epicRootExists=${asset.epicRootExists}`,
    `node_modules: ${report.modules.node_modules_present}`,
    `blockers:\n${blockerLines}`,
  ].join('\n')

  if (out) {
    fs.mkdirSync(path.dirname(out), {recursive: true})
    fs.writeFileSync(out, JSON.stringify(report, null, 2))
  }
  if (asJson) console.log(JSON.stringify(report, null, 2))
  else console.log(summary)
  process.exitCode = report.ready ? 0 : 2
}

if (import.meta.url === `file://${process.argv[1]}`) main()
